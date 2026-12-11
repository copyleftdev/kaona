use git2::{Oid, Repository, Signature, Time};
use serde_json::Value;
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn kaona(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kaona"))
        .args(args)
        .output()
        .unwrap()
}
fn success(output: Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}
fn commit(
    repo: &Repository,
    label: &str,
    function: &str,
    test: Option<&str>,
    parents: &[Oid],
) -> Oid {
    let mut tree = repo.treebuilder(None).unwrap();
    tree.insert("fn", repo.blob(function.as_bytes()).unwrap(), 0o100644)
        .unwrap();
    if let Some(text) = test {
        tree.insert("test", repo.blob(text.as_bytes()).unwrap(), 0o100644)
            .unwrap();
    }
    let tree = repo.find_tree(tree.write().unwrap()).unwrap();
    let sig = Signature::new("KILO", "fixture@example.invalid", &Time::new(978307200, 0)).unwrap();
    let parents: Vec<_> = parents
        .iter()
        .map(|id| repo.find_commit(*id).unwrap())
        .collect();
    repo.commit(
        None,
        &sig,
        &sig,
        &format!("{label}\n"),
        &tree,
        &parents.iter().collect::<Vec<_>>(),
    )
    .unwrap()
}
fn member(store: &Path, id: &str) -> std::path::PathBuf {
    store.join("objects").join(&id[..2]).join(&id[2..])
}

#[test]
fn sealed_history_survives_source_removal_and_detects_corruption() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("source");
    let store = temp.path().join("store");
    let gold: Value =
        serde_json::from_str(include_str!("../docs/contracts/golden-vectors.json")).unwrap();
    let repo = Repository::init_bare(&source).unwrap();
    let a = commit(&repo, "A", "fn old", Some("check old"), &[]);
    let b = commit(&repo, "B", "fn new", Some("check new"), &[a]);
    let c = commit(&repo, "C", "fn old", None, &[a]);
    let m = commit(&repo, "M", "fn new", None, &[b, c]);
    assert_eq!(m.to_string(), gold["commits"]["M"]);
    repo.reference("refs/heads/main", m, false, "fixture")
        .unwrap();
    repo.set_head("refs/heads/main").unwrap();
    drop(repo);
    let capture = success(kaona(&[
        "investigate",
        source.to_str().unwrap(),
        "--store",
        store.to_str().unwrap(),
    ]));
    let snapshot = capture["snapshot"].as_str().unwrap();
    let args = [
        "replay",
        "--snapshot",
        snapshot,
        "--store",
        store.to_str().unwrap(),
        "--path",
        "test",
    ];
    let first = success(kaona(&args));
    fs::remove_dir_all(&source).unwrap();
    let expected = first["digest"].as_str().unwrap();
    let mut check = args.to_vec();
    check.extend(["--expect", expected]);
    assert_eq!(first, success(kaona(&check)));
    let facts = first["result"]["facts"].as_array().unwrap();
    assert!(facts.contains(&gold["merge_fact"]));
    assert_eq!(facts.iter().filter(|f| f["after"].is_null()).count(), 2);
    assert!(
        facts
            .iter()
            .any(|f| f["edge"]["child"] == format!("sha1:{c}") && f["after"].is_null())
    );
    assert_eq!(first["result"]["commits_examined"], 4);
    check.pop();
    check.push("bad-digest");
    assert!(!kaona(&check).status.success());
    let blob = fs::read_dir(store.join("objects"))
        .unwrap()
        .flat_map(|dir| fs::read_dir(dir.unwrap().path()).unwrap())
        .map(|e| e.unwrap().path())
        .find(|p| fs::read(p).unwrap() == b"check old")
        .unwrap();
    fs::write(&blob, b"tampered").unwrap();
    let error = kaona(&args);
    assert!(!error.status.success());
    assert!(String::from_utf8_lossy(&error.stderr).contains("integrity failure"));
    fs::remove_file(blob).unwrap();
    assert!(String::from_utf8_lossy(&kaona(&args).stderr).contains("missing raw member"));
    assert!(member(&store, snapshot).is_file());
}

