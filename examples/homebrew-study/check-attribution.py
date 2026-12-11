"""Verify exported attribution graph events and totals against native Git."""
from collections import Counter
import json
from pathlib import Path
import sqlite3
import subprocess
import sys
import zlib

repo, graph, *pins = sys.argv[1:]
if len(pins) not in (0, 2):
    sys.exit("usage: check-attribution.py REPO GRAPH [TIP EXPECTED_DIFFERENT_NAMES]")
with sqlite3.connect(Path(graph).resolve().as_uri() + "?mode=ro", uri=True) as db:
    timeline = json.loads(zlib.decompress(db.execute("SELECT timeline_zlib FROM source").fetchone()[0]))
    edges = db.execute("""
        SELECT a.target_key, a.source_key, c.source_key FROM relationships a
        JOIN relationships c ON c.event=a.event AND c.target_key=a.target_key
        WHERE a.rel='authored' AND c.rel='committed'
    """).fetchall()
tip = pins[0] if pins else "ee7f610914012db6bc8b046f150d5f0ddea7b499"
assert timeline["tip"] == "sha1:" + tip
log = subprocess.check_output(["git", "--no-replace-objects", "-C", repo, "log",
                               "--encoding=none", "-z", "--format=%H%x00%ct%x00%an%x00%cn", tip])
fields = log.removesuffix(b"\0").split(b"\0")
expected = sorted((int(t), "sha1:" + oid.decode(), a.hex(), c.hex())
                  for oid, t, a, c in zip(*[iter(fields)] * 4, strict=True))
actual = [(e["committer_unix"], e["commit"], e["author_name_hex"], e["committer_name_hex"])
          for e in timeline["events"]]
assert actual == expected
assert sorted(edges) == sorted(row[1:] for row in expected)
assert Counter((a,c) for _,_,a,c in expected) == {
    (p["author_name_hex"],p["committer_name_hex"]):p["count"] for p in timeline["pairs"]}
assert timeline["different_names"] == sum(a != c for _,_,a,c in expected) == (int(pins[1]) if pins else 646)
print("PASS all", len(actual), "commit citations, graph role pairs and aggregate counts")
