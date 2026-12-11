# Kaona CLI guide

This first Rust CLI captures the complete parent, tree and blob closure of a selected local SHA-1 commit, or the reachable object closure of all local refs with `--all-refs`. It can reconstruct path changes from retained bytes and call a local Vajra installation to measure the commit population. A snapshot ID identifies the capture independently of the source directory.

## Run locally

The example uses a local Flask clone, a new evidence directory and an operator-installed Vajra binary. It requires Cargo. The shell examples use jq to read the returned IDs.

```sh
cargo build --locked
cargo run --locked -- investigate /path/to/flask.git \
  --all-refs \
  --store ./evidence > capture.json
snapshot=$(jq -r .snapshot capture.json)

cargo run --locked -- replay --store ./evidence --snapshot "$snapshot" \
  --path src/flask/app.py > path-history.json
cargo run --locked -- replay --store ./evidence --snapshot "$snapshot" \
  --path src/flask/app.py --expect "$(jq -r .digest path-history.json)"

cargo run --locked -- measure --store ./evidence --snapshot "$snapshot" \
  --vajra "$(command -v vajra)"
```

Capture only reads the source. It rejects shallow repositories and fails on a missing object. The default revision is HEAD. Pass `--revision REV` to select another commit. With `--all-refs`, Kaona records local ref names and targets, HEAD, and reachable tag objects. It checks the root inventory again before publishing. Remote-only refs, reflogs, unreachable objects and external submodule contents are outside this scope. Later commands operate from the store alone. Keep the returned snapshot ID and expected result digest separately to verify the same capture later.

Replay verifies the retained Git payloads and reconstructs a temporary bare database. Each changed path has its original hex-encoded bytes, mode, OID and parent-relative edge. Root additions use an empty-tree comparison. Output is sorted by commit ID and parent ordinal. The disappearance of a path establishes a tree change. Behavioral coverage remains unresolved.

Measure sends Vajra one numeric parent count per retained commit. The returned evidence identifies the tool build, input bytes, population, raw response and instrument output. This local adapter is the measurement operation intended for the Statistical investigator. Remote HOA transport, scheduler budgets, sandboxed workers, the SQLite ledger and portable investigation bundles are later implementation work. Use a private store and a trusted, explicitly selected local Vajra executable.

## Indexed path history

Build the per-snapshot index once, then request any repository-relative path. The SQLite index stores changed entries under their raw path bytes, ordered child commit and parent ordinal, including directory entries and mode-only changes.

```sh
cargo run --release --locked -- index --store ./evidence --snapshot "$snapshot"
cargo run --release --locked -- history --store ./evidence --snapshot "$snapshot" \
  --path src/flask/app.py --expect "$(jq -r .digest path-history.json)"
```

The builder verifies the snapshot, writes a private database, commits, syncs and atomically publishes it. Readers open the published generation read-only. A failed rebuild preserves the previous generation. A hard kill can leave unreferenced staging files. Use full replay to verify retained evidence and rebuild the index. The indexed command verifies the snapshot envelope and optionally a known result digest. Build and query budgets default to 10 million path changes and 100,000 returned facts respectively. An exhausted budget returns an error before publishing a partial index or result.

## Verification

`cargo test --locked` rebuilds the four-commit golden fixture, removes the source, verifies the first-parent deletion and checks rejection of a wrong result digest, tampered payload and missing member. `cargo clippy --locked --all-targets -- -D warnings` checks the Rust targets. The first implementation uses libgit2 for local reads and temporary reconstruction. The Gitoxide backend remains proposed.

