#![forbid(unsafe_code)]

mod architecture;
mod compare;
mod github;
mod graph;
mod index;
mod mcp;
mod measure;
mod store;
mod timeline;
mod trace;

use anyhow::{Context, Result, bail, ensure};
use chrono::{SecondsFormat, Utc};
use clap::{Parser, Subcommand};
use git2::{ObjectType, Oid, Repository};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::{Path, PathBuf},
};
use store::Store;

#[derive(Parser)]
#[command(
    name = "kaona",
    version,
    about = "Capture Git history and replay path evidence offline"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Retain the full Git object closure of a selected commit.
    Investigate {
        source: PathBuf,
        #[arg(long, default_value = "HEAD")]
        revision: String,
        /// Include every local ref and the checked-out HEAD, including detached HEAD.
        #[arg(long, conflicts_with = "revision")]
        all_refs: bool,
        #[arg(long)]
        store: PathBuf,
    },
    /// Build a derived path index from verified snapshot members and publish it atomically.
    Index {
        #[arg(long)]
        store: PathBuf,
        #[arg(long)]
        snapshot: String,
        /// Reuse unchanged commits from this published snapshot index.
        #[arg(long)]
        base: Option<String>,
        /// Abort without publishing if the build would exceed this many path changes.
        #[arg(long, default_value_t = 10_000_000)]
        max_changes: usize,
    },
    /// Trace an exact path transition into a captured branch or release tag.
    TraceRelease {
        #[arg(long)]
        store: PathBuf,
        #[arg(long)]
        snapshot: String,
        #[arg(long)]
        fix: Oid,
        #[arg(long)]
        path: PathBuf,
        /// Full captured ref name, such as refs/tags/v1.0.
        #[arg(long)]
        reference: String,
        #[arg(long, default_value_t = 1_000_000)]
        max_edges: usize,
    },
    /// Attribute first-parent merge events to their recorded Git authors in UTC.
    DeveloperTimeline(timeline::Options),
    /// Enrich selected timeline merges with bounded GitHub GraphQL observations.
    GithubEnrich(github::Options),
    /// Export a timeline and its cited relationships as a standalone SQLite graph.
    GraphPack {
        #[arg(long)]
        timeline: PathBuf,
        #[arg(long)]
        directory: PathBuf,
    },
    /// Expose published evidence to MCP clients over standard input and output.
    Mcp(mcp::Options),
    /// Read path history from a published index without reconstructing Git objects.
    History {
        #[arg(long)]
        store: PathBuf,
        #[arg(long)]
        snapshot: String,
        #[arg(long)]
        path: PathBuf,
        #[arg(long)]
        expect: Option<String>,
        /// Refuse oversized results before formatting or emitting a partial history.
        #[arg(long, default_value_t = 100_000)]
        max_facts: usize,
    },
    /// Compare ordered batches of retained flat JSON payloads in one local WhatTheDiff worker.
    CompareJson {
        #[arg(long)]
        store: PathBuf,
        #[arg(long)]
        worker: PathBuf,
        /// Comma-separated payload IDs in artifact order. Repeat for additional batches.
        #[arg(long, required = true)]
        batch: Vec<String>,
    },
    /// Dispatch one A2A 1.0 Architecture request on stdin for two authorized Python payload IDs.
    Architecture {
        #[arg(long)]
        store: PathBuf,
        #[arg(long)]
        before: String,
        #[arg(long)]
        after: String,
    },
    /// Measure commit parent counts with an operator-selected local Vajra binary.
    Measure {
        #[arg(long)]
        store: PathBuf,
        #[arg(long)]
        snapshot: String,
        #[arg(long)]
        vajra: PathBuf,
    },
    /// Rebuild the Git database and compare one path across all parent edges.
    Replay {
        #[arg(long)]
        store: PathBuf,
        #[arg(long)]
        snapshot: String,
        #[arg(long)]
        path: PathBuf,
        #[arg(long)]
        expect: Option<String>,
    },
}

fn stamp() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}
fn tagged(id: Oid) -> String {
    format!("sha1:{id}")
}
fn string(v: &Value) -> Result<&str> {
    v.as_str().context("expected string field")
}
fn oid(v: &Value) -> Result<Oid> {
    Ok(Oid::from_str(
        string(v)?
            .strip_prefix("sha1:")
            .context("expected SHA-1 object ID")?,
    )?)
}

