#!/usr/bin/env python3
"""Start an isolated local trial, with a paused demo repository and no model calls."""
import json
import os
from pathlib import Path
import socket
import subprocess
import time

ROOT = Path(__file__).resolve().parents[1]
TRIAL = ROOT / 'trial'
HOME = TRIAL / 'state'
DEMO = TRIAL / 'demo'
BIN = ROOT / 'target/release'
INSTALLED_APP = Path.home() / 'Applications/Holt.app/Contents/MacOS/Holt'
APP = INSTALLED_APP if INSTALLED_APP.exists() else ROOT / 'dist/Holt.app/Contents/MacOS/Holt'


def call(method, params=None):
    with socket.socket(socket.AF_UNIX) as connection:
        connection.settimeout(30)
        connection.connect(str(HOME / 'holt.sock'))
        connection.sendall((json.dumps({'id': 1, 'method': method, 'params': params or {}}) + '\n').encode())
        response = json.loads(connection.makefile().readline())
    if not response['ok']:
        raise RuntimeError(response['error'])
    return response['result']


def git(*args):
    subprocess.run(['git', *args], cwd=DEMO, check=True, stdout=subprocess.DEVNULL)


def main():
    if not (BIN / 'holt').exists() or not APP.exists():
        raise SystemExit('Build the app first: scripts/build-app.sh')
    HOME.mkdir(parents=True, exist_ok=True)
    if not (HOME / 'state.db').exists() and not (DEMO / '.git').exists():
        DEMO.mkdir(parents=True, exist_ok=True)
        (DEMO / 'tests').mkdir(exist_ok=True)
        (DEMO / 'index.html').write_text('''<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>Small things, well made</title>
<style>body{background:#1c1b1a;color:#cecdc3;font:18px/1.7 system-ui;max-width:780px;margin:100px auto;padding:24px}h1{font-size:56px;font-weight:300;line-height:1.1}small{color:#da702c;letter-spacing:2px}section{border-top:1px solid #403e3c;margin-top:48px;padding-top:24px}</style></head>
<body><small>A HOLT TRIAL</small><h1>Small things,<br>well made.</h1><p>A tiny website for testing your local software factory.</p></body></html>
''')
        (DEMO / 'package.json').write_text(json.dumps({'name': 'holt-trial', 'private': True, 'scripts': {'test': 'node --test'}}, indent=2) + '\n')
        (DEMO / 'tests/site.test.mjs').write_text(r'''import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const html=readFileSync(new URL('../index.html',import.meta.url),'utf8');
test('the page has a title, heading and language',()=>{
 assert.match(html, /<title>[^<]+<\/title>/);
 assert.match(html, /<h1>[\s\S]+<\/h1>/);
 assert.match(html, /<html lang="en">/);
});
''')
        (DEMO / 'README.md').write_text('# Holt trial\n\nAn isolated demo project. Open index.html to see the site; run npm test for its checks.\n')
        git('init', '-q', '-b', 'main')
        git('add', '.')
        git('-c', 'user.name=Holt', '-c', 'user.email=holt@localhost', 'commit', '-qm', 'Start the local trial')
    env = dict(os.environ)
    env['HOLT_HOME'] = str(HOME)
    env['PATH'] = f'{ROOT}/trial/tools/antigravity:{Path.home()}/.local/bin:{ROOT}/trial/tools/gemini/node_modules/.bin:{BIN}:{Path.home()}/.cargo/bin:/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS:{env.get("PATH", "")} '
    env['PATH'] = env['PATH'].rstrip()
    try:
        call('status')
    except (OSError, RuntimeError):
        with (HOME / 'foreman.log').open('ab') as log:
            process = subprocess.Popen([str(BIN / 'holt'), 'foreman', 'run'], env=env, stdout=log, stderr=log, start_new_session=True)
        (HOME / 'foreman.pid').write_text(str(process.pid))
        for _ in range(100):
            try:
                call('status')
                break
            except OSError:
                if process.poll() is not None:
                    raise RuntimeError((HOME / 'foreman.log').read_text())
                time.sleep(.05)
        else:
            raise RuntimeError('Foreman did not start')
    if not call('projects'):
        call('add_project', {'path': str(DEMO), 'name': 'demo'})
        call('write_direction', {'project': 'demo', 'text': '# Direction\n\n## Vision\nA small, well-tested website that demonstrates local agent development.\n\n## Pillars\n- **Clarity**: plain copy and accessible HTML.\n- **Simplicity**: no runtime dependencies.\n\n## Now\nMake one contained improvement and verify it with Node tests.\n\n## Never\nNo network services, dependencies, tracking or remote pushes.\n'})
        call('new_item', {'project': 'demo', 'title': 'Add an About section to the demo page', 'kind': 'plan', 'body': 'Add an accessible About section explaining the demo, in the existing visual style. Add a Node test that verifies the new section.'})
        item=call('items', {'project': 'demo'})[0]
        text=f'''---
id: {item['id']}
title: Add an About section to the demo page
kind: plan
status: planned
impact: H
effort: S
source: owner
pillar: clarity
depends_on: []
done_when:
  - index.html has an accessible About section explaining the demo.
  - A Node test checks the new section, and npm test passes.
steps:
  - {{ n: 1, title: Add and test the About section, effort: S, status: planned }}
---
Add a short About section to index.html in its current style. Use semantic HTML and a heading. Add a built-in Node test covering the section. Do not add dependencies or change the project configuration.
'''
        call('write_item', {'project': 'demo', 'id': item['id'], 'text': text})
        call('write_machine_config', {'agents': {'codex': {'adapter': str(BIN / 'holt-agent-codex'), 'accounts': ['trial-subscription']}}, 'accounts': {'trial-subscription': {'billing': 'subscription'}}, 'projects': {'demo': {'path':str(DEMO),'share':1}}, 'limits': {'max_parallel_runs':2,'verify_tries':2,'run_max_tokens':0,'run_timeout_seconds':0}})
    with (HOME / 'app.log').open('ab') as log:
        process=subprocess.Popen([str(APP)],env=env,stdout=log,stderr=log,start_new_session=True)
        (HOME / 'app.pid').write_text(str(process.pid))
    print(f'Opened Holt local trial: {DEMO}')
    print('This launch makes no model calls. Existing project history and pause settings are preserved; review Bridge before starting work.')

if __name__ == '__main__':
    main()
