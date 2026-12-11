"""Run the pinned native-Git differential. Pass a cache directory and a built kaona executable."""
from collections import Counter
from datetime import datetime, timezone
import json
from pathlib import Path
import subprocess
import sys

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from flask_history import check_history


def git(repo, *args):
    return subprocess.check_output(["git", "--no-replace-objects", "-C", repo, *args], text=True).strip()


def run(case, cache, binary):
    name = case["repository"].split("/")[-1]
    repo = cache / (name + ".git")
    root = case["commit"]
    if not repo.exists():
        subprocess.run(["git", "init", "--bare", "--quiet", repo], check=True)
    if subprocess.run(["git", "-C", repo, "cat-file", "-e", root + "^{commit}"],
                      stderr=subprocess.DEVNULL).returncode:
        git(repo, "fetch", "--no-tags", "https://github.com/" + case["repository"] + ".git", root)
    if git(repo, "rev-parse", "--is-shallow-repository") != "false":
        raise ValueError(f"{name} requires complete ancestry")
    history = git(repo, "log", "--format=%ct %P", root).splitlines()
    days = Counter()
    parents = []
    for row in history:
        timestamp, *ancestor_ids = row.split()
        days[datetime.fromtimestamp(int(timestamp), timezone.utc).date().isoformat()] += 1
        parents.append(len(ancestor_ids))

    store = cache / "evidence"
    capture = json.loads(subprocess.check_output(
        [binary, "investigate", repo, "--revision", root, "--store", store]))
    if capture["commit"] != "sha1:" + root or capture["commits"] != len(history):
        raise ValueError("capture root or population mismatch")
    scope = ["--store", store, "--snapshot", capture["snapshot"]]
    subprocess.run([binary, "index", *scope], stdout=subprocess.DEVNULL, check=True)
    output = cache / (name + "-history.json")
    with output.open("wb") as dest:
        subprocess.run([binary, "history", *scope, "--path", case["path"]], stdout=dest, check=True)
    measured = check_history(repo, output, [root], case["path"])
    return dict(**measured, merges=sum(n > 1 for n in parents), max_parents=max(parents),
                first_day=min(days), last_day=max(days), peak_commits_day=max(days.values()))


def main():
    if len(sys.argv) != 3:
        sys.exit("usage: python3 tests/corpus/run.py CACHE_DIR KAONA_BINARY")
    cache = Path(sys.argv[1]).resolve()
    cache.mkdir(parents=True, exist_ok=True)
    binary = Path(sys.argv[2]).resolve(strict=True)
    for case in json.loads((HERE / "manifest.json").read_text()):
        result = run(case, cache, binary)
        if result != case["expected"]:
            sys.exit(f"FAIL {case['repository']}: {result}")
        print("PASS", case["repository"], result, flush=True)


if __name__ == "__main__":
    main()
