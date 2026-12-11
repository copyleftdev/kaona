"""Export aggregate UTC days and two cited commits from the pinned Linux study."""
import hashlib
import json
import sqlite3
from pathlib import Path

root = Path(__file__).resolve().parents[1]
catalog = root / "examples/catalog.json"
entry = next(s for s in json.loads(catalog.read_text()) if s["repository"] == "torvalds/linux")
graph = catalog.parent / entry["file"]
assert hashlib.sha256(graph.read_bytes()).hexdigest() == entry["sha256"]
db = sqlite3.connect(graph.resolve().as_uri() + "?mode=ro", uri=True)
days = [dict(day=day, count=count) for day, count in db.execute("""
    SELECT date(committer_unix, 'unixepoch'), count(*) FROM event
    GROUP BY 1 ORDER BY 1
""")]
def cited_commit(oid):
    day, = db.execute("""SELECT date(committer_unix,'unixepoch') FROM event
        JOIN node ON node.id=event.commit_node WHERE node.key=?""", ("sha1:"+oid,)).fetchone()
    return dict(day=day, oid=oid)

data = dict(days=days, patch=cited_commit("042e2fb70006f135469d546726451b7d14768980"),
            merge=cited_commit("1b981021e88c8c28dc6a22cb1a327d8dc9296473"),
            digest=entry["sha256"])
(root/"site/study.js").write_text("const study = " + json.dumps(data,separators=(",",":")) + ";\n")
