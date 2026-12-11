# How patches reached Linux v2.6.12

KILO captured the complete reachable ancestry of two annotated tags in torvalds/linux, v2.6.12-rc2 and v2.6.12. The bare repository had only these two refs. The root is the April 16, 2005 import at 1da177e4c3f41524e886b7f1b8a0c1fc7321cac2. Torvalds explained that prior history was omitted. The final release commit is 9ee1c939d1cb936b1f98e8d81aeffab57bae46ab, dated June 17. All dates here use Git committer dates. [Import message](https://github.com/torvalds/linux/commit/1da177e4c3f41524e886b7f1b8a0c1fc7321cac2) · [Release](https://github.com/torvalds/linux/releases/tag/v2.6.12)

KILO verified 31,618 reachable Git objects. The release DAG contains 1,860 commits and 132 merges. Following only the first parent visits 995 commits. The attribution graph includes all 1,860, including the imported root. Raw name fields record Linus Torvalds as committer on 1,047 commits and as author on 108. David S. Miller is the committer on 227, Jeff Garzik on 105, and Greg KH on 105. The 1,572 differing author/committer name pairs include missing names. Sixty commits have a blank author name, thirteen have a blank committer name and three have both blank. Counts describe fields and cannot identify distinct people with certainty. [Snapshot receipt](capture.json) · [Graph receipt](receipt.json)

Thirty-three commits record Malli Chilakala as author and Jeff Garzik as committer. One May 12 e100 driver patch is reachable from the second parent of Linus Torvalds’s May 25 mainline merge and absent from the first parent. The merge message identifies Garzik’s netdev-2.6 branch. This provides an inspectable path from the driver contributor through a subsystem tree to mainline. [Driver patch](https://github.com/torvalds/linux/commit/042e2fb70006f135469d546726451b7d14768980) · [Merge](https://github.com/torvalds/linux/commit/1b981021e88c8c28dc6a22cb1a327d8dc9296473)

Sign-off trailers contain additional evidence. For example, the ALPS tapping change records Dmitry Torokhov as author and Linus Torvalds as committer. Its message also names Andrew Morton in a Signed-off-by trailer. KILO’s attribution v2 now projects the sign-off separately and retains the ordered trailer evidence. The original graph receipt above covers the earlier two-role result. [Updated graph receipt](signoffs-receipt.json) · [Native Git differential](check-signoffs.py) A sign-off alone does not establish code review. [ALPS patch](https://github.com/torvalds/linux/commit/e41fb09b2fa15db095d3ee981299f488d7b48dfe)

## Reproduction

Fetch the two tags without a shallow boundary into a bare repository. Run kilo investigate with --all-refs, then kilo developer-timeline with --attribution and --reference refs/tags/v2.6.12 against its sealed snapshot. Export with kilo graph-pack. The independent oracle checked every Git commit ID, committer timestamp, pair of raw name fields, graph edge pair and aggregate count.

```sh
python3 examples/homebrew-study/check-attribution.py "$bare_repo" \
  "$(jq -r .file examples/linux-study/receipt.json)" \
  9ee1c939d1cb936b1f98e8d81aeffab57bae46ab 1572
```

Across 1,860 commits the sign-off oracle verified 3,995 ordered trailer values on 1,650 commits and 3,887 distinct resolved name/commit edges. KILO retained 107 occurrences with unresolved name fields. To rerun the comparison, pass the bare Git repository and the file named in signoffs-receipt.json to check-signoffs.py.
