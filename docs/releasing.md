# Release Kaona

## Build a bundle locally

Use Python 3.11+, npm and a Rust toolchain. On Linux x86-64:

```sh
cargo build --locked --release --target-dir target
python3 tools/package_mcp.py --linux target/release/kaona
python3 tools/check_bundle.py dist/*.mcpb
# Linux only; requires cc and dynamically linked libc:
python3 tools/check_ingestion.py dist/*.mcpb
```

On Apple silicon, change `--linux` to `--darwin`. The check starts the packaged executable outside the checkout and retrieves the sample commit and its source. The bundle contains a fictional one-commit study. The three real repository studies are available separately in the source tree.

## Publish a release

Choose the GitHub owner and project license before the first public release. Include the license and applicable third-party notices. Set the version in Cargo.toml and update Cargo.lock. Push a matching tag such as `v0.1.0`.

The release workflow builds Linux x86-64 and macOS arm64 executables, combines them in one bundle and tests it on both runners. A matching version tag publishes the bundle, SHA-256 checksum and generated `server.json` to GitHub Releases. A manual workflow run builds and tests without publishing.

## List the release

1. **MCP Registry.** Download the release’s `server.json` to an empty directory. From that directory, run `mcp-publisher login github` as the namespace owner, then `mcp-publisher publish`. Look up the returned name and version. [Registry guide](https://modelcontextprotocol.io/registry/quickstart)
2. **Claude Desktop.** Install the release bundle on a supported desktop and try the sample question in the README. Submit the tested bundle using Anthropic’s desktop extension form. [Submission instructions](https://support.claude.com/en/articles/10949351-getting-started-with-local-mcp-servers-on-claude-desktop)
3. **Codex CLI.** Share the README’s local setup command. OpenAI’s public desktop-only directory has a separate approved-partner submission process. [OpenAI submission instructions](https://developers.openai.com/plugins/deploy/desktop-only)