#[test]
fn all_refs_include_independent_histories_and_noncommit_tags() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("repo");
    let store = temp.path().join("store");
    let repo = Repository::init_bare(&source).unwrap();
    let main = commit(&repo, "main", "one", None, &[]);
    let side = commit(&repo, "side", "two", None, &[main]);
    let detached = commit(&repo, "detached", "three", None, &[main]);
    let tagged_only = commit(&repo, "tag only", "four", None, &[]);
    repo.reference("refs/heads/main", main, false, "").unwrap();
    repo.reference("refs/heads/side", side, false, "").unwrap();
    repo.set_head_detached(detached).unwrap();
    let sig = Signature::now("Fixture", "fixture@example.invalid").unwrap();
    let tag = repo
        .tag(
            "archive",
            &repo.find_object(tagged_only, None).unwrap(),
            &sig,
            "archived",
            false,
        )
        .unwrap();
    let nested = repo
        .tag(
            "outer",
            &repo.find_object(tag, None).unwrap(),
            &sig,
            "outer",
            false,
        )
        .unwrap();
    let blob = repo.blob(b"orphan blob").unwrap();
    repo.reference("refs/tags/data", blob, false, "").unwrap();
    drop(repo);
    let capture = success(kaona(&[
        "investigate",
        source.to_str().unwrap(),
        "--all-refs",
        "--store",
        store.to_str().unwrap(),
    ]));
    assert_eq!(capture["commits"], 4);
    assert_eq!(capture["roots"], 6);
    let snapshot = capture["snapshot"].as_str().unwrap();
    let read = |id: &str| -> Value {
        serde_json::from_slice(&fs::read(member(&store, id)).unwrap()).unwrap()
    };
    let snap = read(snapshot);
    let inventory = read(snap["body"]["inventory"].as_str().unwrap());
    let entries = inventory["body"]["entries"].as_array().unwrap();
    for id in [tag, nested, blob] {
        assert!(entries.iter().any(|e| e["oid"] == format!("sha1:{id}")));
    }
    fs::remove_dir_all(source).unwrap();
    let replay = success(kaona(&[
        "replay",
        "--snapshot",
        snapshot,
        "--store",
        store.to_str().unwrap(),
        "--path",
        "fn",
    ]));
    assert_eq!(replay["result"]["commits_examined"], 4);
}

