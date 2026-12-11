//! Compare immutable path transitions with the ancestry and landed tree of a captured ref.
use crate::{Store, lookup, occurrence, oid, path_bytes, restore, tagged};
use anyhow::{Context, Result, ensure};
use git2::{Oid, Repository};
use serde_json::{Value, json};
use std::{collections::HashMap, path::Path};

pub fn release(
    store: &Store,
    snapshot: &str,
    fix: Oid,
    path: &Path,
    reference: &str,
    max_edges: usize,
) -> Result<Value> {
    let path_hex = hex::encode(path_bytes(path)?);
    let body = store.body("snapshot", snapshot)?;
    let named = body["roots"]
        .as_array()
        .context("missing roots")?
        .iter()
        .find(|r| r["name_hex"] == hex::encode(reference))
        .context("ref absent from captured roots")?;
    let target = oid(&named["target"])?;
    let temp = tempfile::tempdir()?;
    let repo = Repository::init_bare(temp.path())?;
    restore(store, snapshot, &repo)?;
    let release = repo.find_object(target, None)?.peel_to_commit()?;
    let original = repo.find_commit(fix)?;
    ensure!(
        original.parent_count() == 1,
        "select a fix with one unambiguous parent"
    );
    let parent = original.parent(0)?;
    let mut cache = HashMap::new();
    let before = lookup(&repo, &mut cache, parent.tree_id(), path)?;
    let after = lookup(&repo, &mut cache, original.tree_id(), path)?;
    ensure!(before != after, "selected fix leaves the path unchanged");
    let landed = lookup(&repo, &mut cache, release.tree_id(), path)?;
    let mut walk = repo.revwalk()?;
    walk.push(release.id())?;
    let mut matches = Vec::new();
    let mut edges = 0usize;
    let mut original_in_history = false;
    for id in walk {
        let child = repo.find_commit(id?)?;
        original_in_history |= child.id() == fix;
        edges = edges
            .checked_add(child.parent_count().max(1))
            .context("edge count overflow")?;
        ensure!(edges <= max_edges, "trace exceeds --max-edges {max_edges}");
        if lookup(&repo, &mut cache, child.tree_id(), path)? != after {
            continue;
        }
        for (ordinal, ancestor) in child.parents().enumerate() {
            if lookup(&repo, &mut cache, ancestor.tree_id(), path)? == before {
                matches.push((
                    child.id(),
                    ordinal,
                    json!({"child":tagged(child.id()),
                    "tree":tagged(child.tree_id()),"parent":tagged(ancestor.id()),
                    "parent_tree":tagged(ancestor.tree_id()),"parent_ordinal":ordinal}),
                ));
            }
        }
    }
    matches.sort_by_key(|(id, ordinal, _)| (*id, *ordinal));
    Ok(
        json!({"algorithm":"kilo.release-path-transition.v1","snapshot":snapshot,
        "path_hex":path_hex,"fix":tagged(fix),"fix_parent":tagged(parent.id()),
        "fix_tree":tagged(original.tree_id()),"fix_parent_tree":tagged(parent.tree_id()),
        "before":occurrence(before,parent.id(),parent.tree_id(),&path_hex),
        "after":occurrence(after,fix,original.tree_id(),&path_hex),
        "reference":reference,"ref_target":tagged(target),"tip":tagged(release.id()),
        "tip_tree":tagged(release.tree_id()),"tip_occurrence":occurrence(landed,release.id(),release.tree_id(),&path_hex),
        "original_in_history":original_in_history,"tip_matches_fix_path":landed == after,
        "matching_parent_edges":matches.into_iter().map(|(_,_,edge)|edge).collect::<Vec<_>>(),
        "edges_examined_including_roots":edges,"semantic_equivalence":"unresolved"}),
    )
}
