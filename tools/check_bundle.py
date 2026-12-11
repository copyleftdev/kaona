"""Exercise a release bundle from a clean directory over MCP stdio."""
import hashlib
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path
from zipfile import ZipFile

bundle = Path(sys.argv[1]).resolve()
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp) / "extension"
    with ZipFile(bundle) as archive:
        archive.extractall(root)
        manifest = json.loads(archive.read("manifest.json"))
        config = manifest["server"]["mcp_config"]
        command = config["platform_overrides"][sys.platform]["command"]
        relative = command.removeprefix("${__dirname}/")
        mode = archive.getinfo(relative).external_attr >> 16
        assert mode & 0o111, "packaged binary lacks executable permission"
        (root / relative).chmod(mode & 0o777)
    env = dict(os.environ)
    env.update({k: v.replace("${__dirname}", str(root)).replace("${user_config.catalog}", "")
                for k, v in config["env"].items()})
    with subprocess.Popen([root / relative, *config["args"]], cwd=tmp, env=env,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as proc:
        seq = 0
        def send(message):
            proc.stdin.write(json.dumps({"jsonrpc": "2.0", **message}) + "\n")
            proc.stdin.flush()

        def request(method, params):
            global seq
            seq += 1
            send({"id": seq, "method": method, "params": params})
            for line in proc.stdout:
                reply = json.loads(line)
                if reply.get("id") == seq:
                    return reply["result"]
            raise RuntimeError("Server closed before replying")

        def call(tool, **kwargs):
            result = request("tools/call", {"name": tool, "arguments": kwargs})
            assert not result.get("isError"), result
            return json.loads(result["content"][0]["text"])

        try:
            request("initialize", {"protocolVersion":"2025-11-25","capabilities":{},
                                   "clientInfo":{"name":"release-check","version":"1"}})
            send({"method":"notifications/initialized"})
            tools = request("tools/list", {})["tools"]
            assert {t["name"] for t in tools} == {t["name"] for t in manifest["tools"]}
            assert all(t["annotations"]["readOnlyHint"] == (t["name"] not in {"ingest_repository", "capture_repository", "analyze_snapshot"}) for t in tools)
            study, = call("list_repositories")
            graph = study["id"]
            event, = call("read_graph", graph=graph, collection="events")["items"]
            record = call("read_event", graph=graph, ordinal=event[0])
            assert bytes.fromhex(record["author_name_hex"]).decode() == "Ada Example"
            assert bytes.fromhex(record["committer_name_hex"]).decode() == "Sam Example"
            doc, = call("read_graph", graph=graph, collection="sources")["items"]
            text = call("read_source", graph=graph, sha256=doc["sha256"])["text"]
            assert hashlib.sha256(text.encode()).hexdigest() == doc["sha256"]
            print(study["repository"], record["commit"])
        finally:
            proc.stdin.close()
            proc.wait(timeout=10)
