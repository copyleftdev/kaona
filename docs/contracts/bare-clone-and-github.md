# Flask historical acquisition study

Kaona’s first real-world validation repository is pallets/flask. Its reachable history spans April 2010 to October 2026 and provides known cases for lineage, merge traversal and distinguishing proposed changes from integrated changes. [Flask repository](https://github.com/pallets/flask)

## Captured baseline

On 2026-12-10 UTC, Git 2.53.0 acquired a full-depth HTTPS bare clone. The initial 4 branch heads and 69 tags reached **5,607 commits**, including **1,738 multi-parent commits**. Main reached 5,566 commits. Git and GraphQL agreed on main at `49943b5a94413a530761350f04e896f76e8d620e`. The ref inventory identifies the exact roots used for those counts. [Captured refs](flask-baseline.refs)

### Kaona traversal check

On a clone matching the captured ref inventory, Kaona’s `--all-refs` run retained exactly the same 26,408 object IDs as native Git. Main reached 5,566 commits. The union of all four branch heads reached 5,568. Tags added 39 further commits for a total of 5,607. Offline replay and the Vajra parent-count measurement each processed all 5,607 commits. The capture recorded HEAD alongside the 73 named refs. The later PR probe ref was outside this baseline.

### What deeper Git evidence changes the account?

Across the pinned 5,607 commits there are 7,344 ordered parent edges. Of 1,738 merges, the result tree matched only the first parent in 12, only a later parent in 963, and multiple parents in 3. The remaining 760 produced a tree distinct from every parent. This partitions merges by exact tree identity. The last category includes ordinary clean merges and cannot establish manual conflict resolution.

At Flask commit `514fc6b3e8402e4c646d5284e97a4f0ab50a7c4b`, the subject records a merge of stable. Relative to the first parent, the entire change to `src/flask/app.py` was two documentation lines explaining JSON responses. Relative to the second parent, the same file differed by 223 insertions and 134 deletions. Preserve both comparisons and the parent order before interpreting churn. Reproduce with `git diff 514fc6b3^1 514fc6b3 -- src/flask/app.py` and the same command using `^2`. [Merge commit](https://github.com/pallets/flask/commit/514fc6b3e8402e4c646d5284e97a4f0ab50a7c4b)

Four parent edges had a child committer timestamp earlier than its parent. The largest reversal was 39,503 seconds. Ancestry establishes the order on those edges. Among 69 tag refs, 36 pointed directly to tag objects and 33 directly to commits. A release timeline must distinguish a tagger date, commit date and GitHub publication date and record which source supplied each.

### First indexing decision

Three consecutive runs of the current Rust debug binary replayed `src/flask/app.py` on this all-refs snapshot in 5.03, 5.08 and 5.05 seconds, with peak RSS of 55,968–57,220 KiB. OS caches were not controlled. Each invocation rebuilt a temporary Git object database. The result covered 5,607 commits and 369 parent-relative path changes. These are end-to-end replay observations on one host, separate from the proposed warm indexed-query target.

Use this existing path replay as an oracle for a persistent, rebuildable index keyed by snapshot, child, parent ordinal and raw path. On this fixture, indexed results must match all 369 facts and the canonical path-history digest. An index hit should perform zero Git object rewrites. Benchmark cold construction, incremental extension and warm reads separately in a release build before setting a latency gate. Maintain independent source-free replay as an integrity check.

## Historical case for lineage

The sole reachable root, dated April 6, 2010 by its committer, contains a top-level `flask.py`. A later transition has an exact fixture for path-sensitive analysis. On June 1, 2019, commit `ca278a8694f42e569a6d9f7d71c669465019bf06` moved `flask/app.py` to `src/flask/app.py`. Both the old entry in the parent and the new entry reference blob `a5034d0622069c3d3f0b671a33ee6e6623d45ebe`. Kaona should report the path change and byte identity and reuse the parse for this blob under the same parser configuration. The checked edge establishes this specific move. Tracing individual symbols back to the original module remains a separate investigation. [2010 root](https://github.com/pallets/flask/commit/33850c0ebd23ae615e6823993d441f46d80b1ff0) · [2019 source-layout change](https://github.com/pallets/flask/commit/ca278a8694f42e569a6d9f7d71c669465019bf06)

## GitHub case for closed proposals

One read-only GraphQL page selected the five most recently created PRs, with at most one review and closing issue per PR. GitHub reported 2,912 PRs and 2,782 issues. Two sampled PRs were merged and three were closed without a reported merge commit. Further pages were available. The page and the targeted follow-up each cost one reported point. [Page query](flask-sample.graphql) · [Captured response](flask-sample.response.json)

PR #6158 referenced issue #6146. GitHub returned CLOSED with null merge time and merge commit. The head was absent from the baseline object store. Fetching the single advertised PR head recovered the advertised Git commit, `c66b591aee573a637262e55db02d2a36c261413c`. Compared with the merge base of the reported base and head, the proposal added one line to `docs/deploying/index.rst`. The head was outside the ancestry of captured main. These observations support reporting a closed proposal. Whether an equivalent edit landed through another commit requires separate content evidence. [PR #6158](https://github.com/pallets/flask/pull/6158) · [Follow-up query](flask-followup.graphql) · [Captured response](flask-followup.response.json)

## Proposed acquisition policy

1. Seal the bare-clone snapshot first. Record ref inventory, object format, shallow and promisor status, and capture interval. Git documents separate acquisition behavior for bare and mirror clones. A remote capture cannot inventory server reflogs or previously garbage-collected bytes. [Git clone documentation](https://git-scm.com/docs/git-clone)
2. Page small PR metadata selections, storing request, variables, exact response bytes, field-level errors, capture times and page cursors. Use repository and PR node IDs plus the field name and full OID for joins. A branch name or PR number alone cannot identify bytes. Keep separate dispositions for explicit null, absent local object, partial connection and transport failure. Credential material stays outside retained requests.
3. Spend additional queries only on selected claims. Request review commit, review-thread disposition, linked issue or check rollup at an explicit OID. Keep each connection's denominator and page boundary. Record observed cost and stop at the configured budget, timeout or rate limit. An HTTP success may include GraphQL errors and partial data. [GitHub pagination](https://docs.github.com/en/graphql/guides/using-pagination-in-the-graphql-api) · [GitHub resource and rate limits](https://docs.github.com/en/graphql/overview/rate-limits-and-query-limits-for-the-graphql-api)
4. For a missing PR head, attempt a separately authorized targeted ref acquisition. Verify the fetched OID against the captured API value, record movement or inaccessibility, and publish a successor Git snapshot. Preserve the baseline missing disposition. A PR ref successfully fetched once carries no guarantee of future availability.
5. Seal a supplement containing githubPage and githubJoin records, scope it to its Git snapshot, and attach its ID to the investigation. Page query, variables and response reference raw bytes. Join node identifies the API node, field identifies the exact field path, and verified requires matching local Git bytes. Store the API value and local verification as separate evidence. Reuse the retained supplement for offline replay. A fresh API query creates a new observation interval.

## Reproduce

Run from the directory containing the saved queries and ref inventory. The counts use the pinned branch and tag roots. A future clone may require additional object acquisition if refs have moved.

```sh
git clone --bare https://github.com/pallets/flask.git flask.git
cut -d' ' -f2 flask-baseline.refs | git -C flask.git rev-list --stdin --count
cut -d' ' -f2 flask-baseline.refs | git -C flask.git rev-list --stdin --count --merges
git -C flask.git rev-parse ca278a8694f42e569a6d9f7d71c669465019bf06^:flask/app.py ca278a8694f42e569a6d9f7d71c669465019bf06:src/flask/app.py
gh api graphql -f query="$(cat flask-sample.graphql)" -f owner=pallets -f name=flask
gh api graphql -f query="$(cat flask-followup.graphql)"
git -C flask.git fetch --no-tags origin refs/pull/6158/head:refs/kilo/probe/pr-6158
git -C flask.git rev-parse refs/kilo/probe/pr-6158
git -C flask.git diff --stat d73fa1cdcbd8b1465c151db8924ba58b1dd14e35...c66b591aee573a637262e55db02d2a36c261413c
```

The Git counts cover the captured roots. GitHub evidence covers five recent PRs and one targeted follow-up. No historical governance or review-coverage rate was measured.
