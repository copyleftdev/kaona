"""Score the retained Jev calls and verify the reviewed and merged fixture with Git."""
import ast
import json
from pathlib import Path
import subprocess
import sys

here = Path(__file__).resolve().parent
cases = json.loads((here / "cases.json").read_text())
calls = json.loads((here / "live-calls.json").read_text())
scores = {"tone": 0, "action": 0}
for case, call in zip(cases, calls, strict=True):
    if call["source"] != case["source"] or call["request"]["state"] != case["text"]:
        raise ValueError("transcript and sample disagree")
    for field in scores:
        answer = call["response"]["answers"][field]
        if answer["type"] != "choice" or answer["choice"] not in call["request"]["questions"][field]["criteria"]:
            raise ValueError("invalid choice")
        scores[field] += answer["choice"] == case["expected_" + field]

reviewed = cases[0]["original_commit"]
merged = "548994ea0c61465574cbfdd636a894a692f54b94"
signature = {}
for rev in (reviewed, merged):
    spec = rev + ":tests/conftest.py"
    text = subprocess.check_output(["git", "-C", sys.argv[1], "show", spec])
    tree = ast.parse(text)
    fixture = next(node for node in tree.body if isinstance(node, ast.FunctionDef)
                   and node.name == "_standard_os_environ")
    methods = sorted({ast.unparse(node.func) for node in ast.walk(fixture)
                      if isinstance(node, ast.Call)})
    signature[rev] = {"fixture_args": [arg.arg for arg in fixture.args.args],
                      "fixture_calls": methods,
                      "uses_requested_context": any(isinstance(node, ast.Call)
                          and ast.unparse(node.func) == "pytest.MonkeyPatch.context"
                          for node in ast.walk(tree))}
print(json.dumps({"passages": len(cases), "matches": scores, "git": signature}, indent=2))