#[derive(PartialEq)]
struct Roots {
    records: Vec<Value>,
    ids: BTreeSet<Oid>,
    head_symbolic: Option<String>,
}

fn local_roots(repo: &Repository) -> Result<Roots> {
    let mut records = Vec::new();
    let mut ids = BTreeSet::new();
    let mut add = |name: &[u8], id: Oid, source: &str| {
        records.push(json!({"name_hex":hex::encode(name),"target":tagged(id),"source":source}));
        ids.insert(id);
    };
    let head_symbolic = repo
        .find_reference("HEAD")?
        .symbolic_target_bytes()
        .map(hex::encode);
    match repo.head() {
        Ok(head) => add(b"HEAD", head.target().context("unresolved HEAD")?, "head"),
        Err(e) if e.code() == git2::ErrorCode::UnbornBranch => {}
        Err(e) => return Err(e.into()),
    }
    let mut refs = Vec::new();
    for reference in repo.references()? {
        let reference = reference?;
        let id = reference.resolve()?.target().context("unresolved ref")?;
        refs.push((reference.name_bytes().to_vec(), id));
    }
    refs.sort();
    for (name, id) in refs {
        add(&name, id, "ref");
    }
    Ok(Roots {
        records,
        ids,
        head_symbolic,
    })
}

fn snapshot_targets(snap: &Value) -> Result<BTreeSet<Oid>> {
    snap["roots"]
        .as_array()
        .context("missing snapshot roots")?
        .iter()
        .map(|r| oid(&r["target"]))
        .collect()
}

fn capture(source: &Path, revision: &str, all_refs: bool, store: &Store) -> Result<Value> {
    let start = stamp();
    let repo = Repository::open(source)?;
    ensure!(
        !repo.is_shallow(),
        "shallow histories are unsupported in this slice"
    );
    let roots = if all_refs {
        local_roots(&repo)?
    } else {
        let id = repo.revparse_single(revision)?.peel_to_commit()?.id();
        Roots {
            records: vec![
                json!({"name_hex":hex::encode(revision),"target":tagged(id),"source":"ref"}),
            ],
            ids: BTreeSet::from([id]),
            head_symbolic: None,
        }
    };
    let odb = repo.odb()?;
    let mut pending: Vec<_> = roots.ids.iter().copied().collect();
    let mut commits = 0;
    let mut entries = BTreeMap::new();
    while let Some(id) = pending.pop() {
        if entries.contains_key(&id) {
            continue;
        }
        let raw = odb
            .read(id)
            .with_context(|| format!("missing Git object {id}"))?;
        ensure!(
            Oid::hash_object(raw.kind(), raw.data())? == id,
            "source object mismatch {id}"
        );
        match raw.kind() {
            ObjectType::Commit => {
                commits += 1;
                let commit = repo.find_commit(id)?;
                pending.push(commit.tree_id());
                pending.extend(commit.parent_ids());
            }
            ObjectType::Tree => {
                for entry in &repo.find_tree(id)? {
                    if entry.filemode() != 0o160000 {
                        pending.push(entry.id());
                    }
                }
            }
            ObjectType::Tag => pending.push(repo.find_tag(id)?.target_id()),
            ObjectType::Blob => {}
            other => bail!("unexpected reachable object {other:?}"),
        }
        entries.insert(id,json!({"oid":tagged(id),"type":raw.kind().str(),"payload":store.put("raw",raw.data())?,"size":raw.len()}));
    }
    if all_refs {
        ensure!(
            roots == local_roots(&repo)?,
            "refs changed during acquisition; retry capture"
        );
    }
    let count = entries.len();
    let inventory = store.record(
        "inventory",
        json!({"entries":entries.into_values().collect::<Vec<_>>()}),
    )?;
    let source_name = source.canonicalize()?.display().to_string();
    let (scope, unknown) = if all_refs {
        (
            "all local refs and HEAD with their reachable Git objects",
            "unfetched remote refs, reflogs, unreachable objects and external gitlink targets outside scope",
        )
    } else {
        (
            "one resolved commit and its complete parent/tree/blob closure",
            "other refs, reflogs, unreachable objects and external gitlink targets outside scope",
        )
    };
    let coverage = json!({"stage":"acquire","scope":scope,"unit":"git_object","eligible":count,"examined":count,"failed":0,"skipped":[],"unknown":[unknown]});
    let policy = store.record("policy",json!({"authorized_sources":[source_name],"allow_remote_inference":false,"include_reflogs":false,"include_unreachable":false,"object_limit_bytes":9007199254740991u64,"worker_limit_bytes":9007199254740991u64,"worker_timeout_ms":9007199254740991u64}))?;
    let backend = json!({"name":"kaona/libgit2","version":env!("CARGO_PKG_VERSION"),"build":store.put("raw",&std::fs::read(std::env::current_exe()?)?)?,"config":policy});
    let selected_commit = if all_refs {
        None
    } else {
        roots.ids.first().copied().map(tagged)
    };
    let boundaries = if all_refs {
        json!([])
    } else {
        json!([{"reason":"selected_commit","oid":selected_commit,"detail":revision}])
    };
    let acquired = store.record("acquisition",json!({"backend":backend,"policy":policy,"started":start,"ended":stamp(),"head_symbolic_hex":roots.head_symbolic,"ref_records":[],"reflog_records":[],"boundaries":boundaries}))?;
    let snapshot = store.record("snapshot",json!({"repository":source_name,"predecessor":null,"object_format":"sha1","roots":roots.records,"inventory":inventory,"acquisition":acquired,"coverage":[coverage]}))?;
    Ok(
        json!({"snapshot":snapshot,"commit":selected_commit,"commits":commits,"roots":roots.records.len(),"objects":count,"coverage":coverage}),
    )
}

