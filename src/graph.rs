//! Immutable, queryable projection of one developer timeline.
use crate::string;
use anyhow::{Context, Result, ensure};
use flate2::{Compression, write::ZlibEncoder};
use rusqlite::{Connection, Transaction, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
};

const MAX_INPUT: u64 = 128 << 20;
const SCHEMA: &str = "
 PRAGMA foreign_keys=ON;
 PRAGMA application_id=1263094863;
 PRAGMA user_version=1;
 CREATE TABLE source(snapshot TEXT, tip TEXT, timeline_zlib BLOB NOT NULL) STRICT;
 CREATE TABLE node(id INTEGER PRIMARY KEY, kind TEXT NOT NULL, key TEXT NOT NULL, UNIQUE(kind,key)) STRICT;
 CREATE TABLE event(ordinal INTEGER PRIMARY KEY, commit_node INTEGER UNIQUE NOT NULL REFERENCES node, committer_unix INTEGER NOT NULL) STRICT;
 CREATE TABLE edge(src INTEGER NOT NULL REFERENCES node, rel TEXT NOT NULL, dst INTEGER NOT NULL REFERENCES node,
 event INTEGER NOT NULL REFERENCES event, PRIMARY KEY(src,rel,dst,event)) WITHOUT ROWID, STRICT;
 CREATE INDEX incoming ON edge(dst,rel,src);
 CREATE VIEW relationships AS SELECT a.kind AS source_kind,a.key AS source_key,edge.rel,
 b.kind AS target_kind,b.key AS target_key,edge.event FROM edge
 JOIN node a ON a.id=edge.src JOIN node b ON b.id=edge.dst;";

fn node(tx: &Transaction<'_>, kind: &str, key: &str) -> Result<i64> {
    tx.prepare_cached("INSERT OR IGNORE INTO node(kind,key) VALUES(?,?)")?
        .execute([kind, key])?;
    Ok(tx
        .prepare_cached("SELECT id FROM node WHERE kind=? AND key=?")?
        .query_row([kind, key], |r| r.get(0))?)
}
fn edge(tx: &Transaction<'_>, src: i64, rel: &str, dst: i64, event: i64) -> Result<()> {
    tx.prepare_cached("INSERT OR IGNORE INTO edge VALUES(?,?,?,?)")?
        .execute(params![src, rel, dst, event])?;
    Ok(())
}
fn project(tx: &Transaction<'_>, ordinal: i64, e: &Value, attribution_version: u8) -> Result<()> {
    let commit = node(tx, "commit", string(&e["commit"])?)?;
    tx.execute(
        "INSERT INTO event VALUES(?,?,?)",
        params![
            ordinal,
            commit,
            e["committer_unix"]
                .as_i64()
                .context("invalid committer time")?
        ],
    )?;
    if attribution_version > 0 {
        for (field, rel) in [
            ("author_name_hex", "authored"),
            ("committer_name_hex", "committed"),
        ] {
            let actor = node(tx, "git_name_hex", string(&e[field])?)?;
            edge(tx, actor, rel, commit, ordinal)?;
        }
        if attribution_version == 2 {
            for signer in e["signed_off_by"]
                .as_array()
                .context("missing signed_off_by")?
            {
                if !signer["name_hex"].is_null() {
                    let actor = node(tx, "git_name_hex", string(&signer["name_hex"])?)?;
                    edge(tx, actor, "signed_off_by", commit, ordinal)?;
                }
            }
        }
        return Ok(());
    }
    let author = node(tx, "git_author_name_hex", string(&e["author_name_hex"])?)?;
    edge(tx, author, "authored_merge", commit, ordinal)?;
    let Some(number) = e["pr_number_text"].as_str() else {
        return Ok(());
    };
    let pr = node(tx, "pr_number", number)?;
    edge(tx, commit, "mentions_pr", pr, ordinal)?;
    let obs = &e["pr_observation"];
    if obs.is_null() {
        return Ok(());
    }
    for (field, rel) in [("author", "opened"), ("merger", "merged")] {
        edge(
            tx,
            node(tx, "github_login", string(&obs[field])?)?,
            rel,
            pr,
            ordinal,
        )?;
    }
    for review in obs["reviews"].as_array().context("missing reviews")? {
        edge(
            tx,
            node(tx, "github_login", string(&review[0])?)?,
            "reviewed",
            pr,
            ordinal,
        )?;
    }
    let gh = &obs["github_evidence"];
    if let Some(issues) = gh["closingIssuesReferences"]["nodes"].as_array() {
        for issue in issues {
            if let Some(url) = issue["url"].as_str() {
                edge(
                    tx,
                    pr,
                    "references_closing_issue",
                    node(tx, "issue_url", url)?,
                    ordinal,
                )?;
            }
        }
    }
    if let Some(suites) = gh["merge_commit_check_suites"]["nodes"].as_array() {
        for suite in suites {
            if let Some(url) = suite["workflowRun"]["url"].as_str() {
                edge(
                    tx,
                    node(tx, "actions_run_url", url)?,
                    "ran_on",
                    commit,
                    ordinal,
                )?;
            }
        }
    }
    Ok(())
}

