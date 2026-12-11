"""Publish small identity-free evidence extracts for the role stories."""
from pathlib import Path
import hashlib
import json
import sqlite3

root = Path(__file__).resolve().parents[1]
out = root / "site/evidence"
out.mkdir(exist_ok=True)
catalog = json.loads((root/"examples/catalog.json").read_bytes())
manifest = {}

def save(key, fields):
    content = (json.dumps(fields, indent=2) + "\n").encode()
    (out / (key + ".json")).write_bytes(content)
    manifest[key] = hashlib.sha256(content).hexdigest()

def read(path):
    return json.loads((root / path).read_bytes())

for role, prefix, oid in [
    ("patch-roles", "torvalds/linux", "e41fb09b2fa15db095d3ee981299f488d7b48dfe"),
    ("merge-edges", "danielmiessler/Fabric", "725c6f9327f8157f80a387a1e729306936808f9d"),
]:
    entry = next(s for s in catalog if s["repository"] == prefix)
    graph = root/"examples"/entry["file"]
    assert hashlib.sha256(graph.read_bytes()).hexdigest() == entry["sha256"]
    with sqlite3.connect(graph.resolve().as_uri()+"?mode=ro", uri=True) as db:
        ordinal, = db.execute("SELECT ordinal FROM event JOIN node ON node.id=commit_node WHERE key=?",("sha1:"+oid,)).fetchone()
        rows = db.execute("SELECT rel,count(*) FROM edge WHERE event=? GROUP BY rel ORDER BY rel",(ordinal,)).fetchall()
    save(role, dict(repository=prefix, graph_sha256=entry["sha256"], event_ordinal=ordinal, commit=oid, edge_counts=dict(rows)))

obs = read("examples/fabric-study/actions.json")["pull_requests"]
pr = next(p for p in obs if p["number"]==2353)
suites = pr["github_evidence"]["merge_commit_check_suites"]
save("check-suites", dict(pr=pr["number"], merge_commit=pr["oid"], **suites))
pr = next(p for p in obs if p["number"]==1517)
reviews = pr["github_evidence"]["reviews"]
save("review-states",dict(pr=pr["number"],merge_commit=pr["oid"],total=reviews["totalCount"],page=reviews["pageInfo"],
    reviews=[{k:r[k] for k in ("state","submittedAt")} for r in reviews["nodes"]]))
save("release-traces",read("examples/fabric-study/evidence.json")["release_traces"])
replay=read("examples/grafana-test-study/replay.json")
save("test-deletion",next(f for f in replay["result"]["facts"] if f["edge"]["child"].endswith("626fcaa29567fa950106a9c3d4050a20821907a5")))
(root/"site/evidence.js").write_text("const evidenceDigests = "+json.dumps(manifest,indent=2)+";\n")
