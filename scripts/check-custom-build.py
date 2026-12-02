#!/usr/bin/env python3
"""Live custom-model acceptance in a disposable project using an existing Keychain reference."""
import argparse
import json
import os
from pathlib import Path
import socket
import subprocess
import time

parser = argparse.ArgumentParser()
parser.add_argument("--home", type=Path, required=True)
parser.add_argument("--connection", required=True)
parser.add_argument("--output", type=Path, required=True)
args = parser.parse_args()
root = Path(__file__).resolve().parents[1]
output = args.output.resolve()
if len(str(output / "home/holt.sock").encode()) >= 104:
    parser.error("Use a short output path, for example /private/tmp/holt-api-build")
output.mkdir(mode=0o700)
home = output / "home"
repo = output / "repo"
repo.mkdir()
home.mkdir(mode=0o700)


def call(directory, method, params=None):
    with socket.socket(socket.AF_UNIX) as connection:
        connection.settimeout(30)
        connection.connect(str(directory / "holt.sock"))
        connection.sendall((json.dumps({"id": 1, "method": method, "params": params or {}}) + "\n").encode())
        response = json.loads(connection.makefile().readline())
    if not response["ok"]:
        raise RuntimeError(f"{method}: {response['error']}")
    return response["result"]


def git(*arguments):
    return subprocess.check_output(["git", *arguments], cwd=repo, text=True).strip()


machine = call(args.home, "machine_config")
agent = dict(machine["agents"][args.connection])
if not agent.get("secret_ref"):
    raise SystemExit("Select an existing custom API connection")
agent.update(adapter=str(root / "target/debug/holt-agent-custom"), accounts=["fixture"], enabled=True,
             stages=["build", "review"])
git("init", "-q", "-b", "main")
(repo / ".factory").mkdir()
(repo / ".factory/config.yaml").write_text(json.dumps({
    "checks": {"quick": [{"name": "unit tests", "run": "node --test"}], "standard": [{"extends": "quick"}]},
    "route": {"build": ["api"], "review": ["api"]}, "audit": {"rate": 0}
}))
(repo / "math.js").write_text("exports.add = (left, right) => 2;\n")
(repo / "math.test.js").write_text(
    "const assert = require('node:assert/strict');\nassert.equal(require('./math').add(1, 1), 2);\n")
(repo / "AGENTS.md").write_text(
    "# Fixture instructions\nRead the code and tests. First add a regression test and run it to show the failure. "
    "Then fix the implementation, run tests again, and update the step work log last. "
    "The foreman commits your output; do not use git commands. No dependencies or network.\n")
git("add", ".")
git("-c", "user.name=Holt fixture", "-c", "user.email=fixture@local", "commit", "-qm", "Initial fixture")
environment = dict(os.environ, HOLT_HOME=str(home))
environment["PATH"] = str(root / "target/debug") + ":" + environment.get("PATH", "")
proof = {"status": "starting", "connection": args.connection, "project": "disposable custom API coding acceptance"}
daemon = None
try:
    with (output / "foreman.log").open("wb") as log:
        daemon = subprocess.Popen([str(root / "target/debug/holt"), "foreman", "run"],
                                  env=environment, stdout=log, stderr=log)
    for _ in range(100):
        if daemon.poll() is not None:
            raise RuntimeError("Isolated daemon exited; see foreman.log")
        try:
            call(home, "status")
            break
        except (OSError, RuntimeError):
            time.sleep(.1)
    else:
        raise RuntimeError("Isolated daemon did not become ready")
    call(home, "write_machine_config", {
        "agents": {"api": agent},
        "accounts": {"fixture": {"windows": ["1d"], "reserve": 0, "guess": {"1d": 1000000}}},
        "limits": {"max_parallel_runs": 1, "verify_tries": 1, "run_timeout_seconds": 240, "run_max_tokens": 50000}
    })
    call(home, "add_project", {"path": str(repo), "name": "fixture"})
    question = next(question for question in call(home, "needs_you") if question["kind"] == "direction")
    call(home, "answer", {"id": question["id"], "answer": "approve"})
    call(home, "new_item", {"project": "fixture", "title": "Implement addition correctly", "kind": "plan"})
    item = call(home, "items", {"project": "fixture"})[0]
    item.update(status="planned", effort="S", done_when=["Addition works for positive and negative numbers; node --test passes"],
                steps=[{"n": 1, "title": "Add failing regressions, implement addition, test and update work log",
                        "effort": "S", "status": "planned"}])
    header = "\n".join(f"{key}: {json.dumps(value)}" for key, value in item.items() if key != "steps")
    steps = "\n".join("  - " + json.dumps(step) for step in item["steps"])
    call(home, "write_item", {"project": "fixture", "id": item["id"], "text": f"---\n{header}\nsteps:\n{steps}\n---\n"
         "Fix math.js so add(2, 3) is 5 and add(-1, 1) is 0. First add those failing assertions to "
         "math.test.js and run node --test to observe failure. Then implement addition, rerun node --test "
         "successfully and update the step work log last. Do not edit configuration or add dependencies.\n"})
    call(home, "resume", {"project": "fixture"})
    deadline = time.monotonic() + 300
    while time.monotonic() < deadline:
        runs = call(home, "runs")
        proof["runs"] = [{key: run.get(key) for key in ["id", "stage", "status", "agent", "summary"]} for run in runs]
        (output / "proof.json").write_text(json.dumps(proof, indent=2))
        failed = next((run for run in runs if run["status"] == "needs_owner"), None)
        if failed:
            raise RuntimeError(f"Live fixture needs attention: run {failed['id']} · {failed['summary']}")
        if any(run["stage"] == "build" and run["status"] == "merged" for run in runs):
            break
        time.sleep(1)
    else:
        raise RuntimeError("Live fixture timed out")
    checks = subprocess.run(["node", "--test"], cwd=repo, capture_output=True, text=True)
    proof["tests"] = checks.stdout + checks.stderr
    assert checks.returncode == 0, proof["tests"]
    assertion = subprocess.run(["node", "-e",
        "const a=require('./math').add;if(a(2,3)!==5||a(-1,1)!==0)process.exit(1)"], cwd=repo)
    assert assertion.returncode == 0
    proof.update(status="passed", head=git("rev-parse", "HEAD"))
    print(json.dumps({"status": "passed", "output": str(output)}), flush=True)
except Exception as error:
    proof.update(status="failed", error=str(error))
    raise
finally:
    (output / "proof.json").write_text(json.dumps(proof, indent=2))
    if daemon:
        daemon.terminate()
        try:
            daemon.wait(timeout=10)
        except subprocess.TimeoutExpired:
            daemon.kill()
            daemon.wait()
