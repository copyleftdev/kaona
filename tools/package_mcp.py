"""Build a desktop bundle from native release binaries. Requires Python 3.11 and npm."""
import argparse
import hashlib
import json
import shutil
import subprocess
import tempfile
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--linux", type=Path, help="Linux x86-64 executable")
parser.add_argument("--darwin", type=Path, help="macOS arm64 executable")
parser.add_argument("--out", type=Path, default=ROOT / "dist")
args = parser.parse_args()
binaries = {p: getattr(args, p) for p in ("linux", "darwin") if getattr(args, p)}
if not binaries:
    parser.error("supply at least one native executable")
version = tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]["version"]
out = args.out.resolve()
out.mkdir(parents=True, exist_ok=True)
with tempfile.TemporaryDirectory() as tmp:
    stage = Path(tmp)
    manifest = json.loads((ROOT / "packaging/manifest.json").read_text())
    manifest["version"] = version
    manifest["compatibility"] = {"platforms": list(binaries)}
    config = manifest["server"]["mcp_config"]
    commands = {}
    for platform, binary in binaries.items():
        entry = f"bin/{platform}/kaona"
        dest = stage / entry
        dest.parent.mkdir(parents=True)
        shutil.copyfile(binary, dest)
        dest.chmod(0o755)
        commands[platform] = {"command": "${__dirname}/" + entry}
    first = next(iter(binaries))
    manifest["server"]["entry_point"] = f"bin/{first}/kaona"
    config["command"] = commands[first]["command"]
    config["platform_overrides"] = commands
    (stage / "manifest.json").write_text(json.dumps(manifest, indent=2))
    demo = stage / "demo"
    shutil.copytree(ROOT / "packaging/demo", demo)
    examples = ROOT / "examples"
    fabric, = (s for s in json.loads((examples / "catalog.json").read_text())
               if s["repository"] == "danielmiessler/Fabric")
    trace, = (s for s in fabric["sources"] if s["file"] == "fabric-study/evidence.json")
    fabric["sources"] = [trace]
    for item in (fabric, trace):
        dest = demo / item["file"]
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(examples / item["file"], dest)
    catalog = demo / "catalog.json"
    catalog.write_text(json.dumps([*json.loads(catalog.read_text()), fabric], indent=2))
    for notice in ["LICENSE", "NOTICE"]:
        if (ROOT / notice).exists():
            shutil.copy(ROOT / notice, stage / notice)
    artifact = out / f"kaona-forensics-{version}.mcpb"
    subprocess.run(["npx", "--yes", "@anthropic-ai/mcpb@2.1.2", "pack",
                    str(stage), str(artifact)], check=True)
digest = hashlib.sha256(artifact.read_bytes()).hexdigest()
(out / "SHA256SUMS").write_text(f"{digest}  {artifact.name}\n")
print(artifact)