pub fn pack(input: &Path, directory: &Path) -> Result<Value> {
    let mut bytes = Vec::new();
    fs::File::open(input)?
        .take(MAX_INPUT + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= MAX_INPUT, "timeline exceeds 128 MiB");
    let timeline: Value = serde_json::from_slice(&bytes)?;
    let (coverage, attribution) = match string(&timeline["algorithm"])? {
        "kilo.git-attribution.v1" => ("commits_in_window", 1),
        "kilo.git-attribution.v2" => ("commits_in_window", 2),
        "kilo.developer-timeline.v1" => ("merges_in_window", 0),
        other => anyhow::bail!("unsupported timeline {other}"),
    };
    let events = timeline["events"].as_array().context("missing events")?;
    ensure!(
        Some(events.len() as u64) == timeline[coverage].as_u64(),
        "event coverage mismatch"
    );
    let mut compressed = ZlibEncoder::new(Vec::new(), Compression::fast());
    compressed.write_all(&bytes)?;
    fs::create_dir_all(directory)?;
    let stage = tempfile::NamedTempFile::new_in(directory)?;
    let mut db = Connection::open(stage.path())?;
    db.execute_batch(SCHEMA)?;
    let tx = db.transaction()?;
    tx.execute(
        "INSERT INTO source VALUES(?,?,?)",
        params![
            string(&timeline["snapshot"])?,
            string(&timeline["tip"])?,
            compressed.finish()?
        ],
    )?;
    for (i, event) in events.iter().enumerate() {
        project(&tx, i.try_into()?, event, attribution)?;
    }
    tx.commit()?;
    let edges: i64 = db.query_row("SELECT count(*) FROM edge", [], |r| r.get(0))?;
    let nodes: i64 = db.query_row("SELECT count(*) FROM node", [], |r| r.get(0))?;
    db.close().map_err(|(_, e)| e)?;
    stage.as_file().sync_all()?;
    let sha = |path: &Path| -> Result<String> {
        let mut hash = Sha256::new();
        std::io::copy(&mut fs::File::open(path)?, &mut hash)?;
        Ok(hex::encode(hash.finalize()))
    };
    let id = sha(stage.path())?;
    let name = format!("{id}.sqlite");
    let dest = directory.join(&name);
    if let Err(e) = stage.persist_noclobber(&dest) {
        if e.error.kind() != std::io::ErrorKind::AlreadyExists {
            return Err(e.error.into());
        }
        ensure!(sha(&dest)? == id, "existing graph failed integrity check");
    }
    fs::File::open(directory)?.sync_all()?;
    Ok(
        json!({"schema":"kilo.timeline-graph.v1","sha256":id,"object_key":format!("graphs/v1/{}/{name}.gz",&id[..2]),"file":dest,"bytes":fs::metadata(&dest)?.len(),"events":events.len(),"nodes":nodes,"edges":edges}),
    )
}
