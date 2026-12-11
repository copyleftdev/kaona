"""Check ordered sign-off evidence and graph edges against native Git on Linux v2.6.12."""
import hashlib
import json
from pathlib import Path
import re
import sqlite3
import subprocess
import sys
import zlib

repo, graph = sys.argv[1:]
tip = "9ee1c939d1cb936b1f98e8d81aeffab57bae46ab"
with sqlite3.connect(Path(graph).resolve().as_uri() + "?mode=ro", uri=True) as db:
    timeline = json.loads(zlib.decompress(db.execute("SELECT timeline_zlib FROM source").fetchone()[0]))
    edges = set(db.execute("SELECT source_key,target_key FROM relationships WHERE rel='signed_off_by'"))
assert timeline["tip"] == "sha1:" + tip and timeline["algorithm"] == "kilo.git-attribution.v2"
events = {e["commit"]: e["signed_off_by"] for e in timeline["events"]}
raw = subprocess.check_output(["git", "--no-replace-objects", "-C", repo, "log", "--encoding=none",
    "--format=%H%x00%(trailers:key=Signed-off-by,valueonly,separator=%x00)%x00%x00", tip])
expected_edges = set()
count = unresolved = with_trailers = 0
for record in raw.removesuffix(b"\0\0\n").split(b"\0\0\n"):
    oid, values = record.split(b"\0", 1)
    commit = "sha1:" + oid.decode()
    trailers = values.split(b"\0") if values else []
    entries = events.pop(commit)
    with_trailers += bool(trailers)
    for value, entry in zip(trailers, entries, strict=True):
        value = value.strip()
        count += 1
        assert hashlib.sha256(value).hexdigest() == entry["value_sha256"]
        match = re.fullmatch(rb"([^<]+)<([^<>]+)>", value, re.DOTALL)
        name = match[1].strip() if match else b""
        if name:
            assert entry["name_hex"] == name.hex()
            expected_edges.add((name.hex(), commit))
        else:
            assert entry["name_hex"] is None
            unresolved += 1
assert not events and edges == expected_edges
assert timeline["commits_with_signoffs"] == with_trailers
assert timeline["unresolved_signoff_names"] == unresolved
assert timeline["signoff_occurrences"] == count == 3995
assert (b"Andrew Morton".hex(), "sha1:e41fb09b2fa15db095d3ee981299f488d7b48dfe") in edges
print("PASS", count, "occurrences,", len(edges), "distinct commit/name edges,", unresolved, "unresolved names")
