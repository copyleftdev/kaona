# Kaona

*Read between commits.*

Did the fix reach the release? When a test disappeared, what still checked that behavior? Kaona helps you follow questions like these through Git history and point to the commit, file, or review behind the answer.

Try the [Grafana test investigation](examples/grafana-test-study/README.md), or capture your own repository with the Rust CLI and explore the evidence through a local MCP client.

## Try it with Claude Desktop

1. [Build the desktop bundle](docs/releasing.md) for your platform.
2. In Claude Desktop, open **Settings → Extensions → Advanced settings → Install Extension** and select the file. Use the bundled sample catalog for your first run.
3. Ask **“In the Kaona sample, who authored the commit, who committed it, and what is the full commit ID?”**

The sample has one commit. The answer should name **Ada Example** as author and **Sam Example** as committer, with the commit ID from the event record. Choose another catalog in the extension settings to explore your own studies.

## Try it with Codex CLI

From this checkout on macOS or Linux, build and register the server:

```sh
cargo build --release --locked --target-dir target
codex mcp add kaona-forensics -- "$PWD/target/release/kaona" mcp \
  --catalog "$PWD/packaging/demo/catalog.json"
```

Ask the same question in Codex. To explore the Linux, Homebrew and Fabric studies instead, use `examples/catalog.json` as the catalog path.

## Capture your own repository

Run this from the project directory. Replace the final argument with the path to a local Git clone.

```sh
./target/release/kaona investigate --all-refs --store ./evidence /path/to/repo.git
```

Save the snapshot ID printed by the command. Use it to build a timeline, trace a file, or check when a change reached a release. See the [CLI guide](docs/cli-guide.md) for commands and coverage limits.

## What your client can read

The MCP server runs locally and reads the studies named in the selected catalog. Tool results enter your client’s conversation context. Capture and optional GitHub enrichment are separate CLI commands.

| Tool | What it returns |
| --- | --- |
| `list_repositories` | Available studies and their graph IDs |
| `read_graph` | A page of events, people, relationships or source documents |
| `read_event` | The original event record for a graph citation |
| `read_source` | A study document, its evidence type and SHA-256 digest |

[CLI guide](docs/cli-guide.md) · [Graph format](docs/contracts/timeline-graph.md) · [Test plan](docs/test-plan.md) · [Release guide](docs/releasing.md)

## Explore the city

Open [the static city atlas](site/index.html) in a browser to explore Linux v2.6.12. Scroll into one day’s tower to trace an e100 network driver patch through a mainline merge. To publish the site, select **GitHub Actions** as the repository’s Pages source and run **Publish Kaona City**.
