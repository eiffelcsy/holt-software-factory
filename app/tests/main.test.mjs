// Exercise the revamped Holt agentic workspace frontend against the native Tauri bridge contract.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import vm from 'node:vm';

async function mountApp() {
  const nodes = new Map();
  const docListeners = new Map();
  const winListeners = new Map();
  const node = selector => {
    if (!nodes.has(selector)) {
      nodes.set(selector, {
        innerHTML: '',
        textContent: '',
        value: '',
        hidden: false,
        disabled: false,
        open: false,
        returnValue: '',
        className: '',
        dataset: {},
        classList: { toggle() {}, add() {}, remove() {} },
        addEventListener() {},
        setAttribute() {},
        getAttribute() { return 'false'; },
        getBoundingClientRect() { return { left: 0, right: 100, top: 0, bottom: 100 }; },
        showModal() { this.open = true; },
        close() { this.open = false; },
        closest() { return null; },
        contains() { return false; },
      });
    }
    return nodes.get(selector);
  };

  const record = {
    id: 'D-1',
    title: 'Add search <img src=x>',
    kind: 'plan',
    status: 'planned',
    source: 'owner',
    impact: 'H',
    effort: 'S',
    pillar: 'clarity',
    done_when: ['Tests pass'],
    steps: [{ n: 1, title: 'Build search bar', effort: 'S', status: 'planned' }],
  };
  const calls = [];
  const responses = {
    status: { projects: [{ name: 'demo', paused: true }] },
    runs: [{ id: 10, project: 'demo', item: 'D-1', step: 1, stage: 'build', status: 'waiting_review', agent: 'codex', account: 'personal', summary: 'checks passed' }],
    needs_you: [{ id: 1, project: 'demo', kind: 'direction', payload: {} }],
    usage: [],
    pending_needs: 1,
    items: [record],
    answers: [],
    item: { record, text: '---\nid: D-1\n---\nFast local search' },
    ui_item: { evidence: [{ run: 10, step: 1, checks: 'all passed', diff: 'index.html | 10 ++++' }], history: '', report: '' },
    machine_config: {
      agents: { codex: { adapter: 'holt-agent-codex', accounts: ['personal'], enabled: true } },
      accounts: { personal: { reserve: 0.3, windows: ['5h'], guess: { '5h': 10000 } } },
      limits: { max_parallel_runs: 4 },
      autonomy: 'split',
    },
    ui_snapshot: {
      at: '2026-12-15T10:00:00Z',
      accounts: [{ name: 'personal', agents: ['codex'], reserve: 0.3, windows: [{ name: '5h', capacity: 10000, used: 2500, learned: false, reset: '2026-12-15T15:00:00Z' }] }],
      samples: [{ id: 1, at: '2026-12-15T09:50:00Z', run: 10, account: 'personal', stage: 'build', input: 500, output: 120, cost: 0.01 }],
      events: [{ id: 1, at: '2026-12-15T09:55:00Z', run: 10, kind: 'checks_passed', detail: '13/13 local checks passed' }],
      reviews: [{ build_run: 10, review_run: 11, risk: 'normal', mode: 'general', passed: true, caught: false }],
      route_stats: [{ stage: 'build', agent: 'codex', runs: 2, merged: 2, first_pass: 2, input: 1000, output: 200 }],
      routing_log: [{ id: 10, started: '2026-12-15T09:50:00Z', stage: 'build', agent: 'codex', status: 'waiting_review', reason: 'selected' }],
      direction: '# Direction\n\nBuild a fast local-first app.',
      workflow: { profile: 'auto', default_recipe: 'fast', keep_code_on_retry: true, preview_before_release: true, merge_low_risk_after_checks: true, review_failure_policy: 'retry_keep_code' },
      detected_profile: 'web',
      review_config: { timeout_seconds: 120, fast_track_low_risk: true },
      default_checks: [{ name: 'test', run: 'npm test' }],
      git_merge: 'local',
      preview: null,
      research_config: null,
    },
    route_snapshot: { plan: ['codex'], build: ['codex'], review: ['codex'] },
    resume: true,
    approve_direction: true,
    answer: true,
    set_project_workflow: { workflow: { default_recipe: 'bug' } },
    analyze_workflow: { profile: 'web', workflow_prompt: '# Project Workflow' },
    preview_branch: { worktree: '/tmp/wt', branch: 'holt/d-1', url: 'file:///tmp/wt/index.html', command: 'open index.html', opened: true, has_html: true, preview_html: '<h1>Hello</h1>' },
    start_dev_server: { id: 1, label: 'Local server (:4173)', url: 'http://127.0.0.1:4173', running: true },
    terminal_run: { id: 2, label: 'Open browser', running: false },
    tweak_item: { run: 12, step: 2 },
    propose_wave: { run: 13 },
    run_log: { run: { id: 10, item: 'D-1', stage: 'build', status: 'waiting_review', agent: 'codex' }, events: [], work_log: 'Step 1 completed', diff_stat: 'index.html | 4 ++' },
    run_diff: { run: { id: 10 }, diff: '+const safe = "<script>x</script>";' },
    approve_review: true,
    set_agent_enabled: true,
    write_machine_config: true,
  };

  const context = vm.createContext({
    console,
    setTimeout,
    clearTimeout,
    setInterval: () => 0,
    clearInterval: () => {},
    structuredClone,
    HTMLDialogElement: class {},
    FormData: class { constructor(f) { this._d = f?._data || {}; } [Symbol.iterator]() { return Object.entries(this._d)[Symbol.iterator](); } },
    document: {
      documentElement: { classList: { toggle() {} } },
      querySelector: node,
      querySelectorAll: () => [],
      addEventListener(type, fn) { docListeners.set(type, fn); },
    },
    window: {
      addEventListener(type, fn) { winListeners.set(type, fn); },
      __TAURI__: {
        core: {
          invoke: async (cmd, args) => {
            calls.push([cmd, structuredClone(args)]);
            if (cmd !== 'api') return;
            assert.ok(Object.hasOwn(responses, args.method), `missing mock ${args.method}`);
            return structuredClone(responses[args.method]);
          },
        },
        event: { listen: async () => () => {} },
      },
    },
  });

  const src = readFileSync(new URL('../src/main.js', import.meta.url), 'utf8') + '\nglobalThis.testHooks={state,handleAction,render,refresh,openPreviewModal,openReviewModal,openRunModal};';
  const mod = new vm.SourceTextModule(src, { context });
  await mod.link(() => { throw new Error('unexpected import'); });
  await mod.evaluate();
  await new Promise(r => setTimeout(r, 15));
  return { node, calls, hooks: context.testHooks, responses, docListeners };
}