#[cfg(unix)]
#[test]
fn indexed_reads_match_replay_across_merge_modes_and_failed_publication() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let temp = tempfile::tempdir().unwrap();
    let store = temp.path().join("store");
    let src = temp.path().join("source");
    let repo = Repository::init_bare(&src).unwrap();
    let blob = repo.blob(b"constant bytes").unwrap();
    let signature = Signature::now("KILO", "fixture@example.invalid").unwrap();
    let make = |label: &str, mode: i32, directory: bool, parents: &[Oid]| {
        let mut tree = repo.treebuilder(None).unwrap();
        tree.insert(b"raw\xff".as_slice(), blob, mode).unwrap();
        let child_tree = tree.write().unwrap();
        let mut root = repo.treebuilder(None).unwrap();
        if directory {
            root.insert("slot", child_tree, 0o040000).unwrap();
        } else {
            root.insert("slot", blob, 0o100644).unwrap();
        }
        let root = repo.find_tree(root.write().unwrap()).unwrap();
        let parents: Vec<_> = parents
            .iter()
            .map(|id| repo.find_commit(*id).unwrap())
            .collect();
        repo.commit(
            None,
            &signature,
            &signature,
            label,
            &root,
            &parents.iter().collect::<Vec<_>>(),
        )
        .unwrap()
    };
    let root = make("root", 0o100644, true, &[]);
    let mode = make("mode", 0o100755, true, &[root]);
    let file = make("file", 0o100644, false, &[root]);
    let same = make("same", 0o100644, true, &[root]);
    let merge = make("merge", 0o100755, true, &[mode, file, same]);
    repo.reference("refs/heads/main", merge, false, "fixture")
        .unwrap();
    repo.set_head("refs/heads/main").unwrap();
    let captured = success(kaona(&[
        "investigate",
        src.to_str().unwrap(),
        "--store",
        store.to_str().unwrap(),
    ]));
    let flags = [
        "--snapshot",
        captured["snapshot"].as_str().unwrap(),
        "--store",
        store.to_str().unwrap(),
    ];
    let build = |budget: usize| {
        Command::new(env!("CARGO_BIN_EXE_kaona"))
            .arg("index")
            .args(flags)
            .arg("--max-changes")
            .arg(budget.to_string())
            .output()
            .unwrap()
    };
    let query = |cmd: &str, path: &[u8]| {
        Command::new(env!("CARGO_BIN_EXE_kaona"))
            .arg(cmd)
            .args(flags)
            .arg("--path")
            .arg(OsStr::from_bytes(path))
            .output()
            .unwrap()
    };
    assert!(!build(1).status.success());
    assert!(!query("history", b"slot").status.success());
    let count = success(build(100))["path_changes"].as_u64().unwrap() as usize;
    for budget in 0..count {
        assert!(!build(budget).status.success());
        assert!(query("history", b"slot").status.success());
    }
    assert_eq!(success(build(count))["path_changes"], count);
    let limited = Command::new(env!("CARGO_BIN_EXE_kaona"))
        .arg("history")
        .args(flags)
        .args(["--path", "slot", "--max-facts", "0"])
        .output()
        .unwrap();
    assert!(!limited.status.success());
    assert!(limited.stdout.is_empty());
    for path in [b"slot/raw\xff".as_slice(), b"slot", b"absent"] {
        assert_eq!(
            success(query("replay", path)),
            success(query("history", path))
        );
    }
}