The [cleanup regression proof](test-plan.md#cleanup-regression) shows a targeted behavioral check. Both versions propagate an exception, but the changed version skips later callbacks. The proof executes trusted fixture functions matched to captured Git blobs. Automatic discovery of similar defects in unfamiliar repositories remains an open test gate.

The [engineering specification](engineering-specification.md), [v1 contracts](contracts/README.md) and [Flask study](contracts/bare-clone-and-github.md) describe the larger system and its acceptance gates.

The [Architecture investigator](contracts/architecture-agent.md) accepts a local HOA A2A request and compares the public names in two selected Python payloads using the pinned EntropyX AST library.

The [test plan](test-plan.md) lists executable checks, the native Git comparison on Flask, and the remaining indexing and scale gates.

Run the [pinned repository corpus](../tests/corpus/README.md) to compare indexed histories with native Git and exercise the WhatTheDiff worker on retained uv blobs.

## Update an index and trace a release

After capturing updated refs in the same store, pass the old snapshot ID as the base. Kaona verifies the new snapshot and walks its reachable commits. It copies the indexed changes for shared commit IDs, computes the remaining changes and publishes a separate generation. Rewrites and deleted refs can remove commits from the new generation. The change budget applies to the complete result, including copied rows. Indexes built with the original v1 format remain readable. Rebuild one using the current binary before selecting it as a base.

```sh
kaona index --store ./evidence --snapshot "$new_snapshot" --base "$old_snapshot"
kaona trace-release --store ./evidence --snapshot "$new_snapshot" \
  --fix "$fix_commit" --path "$path" --reference "refs/tags/$release"
```

Use a full commit ID for a single-parent change and a ref present in the capture. The trace reports original-commit ancestry, every matching parent-to-child transition at the literal path, and whether the release tip retains the same object and mode as the fix. An identical transition can occur independently. A change reapplied with edits, moved to another path or incorporated into a later revision needs separate semantic review. All queries use retained objects and run offline.

## Developer integration timeline

```sh
kaona developer-timeline --store ./evidence --snapshot "$snapshot" \
  --reference refs/heads/main --since 2025-01-01 --until 2025-12-31
```

Kaona walks the captured root’s first-parent chain offline. Both UTC committer date bounds are inclusive and optional. The result lists every in-window merge in first-parent order, newest tip first, including an exclusion reason when its subject fails the case-sensitive pattern `Merge pull request #<digits> from `. Yearly totals group matched merges by the recorded Git author’s exact name bytes. Aliases stay separate and identical names are grouped. Squash and rebase integrations can fall outside this population. The default walk budget is one million commits. An exhausted budget returns an error.

Use `--pr-records FILE` to join offline PR observations covering the same tip by merge commit ID and PR number. Each joined event cites the retained input digest and JSON pointer. Pass that digest through `--pr-records-id ID` to replay without the input file. Git author counts measure integration activity. PR authorship and reviewer fields come exclusively from supplied observations. [Fabric input and verification](../examples/fabric-study/README.md)

## GitHub enrichment

Select merge events from a developer timeline. Supply the GitHub repository explicitly. The online command uses the authenticated gh CLI on github.com.

```sh
kaona github-enrich --store "$store" --timeline timeline.json \
  --repository danielmiessler/Fabric --pr 1044,1516,2353 > observations.json
kaona developer-timeline --store "$store" --snapshot "$snapshot" \
  --reference refs/heads/main --pr-records observations.json > enriched-timeline.json
```

Each invocation accepts up to eight distinct PR numbers. Kaona looks up the requested IDs in the timeline first and sends at most one GraphQL query for cache misses. It selects creation and merge times, actor logins, up to five submitted reviews and up to three linked closing issues per PR. Both connections retain their totals and hasNextPage flags. The collector does not automatically paginate. Successive calls in one store share a cache and request cooldown. GitHub rate-limit headers can extend the cooldown. Errors stop the run without an automatic retry.

The cache retains the original observation per repository, PR and query shape. Rerunning later reuses that observation, including its capture time. Add --offline to report missing cache entries without contacting GitHub. Timeline joins require both PR number and merge OID. Missing actors, unavailable records and OID mismatches have explicit coverage outcomes. Treat the store as private to its operator and credential scope. [Rate limits and query costs](https://docs.github.com/en/graphql/overview/rate-limits-and-query-limits-for-the-graphql-api)

Add `--actions` to github-enrich to retain up to eight check suites on each verified merge commit in the same query. An Actions run has a linked workflowRun. Other apps can also publish suites. Read totalCount and hasNextPage alongside the nodes. An empty visible connection leaves historical execution unresolved. Merge-commit checks cover a different Git object from pre-merge PR-head checks. [Fabric observations](../examples/fabric-study/actions.json)

Use `kaona graph-pack` to create a standalone, indexed SQLite object from an enriched developer timeline. The optional S3 helper transfers verified copies between local caches and an S3-compatible bucket. [Format, queries and R2 instructions](contracts/timeline-graph.md)

### Git author–committer attribution

For a repository that integrates patches without standard PR merge commits, run:

```sh
kaona developer-timeline --attribution --store "$store" --snapshot "$snapshot" \
  --reference HEAD > attribution.json
kaona graph-pack --timeline attribution.json --directory graphs
```

This offline mode walks all parents of the selected captured ref, counting each reachable commit once. Date bounds use the UTC committer date. Each event cites the commit ID, timestamp, and exact name bytes from both Git signature fields. Events sort by timestamp and then commit ID. Pair counts include matching names. The graph connects each Git name to the corresponding commit through authored and committed edges. These are recorded roles; different names may be aliases and one name may belong to multiple people. The walk cannot identify an uncredited reviewer or prove that people programmed together.

Attribution v2 also extracts Signed-off-by trailers. Its portable graph exposes signed_off_by alongside authored and committed, and the timeline reports unresolved signer names separately. [Linux regression and receipts](../examples/linux-study/README.md)

## MCP evidence server

Build with `cargo build --locked --release`. An MCP client can launch the resulting CLI over stdio with this configuration. Substitute the absolute paths to the executable and catalog on your machine.

```json
{
  "mcpServers": {
    "kaona": {
      "command": "/absolute/path/to/kaona",
      "args": ["mcp", "--catalog", "/absolute/path/to/examples/catalog.json"]
    }
  }
}
```

The server reads published studies offline. From the project root, `kaona mcp` defaults to `examples/catalog.json`, which contains Linux, Homebrew and Fabric. To add a study, run `graph-pack`, then add its repository, reference, graph file and SHA-256 to the catalog. Optional sources specify a title, kind, file and SHA-256. Paths resolve relative to the catalog. The server verifies the configured digests at startup.

| Tool | Use |
| --- | --- |
| `list_repositories` | Discover graph IDs, references, snapshot IDs and coverage counts. |
| `read_graph` | Pass a graph ID and a collection of `events`, `edges`, `nodes` or `sources`. Follow `next_offset` to page through the results. |
| `read_event` | Pass a graph ID and the source ordinal from an event or edge to inspect the cited record. |
| `read_source` | Pass a graph ID and a source digest to retrieve a document with its provenance label and original text. |

The client owns the server process and its lifetime. The existing investigation commands handle capture, enrichment and graph packing.


### Opt-in local repository ingestion

The default MCP catalog remains read-only: ingestion requests are denied unless the
operator supplies a repeatable `--allow-repository NAME=PATH` option at startup:

```sh
kaona mcp --catalog /absolute/path/to/catalog.json \
  --allow-repository project=/absolute/path/to/local/repository
```

Call `ingest_repository` with `{"repository":"project","revision":"HEAD"}`
(the revision is optional). Only operator-configured aliases are accepted, never
client filesystem paths, URLs or credentials. The server uses locally available
Git objects only; it does not fetch, invoke hooks, or modify the source repository.
A successful call returns graph metadata including `id`, `snapshot` and `tip`;
use that `id` immediately with `read_graph` and `read_event`, or discover it through
`list_repositories`, without restarting. The all-parent attribution timeline covers
Git authors, committers and sign-offs, not inferred GitHub identities or PR reviews.

Graphs and retained events are session-local in memory. Capture stores and graph
staging files are temporary and removed after ingestion; snapshot IDs are provenance
identifiers, not a promise of durable replay storage. Failures do not change the
served catalog. Existing bundled studies remain available. The tool is advertised
as non-read-only because it changes the session catalog, even when disabled.
Allowlisting authorizes exposing the selected revision's ancestry and attribution
to every client of that server. Keep private repository paths and generated evidence
out of public catalogs, release bundles and commits. Only configure trusted local
repositories: acquisition traverses the full reachable object closure before the
existing timeline limit (one million commits) and 128 MiB graph/timeline checks;
it does not yet provide an acquisition byte quota or cancellation deadline.