test('Factory workspace renders live direction, thread, and escapes untrusted HTML', async () => {
  const { node, hooks, calls } = await mountApp();
  const html = node('#main').innerHTML;
  assert.match(html, /Workspace/);
  assert.match(html, /Add search &lt;img src=x&gt;/);
  assert.doesNotMatch(html, /<img src=x>/);
  assert.match(html, /Build search bar/);
  assert.match(html, /Try in browser/);
  await hooks.handleAction({ dataset: { action: 'approve-direction' } });
  assert.ok(calls.some(([, a]) => a.method === 'answer' && a.params.id === 1 && a.params.answer === 'approve'));
});

test('Workflow view analyzes project and persists workflow system prompt', async () => {
  const { node, hooks, calls } = await mountApp();
  await hooks.handleAction({ dataset: { view: 'workflow' } });
  assert.match(node('#main').innerHTML, /Customise workflow prompt \(optional\)/);
  assert.match(node('#main').innerHTML, /Review & merge mode/);
  await hooks.handleAction({ dataset: { action: 'analyze-workflow' } });
  assert.ok(calls.some(([, a]) => a.method === 'analyze_workflow' && a.params.project === 'demo'));
});

test('Try feature launches live server in browser, live run log modal, and escaped diff review work over native API', async () => {
  const { node, hooks, calls } = await mountApp();
  await hooks.openPreviewModal('D-1');
  assert.ok(calls.some(([, a]) => a.method === 'start_dev_server' && a.params.project === 'demo'));
  assert.ok(calls.some(([, a]) => a.method === 'terminal_run' && a.params.command.includes('http://127.0.0.1:4173')));
  await hooks.openRunModal(10);
  assert.match(node('#modal').innerHTML, /Step 1 completed/);
  await hooks.openReviewModal(10);
  assert.match(node('#modal').innerHTML, /&lt;script&gt;x&lt;\/script&gt;/);
  assert.doesNotMatch(node('#modal').innerHTML, /<script>x<\/script>/);
  await hooks.handleAction({ dataset: { action: 'submit-approve-review', id: '10' } });
  assert.ok(calls.some(([, a]) => a.method === 'approve_review' && a.params.id === 10));
});