#[test]
fn incremental_generation_survives_rewrites_deletions_and_retry() {
    let temp = tempfile::tempdir().unwrap();
    let store_path = temp.path().join("store");
    let store = store_path.to_str().unwrap();
    let source = temp.path().join("repo");
    let repo = Repository::init_bare(&source).unwrap();
    let root = commit(&repo, "root", "base", None, &[]);
    let gone = commit(&repo, "old main", "removed", None, &[root]);
    let deleted = commit(&repo, "side", "obsolete", Some("obsolete"), &[root]);
    let empty = commit(&repo, "unchanged tree", "base", None, &[root]);
    let head = |name, id| {
        repo.reference(name, id, true, "fixture").unwrap();
    };
    head("refs/heads/main", gone);
    head("refs/heads/side", deleted);
    head("refs/heads/keep", empty);
    repo.set_head("refs/heads/main").unwrap();
    let capture = || {
        success(kaona(&[
            "investigate",
            source.to_str().unwrap(),
            "--all-refs",
            "--store",
            store,
        ]))["snapshot"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let base = capture();
    let build = |id: &str, extra: &[&str]| {
        let mut args = vec!["index", "--store", store, "--snapshot", id];
        args.extend_from_slice(extra);
        kaona(&args)
    };
    success(build(&base, &[]));
    let query = |id, cmd, path| {
        success(kaona(&[
            cmd,
            "--store",
            store,
            "--snapshot",
            id,
            "--path",
            path,
        ]))
    };
    let previous = query(&base, "history", "fn");
    let replacement = commit(&repo, "rewrite", "new", None, &[root]);
    let advance = commit(&repo, "advance", "base", Some("added"), &[empty]);
    head("refs/heads/main", replacement);
    head("refs/heads/keep", advance);
    head("refs/heads/added", advance);
    repo.find_reference("refs/heads/side")
        .unwrap()
        .delete()
        .unwrap();
    let next = capture();
    fs::remove_dir_all(source).unwrap();
    let reused = success(build(&next, &["--base", &base]));
    assert_eq!(reused["reused_commits"], 2);
    assert_eq!(reused["commits"], 4);
    let paths = ["fn", "test", "missing"];
    let expected = paths.map(|p| query(&next, "replay", p));
    for (p, want) in paths.iter().zip(&expected) {
        assert_eq!(query(&next, "history", p), *want);
    }
    assert!(
        !build(&next, &["--base", &base, "--max-changes", "1"])
            .status
            .success()
    );
    assert_eq!(query(&next, "history", "fn"), expected[0]);
    assert_eq!(query(&base, "history", "fn"), previous);
    assert_eq!(success(build(&next, &["--base", &base])), reused);
    let full = success(build(&next, &[]));
    assert_eq!(full["path_changes"], reused["path_changes"]);
    for (p, want) in paths.iter().zip(&expected) {
        assert_eq!(query(&next, "history", p), *want);
    }
}

#[test]
fn release_trace_distinguishes_original_backport_lookalike_and_revert() {
    let temp = tempfile::tempdir().unwrap();
    let store_path = temp.path().join("store");
    let store = store_path.to_str().unwrap();
    let source = temp.path().join("repo");
    let repo = Repository::init_bare(&source).unwrap();
    let root = commit(&repo, "root", "old", None, &[]);
    let fix = commit(&repo, "fix", "fixed", None, &[root]);
    let maint = commit(&repo, "maint", "old", Some("maintenance"), &[root]);
    let backport = commit(
        &repo,
        "maintenance update",
        "fixed",
        Some("maintenance"),
        &[maint],
    );
    let lookalike = commit(&repo, "fix", "almost fixed", Some("maintenance"), &[maint]);
    let reverted = commit(&repo, "revert", "old", None, &[fix]);
    repo.reference("refs/heads/main", fix, false, "").unwrap();
    repo.set_head("refs/heads/main").unwrap();
    let sig = Signature::now("Release", "r@example.invalid").unwrap();
    let cases = [
        ("main-release", fix, true, true, Some(fix)),
        ("maintenance", backport, false, true, Some(backport)),
        ("lookalike", lookalike, false, false, None),
        ("reverted", reverted, true, false, Some(fix)),
    ];
    for (name, tip, ..) in cases {
        repo.tag(
            name,
            &repo.find_object(tip, None).unwrap(),
            &sig,
            name,
            false,
        )
        .unwrap();
    }
    let capture = success(kaona(&[
        "investigate",
        source.to_str().unwrap(),
        "--all-refs",
        "--store",
        store,
    ]));
    fs::remove_dir_all(source).unwrap();
    let fix_arg = fix.to_string();
    for (name, tip, original, landed, edge) in cases {
        let reference = format!("refs/tags/{name}");
        let args = [
            "trace-release",
            "--store",
            store,
            "--snapshot",
            capture["snapshot"].as_str().unwrap(),
            "--fix",
            &fix_arg,
            "--path",
            "fn",
            "--reference",
            &reference,
        ];
        let trace = success(kaona(&args));
        assert_eq!(trace["tip"], format!("sha1:{tip}"));
        assert_eq!(trace["original_in_history"], original);
        assert_eq!(trace["tip_matches_fix_path"], landed);
        assert_eq!(trace["semantic_equivalence"], "unresolved");
        let matches = trace["matching_parent_edges"].as_array().unwrap();
        assert_eq!(matches.len(), usize::from(edge.is_some()));
        if let Some(id) = edge {
            assert_eq!(matches[0]["child"], format!("sha1:{id}"));
            assert_eq!(matches[0]["parent_ordinal"], 0);
        }
        let mut limited = args.to_vec();
        limited.extend(["--max-edges", "1"]);
        assert!(!kaona(&limited).status.success());
    }
}

#[test]
fn developer_timeline_offline_window_and_exclusions() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("repo");
    let store_path = temp.path().join("store");
    let store = store_path.to_str().unwrap();
    let repo = Repository::init_bare(&source).unwrap();
    let root = commit(&repo, "root", "a", None, &[]);
    let side = commit(&repo, "topic", "b", None, &[root]);
    let merged = commit(
        &repo,
        "Merge pull request #23 from fork/topic",
        "b",
        None,
        &[root, side],
    );
    let end = commit(&repo, "other merge", "b", None, &[merged, side]);
    repo.set_head_detached(end).unwrap();
    let capture = success(kaona(&[
        "investigate",
        source.to_str().unwrap(),
        "--store",
        store,
    ]));
    fs::remove_dir_all(&source).unwrap();
    let base = [
        "developer-timeline",
        "--snapshot",
        capture["snapshot"].as_str().unwrap(),
        "--store",
        store,
    ];
    let run = |extra: &[&str]| {
        let mut args = base.to_vec();
        args.extend_from_slice(extra);
        kaona(&args)
    };
    let r = success(run(&["--since", "2001-01-01", "--until", "2001-01-01"]));
    assert_eq!(r["first_parent_commits_examined"], 3);
    assert_eq!(r["matched"], 1);
    assert_eq!(r["excluded"], 1);
    assert_eq!(r["events"][0]["commit"], format!("sha1:{end}"));
    assert_eq!(r["events"][1]["pr_number_text"], "23");
    assert_eq!(r["yearly"][0]["author_name"], "KILO");
    assert_eq!(
        success(run(&["--since", "2001-01-02"]))["merges_in_window"],
        0
    );
    assert!(!run(&["--max-commits", "2"]).status.success());
    let all = success(run(&["--attribution", "--max-commits", "4"]));
    assert_eq!(all["reachable_commits_examined"], 4);
    assert_eq!(all["pairs"][0]["count"], 4);
    assert_eq!(all["different_names"], 0);
    assert!(
        all["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["commit"] == format!("sha1:{side}"))
    );
    assert!(
        !run(&["--attribution", "--max-commits", "3"])
            .status
            .success()
    );
    assert_eq!(
        success(run(&["--attribution", "--since", "2001-01-02"]))["commits_in_window"],
        0
    );
}

#[test]
fn graph_pack_preserves_evidence_and_separates_identities() {
    use std::io::Read;
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("timeline.json");
    let event = serde_json::json!({"commit":"sha1:0000000000000000000000000000000000000001",
        "committer_unix":42,"author_name_hex":"41","pr_number_text":"7",
        "pr_observation":{"author":"41","merger":"sam","reviews":[["sam","APPROVED"]],
        "github_evidence":{"merge_commit_check_suites":{"nodes":[{"workflowRun":null},{"workflowRun":{"url":"https://example.invalid/run/9"}}]}}}});
    let timeline = serde_json::json!({"algorithm":"kilo.developer-timeline.v1","snapshot":"example","tip":event["commit"],"events":[event],"merges_in_window":1});
    let bytes = serde_json::to_vec(&timeline).unwrap();
    fs::write(&input, &bytes).unwrap();
    let args = [
        "graph-pack",
        "--timeline",
        input.to_str().unwrap(),
        "--directory",
        temp.path().to_str().unwrap(),
    ];
    let receipt = success(kaona(&args));
    assert_eq!(success(kaona(&args)), receipt);
    assert_eq!(receipt["edges"], 6);
    let file = receipt["file"].as_str().unwrap();
    let db =
        rusqlite::Connection::open_with_flags(file, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    let count: i64 = db
        .query_row("SELECT count(*) FROM node WHERE key='41'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 2);
    let packed: Vec<u8> = db
        .query_row("SELECT timeline_zlib FROM source", [], |r| r.get(0))
        .unwrap();
    let mut recovered = Vec::new();
    flate2::read::ZlibDecoder::new(&packed[..])
        .read_to_end(&mut recovered)
        .unwrap();
    assert_eq!(recovered, bytes);
    drop(db);
    fs::write(file, b"bad local graph").unwrap();
    assert!(!kaona(&args).status.success());
}
