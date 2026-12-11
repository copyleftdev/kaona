//! Derived index. A reader opens one completed generation and never writes to it.

use crate::{Entry, Store, commit_walk, history_output, occurrence, path_bytes, restore, tagged};
use anyhow::{Context, Result, ensure};
use git2::{Oid, Repository};
use rusqlite::{Connection, OpenFlags, Statement, params};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path};

const SCHEMA: &str = "
    CREATE TABLE metadata(snapshot TEXT PRIMARY KEY, commits INTEGER NOT NULL) STRICT;
    CREATE TABLE changes(
        path BLOB NOT NULL, child BLOB NOT NULL, ordinal INTEGER NOT NULL,
        tree BLOB NOT NULL, parent BLOB, previous_tree BLOB,
        old_id BLOB, old_mode INTEGER, new_id BLOB, new_mode INTEGER,
        PRIMARY KEY(path, child, ordinal),
        CHECK ((parent IS NULL) = (previous_tree IS NULL)),
        CHECK ((parent IS NULL) = (ordinal = -1)),
        CHECK ((old_id IS NULL) = (old_mode IS NULL)),
        CHECK ((new_id IS NULL) = (new_mode IS NULL)),
        CHECK (old_id IS NOT NULL OR new_id IS NOT NULL)
    ) STRICT, WITHOUT ROWID;
    CREATE TABLE members(child BLOB PRIMARY KEY) STRICT, WITHOUT ROWID;
    CREATE INDEX changes_by_child ON changes(child);
    PRAGMA user_version=2;";

struct Edge {
    child: Oid,
    ordinal: i64,
    tree: Oid,
    parent: Option<Oid>,
    previous_tree: Option<Oid>,
}

struct Subtree {
    prefix: Vec<u8>,
    before: Option<Oid>,
    after: Option<Oid>,
}

type Children = BTreeMap<Vec<u8>, (Entry, Entry)>;

fn children(repo: &Repository, work: &Subtree) -> Result<Children> {
    let mut names = Children::new();
    for (old, root) in [(true, work.before), (false, work.after)] {
        if let Some(id) = root {
            for entry in &repo.find_tree(id)? {
                let pair = names.entry(entry.name_bytes().to_vec()).or_default();
                let side = if old { &mut pair.0 } else { &mut pair.1 };
                ensure!(side.is_none(), "duplicate Git tree entry in {id}");
                *side = Some((entry.id(), entry.filemode_raw()));
            }
        }
    }
    Ok(names)
}

fn directory(entry: Entry) -> Option<Oid> {
    entry
        .filter(|(_, mode)| *mode == 0o040000)
        .map(|(id, _)| id)
}

fn index_edge(
    repo: &Repository,
    stmt: &mut Statement<'_>,
    edge: &Edge,
    budget: &mut usize,
) -> Result<()> {
    let mut pending = vec![Subtree {
        prefix: vec![],
        before: edge.previous_tree,
        after: Some(edge.tree),
    }];
    while let Some(work) = pending.pop() {
        if work.before == work.after {
            continue;
        }
        for (name, (old, new)) in children(repo, &work)? {
            if old == new {
                continue;
            }
            *budget = budget
                .checked_sub(1)
                .context("path change budget exhausted")?;
            let mut path = work.prefix.clone();
            if !path.is_empty() {
                path.push(b'/');
            }
            path.extend_from_slice(&name);
            stmt.execute(params![
                &path,
                edge.child.as_bytes(),
                edge.ordinal,
                edge.tree.as_bytes(),
                edge.parent.as_ref().map(Oid::as_bytes),
                edge.previous_tree.as_ref().map(Oid::as_bytes),
                old.as_ref().map(|e| e.0.as_bytes()),
                old.map(|e| e.1),
                new.as_ref().map(|e| e.0.as_bytes()),
                new.map(|e| e.1)
            ])?;
            let before = directory(old);
            let after = directory(new);
            if before != after {
                pending.push(Subtree {
                    prefix: path,
                    before,
                    after,
                });
            }
        }
    }
    Ok(())
}

fn populate(
    db: &mut Connection,
    store: &Store,
    snapshot: &str,
    limit: usize,
    reuse: bool,
) -> Result<(usize, usize, usize)> {
    let tmp = tempfile::tempdir()?;
    let repo = Repository::init_bare(tmp.path())?;
    let roots = restore(store, snapshot, &repo)?;
    let tx = db.transaction()?;
    tx.execute_batch(SCHEMA)?;
    let mut commits = 0usize;
    let mut budget = limit;
    let mut reused = 0;
    let mut members = tx.prepare("INSERT INTO members VALUES(?)")?;
    let mut copy = if reuse {
        Some((
            tx.prepare("SELECT EXISTS(SELECT 1 FROM base.members WHERE child=?)")?,
            tx.prepare("INSERT INTO changes SELECT * FROM base.changes WHERE child=? LIMIT ?")?,
        ))
    } else {
        None
    };
    {
        let mut stmt = tx.prepare("INSERT INTO changes VALUES(?,?,?,?,?,?,?,?,?,?)")?;
        for id in commit_walk(&repo, roots)? {
            let id = id?;
            members.execute([id.as_bytes()])?;
            commits = commits.checked_add(1).context("commit count overflow")?;
            if let Some((exists, copy_rows)) = &mut copy
                && exists.query_row([id.as_bytes()], |row| row.get::<_, bool>(0))?
            {
                let cap = i64::try_from(budget.saturating_add(1)).unwrap_or(i64::MAX);
                let copied = copy_rows.execute(params![id.as_bytes(), cap])?;
                budget = budget
                    .checked_sub(copied)
                    .context("path change budget exhausted")?;
                reused += 1;
                continue;
            }
            let child = repo.find_commit(id)?;
            for i in 0..child.parent_count().max(1) {
                let parent = if child.parent_count() == 0 {
                    None
                } else {
                    Some(child.parent(i)?)
                };
                let edge = Edge {
                    child: child.id(),
                    tree: child.tree_id(),
                    ordinal: if parent.is_some() {
                        i64::try_from(i)?
                    } else {
                        -1
                    },
                    parent: parent.as_ref().map(|p| p.id()),
                    previous_tree: parent.as_ref().map(|p| p.tree_id()),
                };
                index_edge(&repo, &mut stmt, &edge, &mut budget)?;
            }
        }
    }
    tx.execute(
        "INSERT INTO metadata VALUES(?,?)",
        params![snapshot, i64::try_from(commits)?],
    )?;
    drop(copy);
    drop(members);
    tx.commit()?;
    Ok((commits, limit - budget, reused))
}

