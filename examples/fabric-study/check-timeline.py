"""Compare a full Fabric developer timeline (with the seven PR observations) to Git."""
from collections import Counter
from datetime import datetime, timezone
import json
from pathlib import Path
import re
import subprocess
import sys

repo, report = sys.argv[1:]
data = json.loads(Path(report).read_bytes())
records = json.loads(Path(__file__).with_name("collaboration.json").read_bytes())
assert data["tip"] == "sha1:" + records["main"]
log = subprocess.check_output([
    "git", "--no-replace-objects", "-C", repo, "log", "--first-parent", "--merges",
    "--format=%H%x09%ct%x09%an%x09%s", records["main"]
]).splitlines()
counts = Counter()
observed = {}
for line, event in zip(log, data["events"], strict=True):
    oid, timestamp, author, subject = line.split(b"\t", 3)
    assert event["commit"] == "sha1:" + oid.decode()
    assert event["committer_unix"] == int(timestamp)
    assert event["author_name_hex"] == author.hex()
    match = re.match(rb"Merge pull request #(\d+) from ", subject)
    number = match[1].decode() if match else None
    assert event["pr_number_text"] == number
    if number:
        counts[datetime.fromtimestamp(int(timestamp), timezone.utc).year, author.hex()] += 1
    else:
        assert event["excluded_reason"] == "nonstandard_merge_subject"
    if "pr_observation" in event:
        observed[oid.decode(), int(number)] = event["pr_observation"]
assert {(v["year"], v["author_name_hex"]): v["count"] for v in data["yearly"]} == counts
assert data["matched"] == sum(counts.values()) == 696
assert data["excluded"] == len(log) - data["matched"] == 33
assert data["joined_prs"] == len(observed) == len(records["pull_requests"]) == 7
for index, record in enumerate(records["pull_requests"]):
    joined = observed[record["oid"], record["number"]]
    assert joined["pointer"] == f"/pull_requests/{index}"
    assert joined["raw"] == data["pr_records_raw"]
    assert all(joined[k] == record[k] for k in ("author", "merger", "reviews"))
print("PASS: 729 merge citations, 696 matches, 33 exclusions, yearly counts, 7 PR joins")
