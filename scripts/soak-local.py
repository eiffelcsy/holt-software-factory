#!/usr/bin/env python3
"""Exercise a real isolated daemon with deterministic adapters, never a live model.

Keeps a summary.json and daemon log under a fresh output directory, and a scrubbed
evidence JSON (``--evidence``) for citing a bounded run from the repo. This measures
local workflow reliability, not live-provider calibration or cross-vendor quality.
"""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import shlex
import shutil
import signal
import socket
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
WORKER = r'''#!/bin/sh
set -eu
cat >/dev/null
branch=$(git branch --show-current)
case "$branch" in
stage/*-review)
    printf '%s\n' '{"t":"text","s":"{\"pass\":true,\"findings\":[]}"}' '{"t":"usage","input":8,"output":2,"unit":"tokens"}' '{"t":"done","ok":true,"summary":""}'
    exit 0
    ;;
esac
log=".factory/work/$(printf '%s' "$branch" | tr / -).md"
item=$(sed -n 's/^item: //p' "$log")
test -n "$item"
printf 'verified:%s\n' "$item" > "result-$item.txt"
at=$(date -u +%Y-%m-%dT%H:%M:%SZ)
cat > "$log" <<LOG
---
item: $item
step: 1
agent: fixture
updated: $at
---
Done: wrote result-$item.txt
Next: verify and merge
Open: none
LOG
git add .
GIT_AUTHOR_DATE="$at" GIT_COMMITTER_DATE="$at" git -c user.name=Fixture -c user.email=fixture@local commit -qm "Build $item"
printf '%s\n' '{"t":"usage","input":80,"output":20,"unit":"tokens"}' '{"t":"done","ok":true,"summary":"Deterministic fixture build"}'
'''


def timestamp():
    return datetime.now(timezone.utc).isoformat()


def source_commit():
    """The Holt checkout under test, not the soak's throwaway fixture repo."""
    try:
        return subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=ROOT, text=True,
                                       stderr=subprocess.DEVNULL).strip() or None
    except (OSError, subprocess.CalledProcessError):
        return None


def evidence(summary, cycles_requested, roots=None):
    """Portable copy of a summary: counts, status and commit, with local paths scrubbed."""
    def clean(value):
        for path, placeholder in (roots or {}).items():
            value = value.replace(str(path), placeholder)
        return value
    return {
        'kind': 'deterministic-local-daemon-soak-evidence',
        'status': 'passed' if summary['status'] == 'passed' else 'failed',
        'cycles_requested': cycles_requested,
        'cycles_completed': summary['cycles'],
        'restarts': summary['restarts'],
        'failures': [clean(failure) for failure in summary['failures']],
        'commit': summary.get('commit'),
        'binary_sha256': summary['binary_sha256'],
        'started': summary['started'],
        'ended': summary.get('ended') or timestamp(),
    }


def write_evidence(target, document):
    """Atomic, like summary.json."""
    target.parent.mkdir(parents=True, exist_ok=True)
    temporary = target.with_suffix('.tmp')
    temporary.write_text(json.dumps(document, indent=2) + '\n')
    temporary.replace(target)