fn restore(store: &Store, snapshot: &str, repo: &Repository) -> Result<BTreeSet<Oid>> {
    let snap = store.body("snapshot", snapshot)?;
    let acq = store.body("acquisition", string(&snap["acquisition"])?)?;
    store.body("policy", string(&acq["policy"])?)?;
    store.get("raw", string(&acq["backend"]["build"])?)?;
    let inventory = store.body("inventory", string(&snap["inventory"])?)?;
    let odb = repo.odb()?;
    for entry in inventory["entries"]
        .as_array()
        .context("missing inventory")?
    {
        let bytes = store.get("raw", string(&entry["payload"])?)?;
        let kind = ObjectType::from_str(string(&entry["type"])?).context("invalid Git type")?;
        ensure!(
            entry["size"].as_u64() == Some(bytes.len() as u64)
                && odb.write(kind, &bytes)? == oid(&entry["oid"])?,
            "Git object mismatch {}",
            entry["oid"]
        );
    }
    snapshot_targets(&snap)
}

type Entry = Option<(Oid, i32)>;

fn lookup(
    repo: &Repository,
    cache: &mut HashMap<Oid, Entry>,
    tree: Oid,
    path: &Path,
) -> Result<Entry> {
    if let Some(value) = cache.get(&tree) {
        return Ok(*value);
    }
    let value = match repo.find_tree(tree)?.get_path(path) {
        Ok(entry) => Some((entry.id(), entry.filemode_raw())),
        Err(e) if e.code() == git2::ErrorCode::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    cache.insert(tree, value);
    Ok(value)
}

fn occurrence(entry: Entry, commit: Oid, tree: Oid, path_hex: &str) -> Value {
    entry.map(|(id,mode)|json!({"commit":tagged(commit),"tree":tagged(tree),"object":tagged(id),"path_hex":path_hex,"mode":format!("{mode:06o}"),"byte_range":null})).unwrap_or(Value::Null)
}

fn path_bytes(path: &Path) -> Result<&[u8]> {
    let raw = path.as_os_str().as_encoded_bytes();
    ensure!(
        raw.split(|&b| b == b'/')
            .all(|part| !part.is_empty() && part != b"." && part != b".."),
        "expected literal repository-relative path"
    );
    Ok(raw)
}

fn commit_walk(repo: &Repository, roots: BTreeSet<Oid>) -> Result<git2::Revwalk<'_>> {
    let mut walk = repo.revwalk()?;
    for root in roots {
        let mut object = repo.find_object(root, None)?;
        while let Some(tag) = object.as_tag() {
            object = tag.target()?;
        }
        if object.kind() == Some(ObjectType::Commit) {
            walk.push(object.id())?;
        }
    }
    Ok(walk)
}

