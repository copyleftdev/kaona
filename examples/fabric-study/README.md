# Fabric history study

KILO captured Daniel Miessler’s Fabric from a bare clone on 2026-12-09. Both public branch heads and all 563 public tags matched a second remote advertisement by name and object ID. The 566 captured roots include HEAD. The snapshot held 33,717 reachable Git objects and 4,716 commits from 2024-01-03 through 2026-12-09 by committer date. Main reached 4,712 commits. The graph had 1,026 merges and 5,741 parent edges. KILO indexed 80,537 changed entries across parent-relative comparisons, including directories. The coverage excludes PR-only refs, fork-only branches, reflogs and unreachable objects. We read source and GitHub metadata without running Fabric. [Repository](https://github.com/danielmiessler/Fabric) · [Captured refs](refs.txt)

## A rewrite retained the prompt collection

On 2024-08-16, the parent of commit 7399d844 had a Python packaging manifest and a top-level patterns directory. The commit introduced a root Go module and removed both prior paths. Two first-parent commits later, 0c684bd7 restored the patterns directory with the exact original tree ID, 6883ac0f895d2d844e9e9792d71db0a1d08ec1b4. This accounts for all 199 entries recursively, including file names, modes and content IDs. The matching tree establishes continuity of this collection across the implementation change. It does not establish runtime compatibility. [Go transition](https://github.com/danielmiessler/Fabric/commit/7399d844463d811feff78940373c8b9037276640) · [Patterns restored](https://github.com/danielmiessler/Fabric/commit/0c684bd79fe447b8ce2bc0579fa88843c956ea13)

## A later apparent deletion was a directory move

On 2025-07-09, the first parent of merge 725c6f93 contained patterns at the root. The merge result stored the same tree at data/patterns and removed the old path. Tree 226f2b46914ebcd88a22b937de87b25057677110 accounts for all 292 blobs, including 224 system.md files. GitHub independently identifies that exact merge commit for PR 1595, titled “Restructure project to align with standard Go layout.” This connects the observed move to the maintainers’ stated reason. [PR 1595](https://github.com/danielmiessler/Fabric/pull/1595)

## A release boundary for interactive API documentation

Commit c06c94f8 added docs/swagger.json. KILO traced it against v1.4.349 and v1.4.350. The former tag lacked the path and the commit. The latter contained the commit and the exact introduced blob, d456114f02f1c97be7a8b98bcfcf71b461594f27. Native Git confirmed both tag trees and ancestry. The shipped Swagger 2.0 JSON declares four paths. At that tag the server source registers the Swagger handler. These facts establish delivery in the tagged source. Deployment and handler execution were outside this study. [Change](https://github.com/danielmiessler/Fabric/commit/c06c94f8b868ec4b1b3d696f7459921eead41891) · [Tagged specification](https://github.com/danielmiessler/Fabric/blob/v1.4.350/docs/swagger.json) · [Tagged server](https://github.com/danielmiessler/Fabric/blob/v1.4.350/internal/server/serve.go)

## Verification

The native Git oracle reconstructed every parent-relative fact for patterns, data/patterns and docs/swagger.json across all pinned roots. All three ordered lists matched KILO. Their counts and digests, capture receipt and release traces are in [the evidence summary](evidence.json).

To repeat on a bare repository, first compare its sorted ref names and object IDs with refs.txt and confirm HEAD points to main at 0d8f539ba6861731a7cfe6b3a8665b10cde66a5d. With that inventory, run kilo investigate with --all-refs, then kilo index on the emitted snapshot. Run kilo history for each literal path above. Run kilo trace-release with --fix c06c94f8b868ec4b1b3d696f7459921eead41891, --path docs/swagger.json and --reference refs/tags/v1.4.349 or refs/tags/v1.4.350. Independent checks use git rev-list, ls-tree and merge-base --is-ancestor. The workspace report retains identifiers and receipts. The object store is in the local run directory.

## Developer timeline

Run the following commands with the original bare clone and its KILO store. The independent oracle checks every merge ID, UTC timestamp, raw author name and PR match, as well as yearly totals and all seven optional PR joins.

```sh
kilo developer-timeline --store "$store" --snapshot "$snapshot" --reference refs/heads/main \
  --pr-records examples/fabric-study/collaboration.json > timeline.json
python3 examples/fabric-study/check-timeline.py "$bare_repo" timeline.json
```

On the pinned tip, KILO examined 2,362 first-parent commits and cited 729 merges. The subject rule matched 696 (169 in 2024, 263 in 2025 and 264 in 2026 through the capture date). The other 33 carry explicit exclusion reasons. Seven matched events have a supplied PR observation.

## Bounded GitHub enrichment

One GraphQL request for the seven selected PRs cost one point. Four PRs referenced one closing issue apiece. For PR 1516 the issue was 1515. PR 2353 records approval by ksylvan at 22:32:57 UTC and merge at 22:33:12 UTC on 2026-11-22. Those timestamps establish event order and elapsed time. Review effort and private discussion remain unknown. The retained JSON includes the connection totals and pagination flags for each PR. [Captured GraphQL response](github-response.json)

## Portable graph

The [Fabric graph](graphs/eea7898fb77a6bb55076b502d91ad423032597da60e31903937106f640025583.sqlite) contains the developer timeline enriched with the seven GraphQL PR observations. For PR 2353 its indexed edges identify pcbeingused33 as opener and ksylvan as reviewer and merger. Each edge points to the corresponding timeline event. This particular export predates the optional Actions enrichment. [Storage contract and S3 transport](../../docs/contracts/timeline-graph.md)