class Soak:
    def __init__(self, args, home=None):
        self.args = args
        self.output = args.output.resolve()
        self.output.mkdir(parents=True, exist_ok=False, mode=0o700)
        binary = self.output / 'holt'
        shutil.copy2(args.binary, binary)
        self.binary = binary
        self.home = Path(home or tempfile.mkdtemp(
            prefix='holt-soak-', dir='/private/tmp' if os.uname().sysname == 'Darwin' else None))
        self.repo = self.output / 'repo'
        self.repo.mkdir()
        self.daemon = None
        self.log = (self.output / 'foreman.log').open('ab')
        self.env = dict(os.environ, HOLT_HOME=str(self.home))
        self.begin = time.monotonic()
        self.summary = {'kind': 'deterministic-local-daemon-soak', 'status': 'starting',
                        'started': timestamp(), 'home': str(self.home), 'cycles': 0,
                        'restarts': 0, 'failures': [], 'model_calls': 0,
                        'binary_sha256': hashlib.sha256(binary.read_bytes()).hexdigest()}
        (self.output / 'soak.pid').write_text(str(os.getpid()))
        self.save()

    def save(self):
        self.summary['elapsed_seconds'] = round(time.monotonic() - self.begin, 3)
        self.summary['updated'] = timestamp()
        target = self.output / 'summary.json'
        temporary = target.with_suffix('.tmp')
        temporary.write_text(json.dumps(self.summary, indent=2) + '\n')
        temporary.replace(target)

    def save_evidence(self):
        if not self.args.evidence:
            return
        self.summary['commit'] = source_commit()
        write_evidence(self.args.evidence, evidence(self.summary, self.args.cycles,
                                                    {self.home: '<home>', self.output: '<output>'}))

    def git(self, *argv):
        return subprocess.check_output(['git', *argv], cwd=self.repo, text=True, stderr=subprocess.STDOUT).strip()

    def clean_owner_view(self):
        # Finder metadata is outside Holt's records and can appear just from browsing the result folder.
        (self.repo / '.DS_Store').unlink(missing_ok=True)
        dirty = subprocess.check_output(['git', 'status', '--porcelain'], cwd=self.repo, text=True).strip()
        if dirty:
            raise RuntimeError(f'owner worktree is dirty before cycle: {dirty}')

    def call(self, method, params=None):
        with socket.socket(socket.AF_UNIX) as connection:
            connection.settimeout(30)
            connection.connect(str(self.home / 'holt.sock'))
            connection.sendall((json.dumps({'id': 1, 'method': method, 'params': params or {}}) + '\n').encode())
            reply = json.loads(connection.makefile().readline())
        if not reply['ok']:
            raise RuntimeError(f'{method}: {reply.get("error")}')
        return reply['result']

    def wait(self, check, label):
        deadline = time.monotonic() + 60
        while time.monotonic() < deadline:
            if self.daemon.poll() is not None:
                raise RuntimeError('isolated daemon exited unexpectedly')
            result = check()
            if result:
                return result
            time.sleep(.1)
        raise RuntimeError(f'Timed out: {label}')

    def start(self):
        self.daemon = subprocess.Popen([str(self.binary), 'foreman', 'run'],
                                       env=self.env, stdout=self.log, stderr=self.log)
        (self.output / 'daemon.pid').write_text(str(self.daemon.pid))
        def ready():
            try:
                return self.call('status')
            except (OSError, ValueError):
                return None
        self.wait(ready, 'daemon socket')

    def stop(self):
        if self.daemon and self.daemon.poll() is None:
            self.daemon.terminate()
            try:
                self.daemon.wait(timeout=10)
            except subprocess.TimeoutExpired:
                self.daemon.kill()
                self.daemon.wait()
        self.daemon = None

    def prepare(self):
        self.git('init', '-q', '-b', 'main')
        (self.repo / 'README.md').write_text('Deterministic local reliability fixture.\n')
        (self.repo / '.factory').mkdir()
        checks = "for file in result-*.txt; do test ! -f \"$file\" || grep -q '^verified:' \"$file\" || exit 1; done"
        config = {'checks': {'quick': [{'name': 'fixture integrity', 'run': checks}], 'standard': [{'extends': 'quick'}]},
                  'route': {'build': ['first', 'second'], 'review': ['first', 'second']}, 'audit': {'rate': 0}}
        (self.repo / '.factory/config.yaml').write_text(json.dumps(config))
        self.git('add', '.')
        self.git('-c', 'user.name=Fixture', '-c', 'user.email=fixture@local', 'commit', '-qm', 'Initial fixture')
        worker = self.output / 'worker.sh'
        worker.write_text(WORKER)
        worker.chmod(0o700)
        command = self.output / 'command.json'
        command.write_text(json.dumps({'argv': ['sh', str(worker)], 'env': {}, 'stdin': 'fixture'}))
        adapter = self.output / 'adapter'
        adapter.write_text("#!/bin/sh\ncase \"$1\" in\ncommand) cat "+shlex.quote(str(command))+" ;;\nparse) cat ;;\nstatus) printf '%s\\n' '{\"installed\":true,\"signed_in\":true}' ;;\nesac\n")
        adapter.chmod(0o700)
        self.start()
        self.call('write_machine_config', {
            'agents': {name: {'adapter': str(adapter), 'accounts': [name], 'enabled': True} for name in ['first', 'second']},
            'accounts': {name: {'windows': ['5h', '7d'], 'reserve': .3, 'guess': {'5h': 2000000, '7d': 20000000}} for name in ['first', 'second']},
            'limits': {'max_parallel_runs': 1, 'verify_tries': 1, 'run_timeout_seconds': 30, 'run_max_tokens': 1000}
        })
        self.call('add_project', {'path': str(self.repo), 'name': 'soak'})
        question = next(q for q in self.call('needs_you') if q['kind'] == 'direction')
        self.call('answer', {'id': question['id'], 'answer': 'approve'})

    def cycle(self):
        count = self.summary['cycles']
        self.call('pause', {'project': 'soak'})
        self.clean_owner_view()
        for name, enabled in [('first', count % 2 == 0), ('second', count % 2 != 0)]:
            self.call('set_agent_enabled', {'name': name, 'enabled': enabled})
        self.call('new_item', {'project': 'soak', 'title': f'Fixture {count + 1}', 'kind': 'plan'})
        item = max(self.call('items', {'project': 'soak'}), key=lambda row: int(row['id'].rsplit('-', 1)[1]))
        item.update(status='planned', effort='S', done_when=['Fixture output passes integrity checks'],
                    steps=[{'n': 1, 'title': 'Write fixture result', 'effort': 'S', 'status': 'planned'}])
        header = '\n'.join(f'{key}: {json.dumps(value)}' for key, value in item.items() if key != 'steps')
        steps = '\n'.join('  - '+json.dumps(step) for step in item['steps'])
        self.call('write_item', {'project': 'soak', 'id': item['id'], 'text': f'---\n{header}\nsteps:\n{steps}\n---\nDeterministic reliability fixture.\n'})
        self.call('resume', {'project': 'soak'})
        def merged():
            runs = [r for r in self.call('runs') if r['item'] == item['id']]
            failure = next((r for r in runs if r['status'] == 'needs_owner'), None)
            if failure:
                raise RuntimeError(f'Fixture failed: {failure}')
            return next((r for r in runs if r['stage'] == 'build' and r['status'] == 'merged'), None)
        build = self.wait(merged, 'build and review merge')
        assert build['agent'] == ('first' if count % 2 == 0 else 'second'), build
        assert (self.repo / f"result-{item['id']}.txt").read_text() == f"verified:{item['id']}\n"
        release = self.wait(lambda: next((q for q in self.call('needs_you') if q['kind'] == 'release'), None), 'release question')
        self.call('answer', {'id': release['id'], 'answer': 'approve', 'version': f'v0.0.{count + 1}'})
        assert self.call('item', {'project': 'soak', 'id': item['id']})['record']['status'] == 'shipped'
        self.clean_owner_view()
        assert self.git('status', '--porcelain') == ''
        report = self.call('report', {'project': 'soak', 'id': item['id']})
        assert 'Verification output' in report, report
        self.call('digest')
        self.call('pause', {'project': 'soak'})
        active = [r for r in self.call('runs') if r['status'] not in ['merged', 'cancelled', 'needs_owner']]
        assert not active, active
        self.summary['cycles'] += 1
        if self.summary['cycles'] % self.args.restart_every == 0:
            self.stop()
            self.start()
            self.summary['restarts'] += 1
            assert self.call('projects')[0]['paused'] is True
        self.summary['last_build'] = build['id']
        self.summary['status'] = 'running'
        self.save()
        print(json.dumps(self.summary), flush=True)

    def run(self):
        try:
            self.prepare()
            while self.summary['cycles'] < self.args.cycles:
                self.cycle()
                if self.summary['cycles'] < self.args.cycles:
                    time.sleep(self.args.interval_seconds)
            self.summary['status'] = 'passed'
        except BaseException as error:
            self.summary['status'] = 'interrupted' if isinstance(error, KeyboardInterrupt) else 'failed'
            self.summary['failures'].append(f'{type(error).__name__}: {error}')
            raise
        finally:
            if self.daemon and self.daemon.poll() is None:
                try:
                    self.call('pause')
                    for run in self.call('runs'):
                        if run['status'] in ['starting', 'running', 'checking']:
                            self.call('stop_run', {'id': run['id']})
                except Exception as error:
                    self.summary['failures'].append(f'Cleanup: {error}')
                    self.summary['status'] = 'failed'
            self.stop()
            self.summary['ended'] = timestamp()
            self.save()
            self.save_evidence()
            self.log.close()


