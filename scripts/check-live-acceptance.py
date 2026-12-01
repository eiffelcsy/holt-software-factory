#!/usr/bin/env python3
"""Read-only verification of the retained live milestone fixtures and their evidence."""
import argparse
import json
from pathlib import Path
import socket
import sqlite3
import subprocess

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--home', type=Path, required=True)
parser.add_argument('--fixtures', type=Path, required=True)
args = parser.parse_args()
proof = json.loads((args.fixtures / 'proof.json').read_text())
db = sqlite3.connect(f'file:{args.home}/state.db?mode=ro', uri=True)


def call(method, params=None):
    with socket.socket(socket.AF_UNIX) as connection:
        connection.settimeout(30)
        connection.connect(str(args.home / 'holt.sock'))
        connection.sendall((json.dumps({'id': 1, 'method': method, 'params': params or {}}) + '\n').encode())
        result = json.loads(connection.makefile().readline())
    assert result['ok'], result.get('error')
    return result['result']


def git(path, *argv):
    return subprocess.check_output(['git', *argv], cwd=path, text=True).strip()


def question(id):
    kind, answer, payload = db.execute('SELECT kind,answer,payload FROM needs_you WHERE id=?', [id]).fetchone()
    return kind, answer, json.loads(payload)


kind, answer, payload = question(proof['direction']['question'])
assert kind == 'direction' and answer == 'approve' and payload['generated']
assert db.execute("SELECT approved_direction FROM project WHERE name='acceptance'").fetchone()[0] == payload['draft']
health = proof['health']
assert health['duplication_before'] > .2 and health['duplication_after'] == 0
assert call('item', {'project': 'healthcycle', 'id': 'H-2'})['record']['status'] == 'built'
assert git(args.fixtures / 'health', 'rev-parse', 'main:repeated.mjs') == health['code_blob']
request = json.loads((args.home / 'requests' / f"{health['review']}.json").read_text())
assert git(args.home / 'worktrees' / 'healthcycle' / f"stage-{health['review']}", 'rev-parse', 'HEAD') == request['verification']['head']
assert db.execute('SELECT agent FROM run WHERE id=?', [health['verification']]).fetchone()[0] == 'verification'
owner = proof['split']
record = call('item', {'project': 'ownerflows', 'id': owner['item']})['record']
assert record['status'] == 'shipped' and all(s['status'] == 'built' for s in record['steps'])
assert record['done_when'] == owner['before']['done_when']
assert record['steps'][0] == owner['before']['steps'][0]
assert record['steps'][-1]['title'] == owner['before']['steps'][-1]['title']
assert 'v0.1.0' in git(args.fixtures / 'ownerflows', 'tag', '--list')
gate = proof['dependency_gate']
kind, answer, payload = question(gate['approval'])
assert kind == 'irreversible' and gate['fingerprint'] in answer
assert call('item', {'project': 'gate', 'id': gate['item']})['record']['status'] == 'shipped'
assert json.loads((args.fixtures / 'gate' / 'package.json').read_text())['devDependencies'][gate['package']] == 'file:./' + gate['package']
assert all(p['paused'] for p in call('projects'))
assert not any(r['status'] in ['starting', 'running', 'checking', 'merging', 'queued'] for r in call('runs'))
print(json.dumps({'direction': 'passed', 'health_refactor': 'passed', 'owner_split_release': 'passed',
                  'dependency_gate': 'passed', 'all_fixtures_paused': True}, indent=2))