pub fn build(store: &Store, snapshot: &str, limit: usize, base: Option<&str>) -> Result<Value> {
    store.body("snapshot", snapshot)?;
    let dir = store.0.join("indexes");
    fs::create_dir_all(&dir)?;
    let stage = tempfile::NamedTempFile::new_in(&dir)?;
    let mut db = Connection::open(stage.path())?;
    if let Some(base) = base {
        store.body("snapshot", base)?;
        let path = dir.join(format!("{base}.sqlite")).canonicalize()?;
        let uri =
            url::Url::from_file_path(path).map_err(|_| anyhow::anyhow!("invalid index path"))?;
        db.execute("ATTACH DATABASE ? AS base", [format!("{uri}?mode=ro")])?;
        let version: i64 = db.query_row("PRAGMA base.user_version", [], |row| row.get(0))?;
        ensure!(
            version == 2,
            "rebuild the base with kaona index before incremental indexing"
        );
        let matches: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM base.metadata WHERE snapshot=?)",
            [base],
            |row| row.get(0),
        )?;
        ensure!(matches, "base index snapshot mismatch");
    }
    let (commits, changes, reused) = populate(&mut db, store, snapshot, limit, base.is_some())?;
    db.close().map_err(|(_, err)| err)?;
    stage.as_file().sync_all()?;
    stage.persist(dir.join(format!("{snapshot}.sqlite")))?;
    fs::File::open(dir)?.sync_all()?;
    Ok(
        json!({"snapshot":snapshot,"commits":commits,"path_changes":changes,"reused_commits":reused}),
    )
}

fn row_oid(row: &rusqlite::Row<'_>, index: usize) -> Result<Option<Oid>> {
    let bytes: Option<Vec<u8>> = row.get(index)?;
    Ok(bytes.as_deref().map(Oid::from_bytes).transpose()?)
}

fn row_entry(row: &rusqlite::Row<'_>, index: usize) -> Result<Entry> {
    let id = row_oid(row, index)?;
    let mode: Option<i32> = row.get(index + 1)?;
    ensure!(
        id.is_some() == mode.is_some(),
        "incomplete indexed occurrence"
    );
    Ok(id.zip(mode))
}

fn fact(row: &rusqlite::Row<'_>, path_hex: &str) -> Result<Value> {
    let child = row_oid(row, 0)?.context("missing child")?;
    let ordinal: i64 = row.get(1)?;
    let tree = row_oid(row, 2)?.context("missing child tree")?;
    let parent = row_oid(row, 3)?;
    let old_tree = row_oid(row, 4)?;
    ensure!(
        parent.is_some() == old_tree.is_some() && parent.is_some() == (ordinal >= 0),
        "invalid parent edge"
    );
    let old = row_entry(row, 5)?;
    let new = row_entry(row, 7)?;
    let before = parent
        .zip(old_tree)
        .map(|(id, tree)| occurrence(old, id, tree, path_hex));
    Ok(
        json!({"kind":"path_delta","edge":{"child":tagged(child),"child_tree":tagged(tree),
        "parent":parent.map(tagged),"parent_tree":old_tree.map(tagged),"parent_ordinal":parent.map(|_|ordinal)},
        "before":before,"after":occurrence(new,child,tree,path_hex)}),
    )
}

pub fn query(
    store: &Store,
    snapshot: &str,
    path: &Path,
    expect: Option<String>,
    max_facts: usize,
) -> Result<Value> {
    let raw = path_bytes(path)?;
    let path_hex = hex::encode(raw);
    store.body("snapshot", snapshot)?;
    let index = store.0.join("indexes").join(format!("{snapshot}.sqlite"));
    let db = Connection::open_with_flags(&index, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("open path index {}; run kaona index first", index.display()))?;
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    ensure!(
        (1..=2).contains(&version),
        "unsupported path index version {version}"
    );
    let commits: i64 = db.query_row(
        "SELECT commits FROM metadata WHERE snapshot=?",
        [snapshot],
        |r| r.get(0),
    )?;
    let mut stmt = db.prepare(
        "SELECT child,ordinal,tree,parent,previous_tree,old_id,old_mode,new_id,new_mode
        FROM changes WHERE path=? ORDER BY child,ordinal",
    )?;
    let mut rows = stmt.query([raw])?;
    let mut facts = Vec::new();
    for _ in 0..max_facts {
        let Some(row) = rows.next()? else { break };
        facts.push(fact(row, &path_hex)?);
    }
    if facts.len() == max_facts {
        ensure!(
            rows.next()?.is_none(),
            "query exceeds --max-facts {max_facts}"
        );
    }
    history_output(
        snapshot,
        &path_hex,
        usize::try_from(commits)?,
        facts,
        expect,
    )
}