def self_test():
    """Exercise the evidence writer without a daemon."""
    workspace = Path(tempfile.mkdtemp(prefix='holt-soak-self-test-'))
    try:
        source = workspace / 'source'
        source.mkdir()
        git = ['git', '-c', 'user.name=Self', '-c', 'user.email=self@local']
        subprocess.run([*git, 'init', '-q', '-b', 'main'], cwd=source, check=True)
        subprocess.run([*git, 'commit', '-q', '--allow-empty', '-m', 'source'], cwd=source, check=True)
        head = subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=source, text=True).strip()
        global ROOT
        saved_root, ROOT = ROOT, source
        try:
            assert source_commit() == head, 'evidence commit must come from the Holt checkout'
            home = workspace / 'home'
            home.mkdir()
            binary = workspace / 'holt'
            binary.write_text('placeholder\n')
            args = argparse.Namespace(cycles=20, evidence=workspace / 'evidence.json',
                                      output=workspace / 'output', binary=binary)
            soak = Soak(args, home)
            assert 'elapsed_seconds' in json.loads((soak.output / 'summary.json').read_text())
            # A fixture repo with its own commit: the evidence must never record this HEAD instead of Holt's.
            subprocess.run([*git, 'init', '-q', '-b', 'main'], cwd=soak.repo, check=True)
            subprocess.run([*git, 'commit', '-q', '--allow-empty', '-m', 'fixture'], cwd=soak.repo, check=True)
            base = {'cycles': 2, 'restarts': 1, 'failures': [], 'home': str(home),
                    'started': '2026-12-03T00:00:00+00:00', 'ended': '2026-12-03T00:10:00+00:00',
                    'binary_sha256': 'ab' * 32, 'commit': 'cd' * 20}
            failed = dict(base, status='failed',
                          failures=[f'RuntimeError: timed out at {home}/holt.sock', f'dirty: {soak.output}/repo'])
            for summary, expected in [(dict(base, status='passed'), 'passed'), (failed, 'failed')]:
                soak.summary = summary
                soak.save_evidence()
                text = args.evidence.read_text()
                document = json.loads(text)
                assert set(document) == {'kind', 'status', 'cycles_requested', 'cycles_completed', 'restarts',
                                         'failures', 'commit', 'binary_sha256', 'started', 'ended'}, document
                assert document['status'] == expected, document
                assert document['cycles_requested'] == 20 and document['cycles_completed'] == 2, document
                assert document['commit'] == head, document['commit']
                for forbidden in ('/Users/', '/home/', str(workspace)):
                    assert forbidden not in text, (forbidden, text)
            assert json.loads(text)['failures'] == ['RuntimeError: timed out at <home>/holt.sock',
                                                    'dirty: <output>/repo']
            assert not (workspace / 'evidence.tmp').exists()
            soak.log.close()
        finally:
            ROOT = saved_root
    finally:
        shutil.rmtree(workspace)
    print('soak self-test passed')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, help='Must not already exist')
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/holt')
    parser.add_argument('--cycles', type=int, help='Stop after this many full cycles')
    parser.add_argument('--interval-seconds', type=int, default=60)
    parser.add_argument('--restart-every', type=int, default=10)
    parser.add_argument('--evidence', type=Path, help='Write a scrubbed evidence JSON here')
    parser.add_argument('--self-test', action='store_true', help='Check the evidence writer and exit')
    args = parser.parse_args()
    if args.self_test:
        self_test()
        return
    if args.output is None:
        parser.error('--output is required')
    if args.cycles is None or args.cycles <= 0:
        parser.error('--cycles must be a positive integer')
    if args.restart_every <= 0 or args.interval_seconds < 0:
        parser.error('--restart-every must be positive; --interval-seconds must not be negative')
    args.binary = args.binary.resolve(strict=True)
    def interrupted(*_):
        raise KeyboardInterrupt()
    signal.signal(signal.SIGTERM, interrupted)
    Soak(args).run()


if __name__ == '__main__':
    main()
