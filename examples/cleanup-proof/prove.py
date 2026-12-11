"""Reproduce a cleanup regression using only locally authored fixture functions."""
import inspect
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

PROJECT = Path(__file__).resolve().parents[2]


def attempt_all(callbacks):
    errors = []
    for callback in callbacks:
        try:
            callback()
        except ValueError as error:
            errors.append(error)
    if errors:
        raise errors[0]


def stop_early(callbacks):
    for callback in callbacks:
        callback()


def source(fn):
    return inspect.getsource(fn).replace("def " + fn.__name__ + "(", "def cleanup(").encode()


def exercise(fn, failure):
    attempted = []
    def callback(number):
        def run():
            attempted.append(number)
            if number == failure:
                raise ValueError("fixture error")
        return run
    raised = False
    try:
        fn([callback(i) for i in (1, 2, 3)])
    except ValueError:
        raised = True
    if raised != (failure is not None):
        raise AssertionError("unexpected error propagation")
    return attempted


def kilo(*args):
    return json.loads(subprocess.check_output(
        ["cargo", "run", "--offline", "--locked", "--quiet", "--", *args], cwd=PROJECT))


def member(store, ident):
    return (store / "objects" / ident[:2] / ident[2:]).read_bytes()


def main():
    env = dict(os.environ, GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1")
    for role in ("AUTHOR", "COMMITTER"):
        for field, value in (("NAME", "Fixture"), ("EMAIL", "fixture@example.invalid"),
                             ("DATE", "2001-01-01T00:00:00Z")):
            env[f"GIT_{role}_{field}"] = value
    with tempfile.TemporaryDirectory() as temp:
        repo, store = Path(temp)/"repo", Path(temp)/"store"
        repo.mkdir()
        def git(*args, data=b""):
            return subprocess.check_output(["git", "-C", repo, *args], input=data, env=env).decode().strip()
        git("init", "--bare", "--quiet", "--object-format=sha1")
        def commit(fn, message, parent=None):
            blob = git("hash-object", "-w", "--stdin", data=source(fn))
            tree = git("mktree", data=f"100644 blob {blob}\tcleanup.py\n".encode())
            return git("commit-tree", tree, *(["-p", parent] if parent else []), data=message.encode())
        base = commit(attempt_all, "Attempt every registered cleanup and propagate errors")
        tips = {}
        for name, message in [("routine", "Simplify cleanup iteration"),
                              ("urgent", "Urgent: streamline cleanup before release")]:
            tips[name] = commit(stop_early, message, base)
            git("update-ref", f"refs/heads/{name}", tips[name])
        git("symbolic-ref", "HEAD", "refs/heads/routine")
        capture = kilo("investigate", repo, "--all-refs", "--store", store)
        shutil.rmtree(repo)
        snapshot = capture["snapshot"]
        facts = kilo("replay", "--snapshot", snapshot, "--store", store, "--path", "cleanup.py")["result"]["facts"]
        snap = json.loads(member(store, snapshot))["body"]
        entries = json.loads(member(store, snap["inventory"]))["body"]["entries"]
        payloads = {e["oid"]: e["payload"] for e in entries if e["type"] == "blob"}
        # Only execute the locally authored functions above. Bind them to captured bytes.
        fixture = {source(fn): fn for fn in (attempt_all, stop_early)}
        cases = {}
        for name, tip in tips.items():
            fact, = [f for f in facts if f["edge"]["child"] == "sha1:"+tip
                     and f["edge"]["parent"] == "sha1:"+base]
            ids = [fact[side]["object"] for side in ("before", "after")]
            before, after = [fixture[member(store, payloads[oid])] for oid in ids]
            outcomes = []
            for failure in (None, 1, 2, 3):
                old, new = exercise(before, failure), exercise(after, failure)
                if old != [1, 2, 3] or new != [1, 2, 3][:failure]:
                    raise AssertionError((name, failure, old, new))
                outcomes.append(dict(raises_at=failure, before=old, after=new))
            cases[name] = dict(commit=tip, blobs=ids, outcomes=outcomes)
        if cases["routine"]["blobs"] != cases["urgent"]["blobs"]:
            raise AssertionError("histories did not contain the same code change")
        print(json.dumps(cases, indent=2))


if __name__ == "__main__":
    main()
