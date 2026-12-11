"""Compare a Kaona replay JSON with native Git over Flask's pinned ref inventory."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

BASELINE = Path(__file__).resolve().parents[1] / 'docs/contracts/flask-baseline.refs'
PATH = 'src/flask/app.py'


def raw_entries(repo, trees, path):
    """Read SHA-1 tree bodies directly. ls-tree canonicalizes historical file modes."""
    prefix, _, leaf = path.rpartition("/")
    entries = {}
    with tempfile.TemporaryFile() as queries:
        for tree in trees:
            queries.write((tree + (":" + prefix if prefix else "") + "\n").encode())
        queries.seek(0)
        with subprocess.Popen(["git", "--no-replace-objects", "-C", repo, "cat-file", "--batch"],
                              stdin=queries, stdout=subprocess.PIPE) as proc:
            for tree in trees:
                header = proc.stdout.readline().split()
                if len(header) == 2 and header[-1] == b"missing":
                    continue
                _, kind, size = header
                data = proc.stdout.read(int(size))
                if len(data) != int(size) or proc.stdout.read(1) != b"\n":
                    raise ValueError("incomplete Git batch response")
                if kind != b"tree":
                    continue
                pos = 0
                while pos < len(data):
                    end = data.index(b"\x00", pos)
                    mode, name = data[pos:end].split(b" ", 1)
                    pos = end + 21
                    if pos > len(data):
                        raise ValueError("truncated tree entry")
                    if name == leaf.encode():
                        entries[tree] = mode.decode().zfill(6), data[end+1:pos].hex()
                        break
            if proc.wait():
                raise ValueError("git cat-file failed")
    return entries


def check_history(repo, report_file, roots, path):
    def git(args, stdin):
        return subprocess.check_output(['git', '--no-replace-objects', '-C', repo, *args],
                                       input=stdin, text=True).splitlines()

    lines = git(['log', '--format=%H %T %P', '--stdin'], '\n'.join(roots) + '\n')
    history = {}
    for line in lines:
        commit, tree, *parents = line.split()
        history[commit] = tree, parents

    trees = sorted({tree for tree, _ in history.values()})
    entries = raw_entries(repo, trees, path)

    def occurrence(commit, tree):
        if tree not in entries:
            return None
        mode, oid = entries[tree]
        return dict(commit='sha1:' + commit, tree='sha1:' + tree, path_hex=path.encode().hex(),
                    mode=mode, object='sha1:' + oid, byte_range=None)

    facts = []
    edge_count = 0
    for child, (tree, parents) in sorted(history.items()):
        edge_count += len(parents)
        for ordinal, parent in enumerate(parents or [None]):
            previous = history[parent][0] if parent else None
            if entries.get(previous) == entries.get(tree):
                continue
            edge = dict(child='sha1:' + child, child_tree='sha1:' + tree,
                        parent='sha1:' + parent if parent else None,
                        parent_tree='sha1:' + previous if previous else None,
                        parent_ordinal=ordinal if parent else None)
            facts.append(dict(kind='path_delta', edge=edge,
                              before=occurrence(parent, previous), after=occurrence(child, tree)))

    result = json.loads(Path(report_file).read_text())['result']
    if result['commits_examined'] != len(history) or result['path_hex'] != path.encode().hex():
        raise ValueError('replay covered a different population or path')
    if facts != result['facts']:
        raise ValueError('Kaona fact list differs from native Git (including order and multiplicity)')
    payload = json.dumps(facts, sort_keys=True, separators=(',', ':')).encode()
    return dict(commits=len(history), parent_edges=edge_count, path_changes=len(facts),
                facts_sha256=hashlib.sha256(payload).hexdigest())


def verify(repo, report_file):
    roots = [line.split()[1] for line in BASELINE.read_text().splitlines()]
    measured = check_history(repo, report_file, roots, PATH)
    expected = dict(commits=5607, parent_edges=7344, path_changes=369,
                    facts_sha256="43dcd752d0215f4cacd0379d7f30df2210889c00c416f42de67d48d0f2810b11")
    if measured != expected:
        raise ValueError("native Git baseline differs from the pinned acceptance case")
    print("PASS", measured)


if __name__ == '__main__':
    if len(sys.argv) != 3:
        sys.exit('usage: python3 tests/flask_history.py FLASK_REPO KAONA_REPLAY_JSON')
    verify(*sys.argv[1:])