fn replay(store: &Store, snapshot: &str, path: &Path, expect: Option<String>) -> Result<Value> {
    let raw = path_bytes(path)?;
    let temp = tempfile::tempdir()?;
    let repo = Repository::init_bare(temp.path())?;
    let roots = restore(store, snapshot, &repo)?;
    let walk = commit_walk(&repo, roots)?;
    let path_hex = hex::encode(raw);
    let mut facts = BTreeMap::new();
    let mut cache = HashMap::new();
    let mut commits = 0;
    for id in walk {
        let child = repo.find_commit(id?)?;
        commits += 1;
        let tree = child.tree_id();
        let after = lookup(&repo, &mut cache, tree, path)?;
        for ordinal in 0..child.parent_count().max(1) {
            let parent = if child.parent_count() > 0 {
                Some(child.parent(ordinal)?)
            } else {
                None
            };
            let mut before = None;
            if let Some(p) = &parent {
                before = lookup(&repo, &mut cache, p.tree_id(), path)?;
            }
            if before == after {
                continue;
            }
            let edge = json!({"child":tagged(child.id()),"child_tree":tagged(tree),"parent":parent.as_ref().map(|p|tagged(p.id())),"parent_tree":parent.as_ref().map(|p|tagged(p.tree_id())),"parent_ordinal":parent.as_ref().map(|_|ordinal)});
            facts.insert((child.id(),ordinal),json!({"kind":"path_delta","edge":edge,"before":parent.as_ref().map(|p|occurrence(before,p.id(),p.tree_id(),&path_hex)),"after":occurrence(after,child.id(),tree,&path_hex)}));
        }
    }
    history_output(
        snapshot,
        &path_hex,
        commits,
        facts.into_values().collect(),
        expect,
    )
}

fn history_output(
    snapshot: &str,
    path_hex: &str,
    commits: usize,
    facts: Vec<Value>,
    expect: Option<String>,
) -> Result<Value> {
    let mut output = json!({"algorithm":"kilo.path-history.v1","snapshot":snapshot,"path_hex":path_hex,"commits_examined":commits});
    output["facts"] = Value::Array(facts);
    let digest = store::digest("path-history", &serde_json::to_vec(&output)?);
    if let Some(expected) = expect {
        ensure!(
            digest == expected,
            "replay differs: expected {expected}, computed {digest}"
        );
    }
    let mut envelope = json!({"digest":digest});
    envelope["result"] = output;
    Ok(envelope)
}

fn main() -> Result<()> {
    let output = match Cli::parse().command {
        Command::Investigate {
            source,
            revision,
            all_refs,
            store,
        } => capture(&source, &revision, all_refs, &Store(store))?,
        Command::Index {
            store,
            snapshot,
            max_changes,
            base,
        } => index::build(&Store(store), &snapshot, max_changes, base.as_deref())?,
        Command::TraceRelease {
            store,
            snapshot,
            fix,
            path,
            reference,
            max_edges,
        } => trace::release(&Store(store), &snapshot, fix, &path, &reference, max_edges)?,

        Command::Mcp(options) => return mcp::serve(options),
        Command::GraphPack {
            timeline,
            directory,
        } => graph::pack(&timeline, &directory)?,
        Command::GithubEnrich(options) => github::run(options)?,
        Command::DeveloperTimeline(options) => timeline::run(options)?,
        Command::History {
            store,
            snapshot,
            path,
            expect,
            max_facts,
        } => index::query(&Store(store), &snapshot, &path, expect, max_facts)?,
        Command::CompareJson {
            store,
            worker,
            batch,
        } => compare::run(&Store(store), &worker, &batch)?,
        Command::Architecture {
            store,
            before,
            after,
        } => architecture::serve(architecture::Investigator {
            store: Store(store),
            before,
            after,
        })?,
        Command::Measure {
            store,
            snapshot,
            vajra,
        } => measure::parent_counts(&Store(store), &snapshot, &vajra)?,
        Command::Replay {
            store,
            snapshot,
            path,
            expect,
        } => replay(&Store(store), &snapshot, &path, expect)?,
    };
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