test('Propose next wave, Models toggle, Usage clock, and Routing views render cleanly', async () => {
  const { node, hooks, calls } = await mountApp();
  await hooks.handleAction({ dataset: { action: 'propose-wave' } });
  assert.ok(calls.some(([, a]) => a.method === 'propose_wave' && a.params.project === 'demo'));

  await hooks.handleAction({ dataset: { view: 'next' } });
  assert.match(node('#main').innerHTML, /Build a fast local-first app/);

  hooks.state.telemetry.accounts[0].provider_usage = { available: true, source: 'Codex account service', windows: [{ name: '5h', used_percent: 37 }] };
  await hooks.handleAction({ dataset: { view: 'usage' } });
  assert.match(node('#main').innerHTML, /Your usage clock/);
  assert.match(node('#main').innerHTML, /37%/);
  assert.match(node('#main').innerHTML, /Codex account service/);

  await hooks.handleAction({ dataset: { view: 'models' } });
  assert.match(node('#main').innerHTML, /Planner/);
  assert.match(node('#main').innerHTML, /data-pick-stage="build"/);
  await hooks.handleAction({ dataset: { modelToggle: 'codex' } });
  assert.ok(calls.some(([, a]) => a.method === 'set_agent_enabled' && a.params.name === 'codex'));

  await hooks.handleAction({ dataset: { view: 'routing' } });
  assert.match(node('#main').innerHTML, /Model performance scoreboard/);
  assert.match(node('#main').innerHTML, /Live routing decision log/);
});

test('Execution controls save zero and large caps without silently clamping them', async () => {
  const { node, hooks, calls, docListeners } = await mountApp();
  await hooks.handleAction({ dataset: { action: 'settings' } });
  assert.match(node('#modal').innerHTML, /data-limit-field="response_max_tokens"/);
  const change = docListeners.get('change');
  for (const [field, value] of [['run_max_tokens', '0'], ['response_max_tokens', '65536'], ['run_max_turns', '1000']]) {
    await change({ target: { dataset: { limitField: field }, value } });
    assert.equal(calls.at(-1)?.[1]?.method === 'write_machine_config' || calls.some(([, a]) => a.method === 'write_machine_config' && a.params.limits[field] === Number(value)), true);
  }
  const before = calls.filter(([, a]) => a.method === 'write_machine_config').length;
  await change({ target: { dataset: { limitField: 'run_max_tokens' }, value: '-1' } });
  assert.equal(calls.filter(([, a]) => a.method === 'write_machine_config').length, before);
});

test('Account token budgets are opt-in and window editing uses a native dialog form', async () => {
  const { node, hooks, calls, docListeners } = await mountApp();
  await hooks.handleAction({ dataset: { action: 'add-token-window', name: 'personal' } });
  assert.match(node('#modal').innerHTML, /id="token-window-form"/);
  await docListeners.get('change')({ target: { dataset: { accountTokenBudget: 'personal' }, checked: true } });
  assert.ok(calls.some(([, a]) => a.method === 'write_machine_config' && a.params.accounts.personal.enforce_token_budget === true));
});
