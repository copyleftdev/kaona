# Kaona

*Read between commits.*

Did the fix reach the release? When a test disappeared, what still checked that behavior? Kaona helps you follow questions like these through Git history and point to the commit, file, or review behind the answer.

Kaona is licensed under the [GNU Affero General Public License, version 3 or later](LICENSE). The [release downloads](https://github.com/copyleftdev/kaona/releases) include the corresponding source and locked Rust dependencies. Third-party components retain their own [licenses and notices](NOTICE).

Explore the [interactive evidence stories](https://copyleftdev.github.io/kaona/#uses), try the [Grafana test investigation](examples/grafana-test-study/README.md), or capture your own repository with the Rust CLI and explore the evidence through a local MCP client.

## Try it with Claude Desktop

1. On Apple silicon, check [Kaona releases](https://github.com/copyleftdev/kaona/releases) for a desktop bundle. Download the `.mcpb` file and `SHA256SUMS` from the same release, or [build the bundle locally](docs/releasing.md) to generate both files. In the download directory, run `shasum -a 256 -c SHA256SUMS` and check that the bundle reports `OK`.
2. In Claude Desktop, open **Settings → Extensions → Advanced settings → Install Extension** and select the verified file. Leave **Study catalog** empty to use the bundled evidence.
3. Ask **“In Fabric, did the commit that added docs/swagger.json reach v1.4.349 or v1.4.350? Cite the commit and the release traces.”**

The traces show that `v1.4.350` contains `c06c94f8b868ec4b1b3d696f7459921eead41891` and the original file blob. Both are absent from `v1.4.349`. The bundle also includes a fictional one-commit study for exploring author and committer attribution.

## Try it with Codex CLI

From this checkout on macOS or Linux, build and register the server:

```sh
cargo build --release --locked --target-dir target
codex mcp add kaona-forensics -- "$PWD/target/release/kaona" mcp \
  --catalog "$PWD/examples/catalog.json"
```

Ask the same Fabric question in Codex. This catalog also includes the Linux and Homebrew studies.

## Capture your own repository

Run this from the project directory. Replace the final argument with the path to a local Git clone.

```sh
./target/release/kaona investigate --all-refs --store ./evidence /path/to/repo.git
```

Save the snapshot ID printed by the command. Use it to build a timeline, trace a file, or check when a change reached a release. See the [CLI guide](docs/cli-guide.md) for commands and coverage limits.

## What your client can read

The MCP server runs locally and reads the studies named in the selected catalog. Tool results enter your client’s conversation context. Operator-allowlisted captures support session-owned investigations; external workers and GitHub access are separately opt-in.

| Tool | What it returns |
| --- | --- |
| `list_local_repositories` / `list_local_refs` | Authorized local aliases, enabled integrations and paginated refs |
| `capture_repository` / `ingest_repository` | Retained session snapshot and attribution graph |
| `analyze_snapshot` | Index/history/replay, release tracing, timelines, graph packing, commit search/inspection, architecture and configured integrations |
| `read_captured_payload` | Bounded captured blob or generated report, never arbitrary store records |
| `list_repositories` | Available studies and their graph IDs |
| `read_graph` | A page of events, people, relationships or source documents |
| `read_event` | The original event record for a graph citation |
| `read_source` | A study document, its evidence type and SHA-256 digest |

[CLI guide](docs/cli-guide.md) · [Graph format](docs/contracts/timeline-graph.md) · [Test plan](docs/test-plan.md) · [Release guide](docs/releasing.md)

## Explore the city

Open [the city atlas](https://copyleftdev.github.io/kaona/) in a browser to explore Linux v2.6.12. Scroll into one day’s tower to trace an e100 network driver patch through a mainline merge.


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

Graphs, captured object stores, derived indexes and selected timelines are retained
for this server session. Snapshot IDs returned by capture work with
`analyze_snapshot`; catalog-only snapshots do not imply a retained capture. Files
are removed on graceful shutdown, not exported or persisted for another session.
Failed or cancelled workers do not publish their staged local changes. Existing
bundled studies remain available. Capture and analysis tools are non-read-only
because they update session state, even when disabled.
Allowlisting authorizes exposing the selected revision's ancestry and attribution
to every client of that server. Keep private repository paths and generated evidence
out of public catalogs, release bundles and commits. Only configure trusted local
repositories: acquisition traverses the full reachable object closure before the
existing timeline limit (one million commits) and 128 MiB graph/timeline checks;
it does not yet provide an acquisition byte quota or cancellation deadline.
