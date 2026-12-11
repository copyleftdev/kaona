"""Replay a live Jev transcript and test three synthetic review histories offline."""
import ast
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
PROJECT = HERE.parents[1]
NAME = b"test_retry.py"
BASE = """def test_retry(store):
    store.write("request")
    store.retry("request")
"""
ASSERTION = "    assert store.write_count == 1\n"
ENV = dict(os.environ, GIT_AUTHOR_NAME="KILO", GIT_COMMITTER_NAME="KILO",
           GIT_AUTHOR_EMAIL="fixture@example.invalid", GIT_COMMITTER_EMAIL="fixture@example.invalid",
           GIT_AUTHOR_DATE="2001-01-01T00:00:00Z", GIT_COMMITTER_DATE="2001-01-01T00:00:00Z",
           GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)


def git(repo, *args, data=b""):
    return subprocess.check_output(["git", "-C", repo, *args], input=data, env=ENV).decode().strip()


def kilo(*args):
    cmd = ["cargo", "run", "--offline", "--locked", "--quiet", "--", *args]
    return json.loads(subprocess.check_output(cmd, cwd=PROJECT))


def build_commit(repo, label, assertion, parents):
    text = BASE + (ASSERTION if assertion else "")
    blob = git(repo, "hash-object", "-w", "--stdin", data=text.encode())
    tree = git(repo, "mktree", data=b"100644 blob " + blob.encode() + b"\t" + NAME + b"\n")
    flags = [flag for parent in parents for flag in ("-p", parent)]
    return git(repo, "commit-tree", tree, *flags, data=(label + "\n").encode())


def read_member(store, ident):
    return (store / "objects" / ident[:2] / ident[2:]).read_bytes()


def has_assertion(text):
    # Deliberately narrow signature: the exact assertion inside the retry test.
    target = ast.dump(ast.parse(ASSERTION.strip()).body[0])
    return any(isinstance(fn, ast.FunctionDef) and fn.name == "test_retry"
               and any(ast.dump(node) == target for node in fn.body)
               for fn in ast.parse(text).body)


def run_case(path, initial, landed):
    source, store = path / "source", path / "store"
    source.mkdir(parents=True)
    git(source, "init", "--bare", "--object-format=sha1", "--quiet")
    base = build_commit(source, "common base", False, [])
    review = build_commit(source, "version seen by reviewer", initial, [base])
    revised = build_commit(source, "subsequent revision", True, [review])
    main = build_commit(source, "parallel main commit", False, [base])
    merge = build_commit(source, "integration", landed, [main, revised])
    git(source, "update-ref", "refs/heads/main", merge)
    git(source, "symbolic-ref", "HEAD", "refs/heads/main")
    capture = kilo("investigate", source, "--all-refs", "--store", store)
    shutil.rmtree(source)
    report = kilo("replay", "--store", store, "--snapshot", capture["snapshot"], "--path", NAME.decode())
    facts = report["result"]["facts"]
    if report["result"]["commits_examined"] != 5:
        raise RuntimeError("unexpected history coverage")

    snapshot = json.loads(read_member(store, capture["snapshot"]))["body"]
    inventory = json.loads(read_member(store, snapshot["inventory"]))["body"]
    blobs = {e["oid"]: e["payload"] for e in inventory["entries"] if e["type"] == "blob"}

    def state_on_edge(parent, child, parent_state):
        edges = [f for f in facts if f["edge"]["child"] == "sha1:" + child
                 and f["edge"]["parent"] == ("sha1:" + parent if parent else None)]
        if not edges:
            return parent_state
        fact, = edges
        before = fact["before"]["object"] if fact["before"] else None
        if before != parent_state:
            raise RuntimeError("inconsistent parent-relative delta")
        return fact["after"]["object"] if fact["after"] else None

    base_blob = state_on_edge(None, base, None)
    reviewed_blob = state_on_edge(base, review, base_blob)
    revised_blob = state_on_edge(review, revised, reviewed_blob)
    merged_blob = state_on_edge(revised, merge, revised_blob)
    states = [has_assertion(read_member(store, blobs[oid]))
              for oid in (reviewed_blob, revised_blob, merged_blob)]
    before, after, final = states
    if before:
        verdict = "pre_existing_at_review"
    elif after and final:
        verdict = "appeared_after_review_and_landed"
    elif after:
        verdict = "added_then_removed_at_integration"
    else:
        verdict = "no_matching_addition"
    return dict(assertion_present=states, verdict=verdict, review_commit=review,
                revised_commit=revised, merge_commit=merge)


def main():
    request = json.loads((HERE / "jev-request.json").read_bytes())
    response = json.loads((HERE / "jev-response.json").read_bytes())
    labels = {}
    for name, question in request["questions"].items():
        answer = response["answers"][name]
        if answer["type"] != "choice" or answer["choice"] not in question["criteria"]:
            raise ValueError("invalid recorded choice")
        labels[name] = answer["choice"]
    expected = dict(a_tone="concern", a_action="add_test", b_tone="none", c_tone="appreciation")
    if labels != expected:
        raise ValueError(f"model answers differ from fixture expectation: {labels}")
    cases = {}
    with tempfile.TemporaryDirectory() as temp:
        for name, initial, landed, expected_verdict in (
            ("added", False, True, "appeared_after_review_and_landed"),
            ("preexisting", True, True, "pre_existing_at_review"),
            ("dropped", False, False, "added_then_removed_at_integration"),
        ):
            cases[name] = run_case(Path(temp) / name, initial, landed)
            if cases[name]["verdict"] != expected_verdict:
                raise AssertionError(cases[name])
    hashes = {name: hashlib.sha256((HERE / name).read_bytes()).hexdigest()
              for name in ("jev-request.json", "jev-response.json")}
    print(json.dumps(dict(model=response["model"], transcript_sha256=hashes,
                          choices=labels, cases=cases), indent=2))


if __name__ == "__main__":
    main()
