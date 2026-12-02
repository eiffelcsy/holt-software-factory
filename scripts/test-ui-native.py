#!/usr/bin/env python3
"""Render native UI with a read-only snapshot of an existing paused/live project.

No mutations or model calls are permitted by the Swift test bridge. Output includes
private project text; keep captures/seed outside version control.
"""
import argparse
import json
import os
from pathlib import Path
import socket
import subprocess

parser = argparse.ArgumentParser()
parser.add_argument('--home', type=Path, required=True)
parser.add_argument('--project', required=True)
parser.add_argument('--output', type=Path, required=True)
parser.add_argument('--queued-fixture', action='store_true', help='Add a labelled queued-run layout fixture to the read-only seed')
args = parser.parse_args()
root = Path(__file__).resolve().parents[1]


def call(method, params=None):
    with socket.socket(socket.AF_UNIX) as connection:
        connection.settimeout(120)
        connection.connect(str(args.home / 'holt.sock'))
        connection.sendall((json.dumps({'id': 1, 'method': method, 'params': params or {}}) + '\n').encode())
        reply = json.loads(connection.makefile().readline())
    if not reply['ok']:
        raise RuntimeError(reply['error'])
    return reply['result']


args.output.mkdir(parents=True, exist_ok=True, mode=0o700)
os.chmod(args.output, 0o700)
seed = {m: call(m) for m in ['status', 'runs', 'needs_you', 'usage', 'pending_needs', 'machine_config', 'agents_status']}
seed['status']['projects'] = [p for p in seed['status']['projects'] if p['name'] == args.project]
if not seed['status']['projects']:
    raise SystemExit('Unknown project')
seed.update({m: call(m, {'project': args.project}) for m in ['ui_snapshot', 'items', 'docs', 'direction', 'health']})
seed['route_snapshot'] = call('route_snapshot', {'project': args.project})
for item in seed['items']:
    for method in ['item', 'ui_item']:
        value = call(method, {'project': args.project, 'id': item['id']})
        seed[f"{method}::{item['id']}"] = value
        seed.setdefault(method, value)
if args.queued_fixture:
    record = seed['items'][0]
    seed['runs'].insert(0, {'id': -1, 'project': args.project, 'item': record['id'], 'step': 1,
                            'stage': 'build', 'status': 'queued', 'agent': None,
                            'summary': 'LAYOUT TEST FIXTURE · queued action sizing only'})
seed_file = args.output / 'seed.json'
seed_file.write_text(json.dumps(seed))
seed_file.chmod(0o600)
subprocess.run(['swift', str(root / 'scripts/test-ui-native.swift'), str(root / 'app/src'), str(seed_file), str(args.output)], check=True)

result = json.loads((args.output / 'result.json').read_text())
if result.get('failures'):
    raise SystemExit(f"Native acceptance failed: {len(result['failures'])} failures; see {args.output / 'result.json'}")
