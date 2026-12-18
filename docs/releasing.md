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

On Apple silicon, change `--linux` to `--darwin`. The check starts the packaged executable outside the checkout and retrieves the fictional sample commit and the Fabric release traces. The source catalog in `examples/catalog.json` includes the full Fabric, Homebrew and Linux studies.

## Publish a release

Kaona uses AGPL-3.0-or-later. Keep the bundled license and third-party notices current. Set the version in Cargo.toml and update Cargo.lock. Run the workflow manually on the candidate commit. After both platforms pass, push a matching tag such as `v0.1.0`.

The release workflow builds Linux x86-64 and macOS arm64 executables, combines them in one bundle and tests it on both runners. A matching version tag publishes the bundle, SHA-256 checksum, generated `server.json` and corresponding-source archive to GitHub Releases. To build the native executable from the archive, extract it and run `cargo build --release --locked --offline` in its top-level directory.

## List the release

1. **MCP Registry.** The tag workflow downloads the published manifest, validates it, authenticates using GitHub Actions OIDC, and publishes under the repository owner’s namespace. Verify the public listing and the SHA-256 digest of the bundle it links. [Registry guide](https://modelcontextprotocol.io/registry/quickstart)
2. **Claude Desktop.** Install the release bundle on a supported desktop and try the sample question in the README. Submit the tested bundle using Anthropic’s desktop extension form. [Submission instructions](https://support.claude.com/en/articles/10949351-getting-started-with-local-mcp-servers-on-claude-desktop)
3. **Codex CLI.** Share the README’s local setup command. OpenAI’s public desktop-only directory has a separate approved-partner submission process. [OpenAI submission instructions](https://developers.openai.com/plugins/deploy/desktop-only)
