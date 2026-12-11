"""Emit server.json for an immutable GitHub Release bundle."""
import hashlib
import json
import sys
from pathlib import Path
from zipfile import ZipFile

owner, repo = sys.argv[1].split("/")
bundle = Path(sys.argv[2])
with ZipFile(bundle) as archive:
    manifest = json.loads(archive.read("manifest.json"))
version = manifest["version"]
url = f"https://github.com/{owner}/{repo}"
print(json.dumps({
    "$schema": "https://static.modelcontextprotocol.io/schemas/2025-12-11/server.schema.json",
    "name": f"io.github.{owner}/{repo}",
    "title": manifest["display_name"],
    "description": manifest["description"],
    "repository": {"url": url, "source": "github"},
    "version": version,
    "packages": [{"registryType": "mcpb", "transport": {"type": "stdio"},
                  "identifier": f"{url}/releases/download/v{version}/{bundle.name}",
                  "fileSha256": hashlib.sha256(bundle.read_bytes()).hexdigest()}]
}, indent=2))
