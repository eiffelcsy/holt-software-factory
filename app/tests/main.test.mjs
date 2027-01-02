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
    stop_dev_server: { ok: true, stopped: 1 },
    quick_task: { id: 'D-2', run: 14, fast_lane: true },
    assistant_history: { threads: [{ id: 't1', title: 'Main' }], active_thread: 't1', messages: [] },
    open_url: { opened: 'http://127.0.0.1:4173' },
    terminal_run: { id: 2, label: 'Open browser', running: false },
    tweak_item: { run: 12, step: 2 },
    propose_wave: { run: 13 },
    run_log: { run: { id: 10, item: 'D-1', stage: 'build', status: 'waiting_review', agent: 'codex' }, events: [], work_log: 'Step 1 completed', diff_stat: 'index.html | 4 ++' },
    run_diff: { run: { id: 10 }, diff: '+const safe = "<script>x</script>";' },
    approve_review: true,
    set_agent_enabled: true,
    write_machine_config: true,
    agents_status: { antigravity: { installed: true, signed_in: true }, codex: { installed: true, signed_in: true } },
    get_appearance: { preset: 'temple', panel_blur: 14, main_blur: 8, tint: 62, tone: 'warm', active_wallpaper: null, wallpapers: [] },
    check_update: { update_available: false, current: '0.2.0' },
    doctor: { checks: [{ label: 'Git', status: 'ok', detail: '2.45' }], summary: { ok: 1, warn: 0, err: 0 }, home_mb: 1.2 },
    health_scan: { stale_worktrees: ['demo/old-wt'], stale_diagnostics: 2, reclaimable_mb: 4.5, home_mb: 12.0 },
    cleanup_health: { removed_worktrees: 1, removed_files: 2, freed_mb: 4.5 },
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
  assert.ok(calls.some(([, a]) => a.method === 'open_url' && a.params.url.includes('http://127.0.0.1:4173')));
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

test('Settings view renders all sections, System Doctor & Cleanup, and Stalled card', async () => {
  const { node, hooks, calls } = await mountApp();
  await hooks.handleAction({ dataset: { view: 'settings' } });
  const settingsHtml = node('#main').innerHTML;
  assert.match(settingsHtml, /Appearance/);
  assert.match(settingsHtml, /Voice Dictation/);
  assert.match(settingsHtml, /Image Generation/);
  assert.match(settingsHtml, /System Doctor &amp; Backup/);
  assert.match(settingsHtml, /Safety &amp; Guardrails/);
  assert.match(settingsHtml, /Spend &amp; Circuit Breaker/);
  assert.match(settingsHtml, /Notifications/);
  assert.match(settingsHtml, /Updates/);

  await hooks.handleAction({ dataset: { action: 'open-doctor' } });
  assert.match(node('#modal').innerHTML, /Disk &amp; Worktree Cleanup/);
  assert.match(node('#modal').innerHTML, /1 stale worktree\(s\)/);
  await hooks.handleAction({ dataset: { action: 'cleanup-health' } });
  assert.ok(calls.some(([, a]) => a.method === 'cleanup_health'));

  hooks.state.needs.push({
    id: 99,
    project: 'demo',
    kind: 'stalled',
    item: 'D-1',
    payload: { run: 10, stage: 'build', agent: 'codex', idle_seconds: 615, reason: 'No worker activity for 10m 15s' },
  });
  hooks.state.needs.push({
    id: 100,
    project: 'demo',
    kind: 'conflict',
    item: 'D-1',
    payload: { run: 10, branch: 'holt/d-1', target: 'main', files: ['src/app.js'], reason: 'Merge conflict' },
  });
  hooks.state.needs.push({
    id: 101,
    project: 'demo',
    kind: 'circuit_breaker',
    payload: { failures: 3, reason: 'Auto-paused demo' },
  });
  await hooks.handleAction({ dataset: { view: 'next' } });
  assert.match(node('#main').innerHTML, /idle watchdog/);
  assert.match(node('#main').innerHTML, /Keep waiting/);
  assert.match(node('#main').innerHTML, /Rebase &amp; resolve/);
  assert.match(node('#main').innerHTML, /Circuit breaker/);

  await hooks.handleAction({ dataset: { view: 'factory' } });
  assert.match(node('#main').innerHTML, /Getting Started · Launchpad/);
  assert.match(node('#main').innerHTML, /Return loop:/);
});

test('Live preview pane, collapsible in-chat Thinking trace, Quick Edit mode, Unified Chat scope, and Simple/Factory mode work cleanly', async () => {
  const { node, hooks, calls } = await mountApp();

  // Collapsible in-chat Thinking trace appears inside the feature thread (not on the right rail).
  hooks.state.runs[0].status = 'running';
  hooks.state.telemetry.events.unshift({ id: 2, at: '2026-12-15T09:56:00Z', run: 10, kind: 'tool', detail: '[tool:write_file] src/search.js' });
  hooks.render(true);
  assert.match(node('#main').innerHTML, /trace-disclosure/);
  assert.match(node('#main').innerHTML, /Thinking/);
  assert.match(node('#main').innerHTML, /write_file/);
  assert.match(node('#main').innerHTML, /src\/search\.js/);
  assert.doesNotMatch(node('#main').innerHTML, /live-run-card/);

  // Toggle embedded Live Preview split pane + viewport switcher + stop server.
  await hooks.handleAction({ dataset: { action: 'toggle-live-preview' } });
  assert.ok(calls.some(([, a]) => a.method === 'start_dev_server' && a.params.project === 'demo'));
  assert.match(node('#main').innerHTML, /id="live-preview-iframe"/);
  assert.match(node('#main').innerHTML, /http:\/\/127\.0\.0\.1:4173/);
  await hooks.handleAction({ dataset: { action: 'set-preview-viewport', vp: 'mobile' } });
  assert.match(node('#main').innerHTML, /vp-mobile/);
  await hooks.handleAction({ dataset: { action: 'stop-live-preview' } });
  assert.ok(calls.some(([, a]) => a.method === 'stop_dev_server' && a.params.project === 'demo'));
  await hooks.handleAction({ dataset: { action: 'close-live-preview' } });
  assert.doesNotMatch(node('#main').innerHTML, /id="live-preview-iframe"/);

  // Project Copilot Quick Edit mode + 1-click bridge to Command scoped to project.
  hooks.state.selected = '__copilot__';
  await hooks.handleAction({ dataset: { action: 'set-copilot-mode', mode: 'quick' } });
  assert.match(node('#main').innerHTML, /Fast lane · quick checks \+ auto-merge/);
  assert.match(node('#main').innerHTML, /Run Edit/);

  await hooks.handleAction({ dataset: { action: 'open-in-command' } });
  assert.equal(hooks.state.view, 'assistant');
  assert.equal(hooks.state.assistantScope, 'demo');
  assert.match(node('#main').innerHTML, /All Projects/);
  assert.match(node('#main').innerHTML, /data-action="assistant-select-project-group" data-project="demo"/);
  assert.doesNotMatch(node('#main').innerHTML, /data-scope="demo"/);
  assert.match(node('#main').innerHTML, /Direct Edit/);
  assert.match(node('#main').innerHTML, /Preview Design/);
  assert.match(node('#main').innerHTML, /Factory Plan/);

  await hooks.handleAction({ dataset: { action: 'assistant-set-mode', mode: 'preview' } });
  assert.equal(hooks.state.assistantMode, 'preview');
  assert.match(node('#main').innerHTML, /Preview designs/);
  await hooks.handleAction({ dataset: { action: 'assistant-toggle-split' } });
  assert.equal(hooks.state.assistantSplitOpen, true);
  assert.match(node('#main').innerHTML, /Live App/);
  await hooks.handleAction({ dataset: { action: 'assistant-close-split' } });
  assert.equal(hooks.state.assistantSplitOpen, false);

  // Simple vs Factory mode toggle streamlines sidebar cleanly.
  await hooks.handleAction({ dataset: { action: 'set-ui-mode', mode: 'simple' } });
  assert.equal(hooks.state.uiMode, 'simple');
  assert.equal(node('#project-nav-label').hidden, true);
  assert.equal(node('#resource-nav-label').hidden, true);
  assert.match(node('#main-nav').innerHTML, /Workspace/);
  await hooks.handleAction({ dataset: { action: 'set-ui-mode', mode: 'factory' } });
  assert.equal(hooks.state.uiMode, 'factory');
  assert.equal(node('#project-nav-label').hidden, false);
  assert.match(node('#main-nav').innerHTML, /Factory/);

  // Guided 3-step onboarding wizard + 1-click API provider presets + CLI preset connect + backdrop lock + Browse folder picker.
  await hooks.handleAction({ dataset: { action: 'open-onboarding' } });
  assert.match(node('#modal').innerHTML, /Welcome to Holt · Quick Setup/);
  assert.match(node('#modal').innerHTML, /OpenRouter/);
  assert.match(node('#modal').innerHTML, /Ollama \(Local\)/);
  assert.match(node('#modal').innerHTML, /data-action="connect-preset" data-preset="antigravity" data-from-onboard="1"/);
  assert.equal(node('#modal').dataset.lockBackdrop, '1');
  await hooks.handleAction({ dataset: { action: 'connect-preset', preset: 'antigravity', fromOnboard: '1' } });
  assert.ok(calls.some(([, a]) => a.method === 'write_machine_config' && a.params.agents?.antigravity?.enabled === true));
  assert.match(node('#modal').innerHTML, /Welcome to Holt · Quick Setup/);
  await hooks.handleAction({ dataset: { action: 'onboard-step', step: '2' } });
  assert.match(node('#modal').innerHTML, /Habit &amp; Focus Tracker/);
  assert.match(node('#modal').innerHTML, /data-action="pick-folder"/);
  await hooks.handleAction({ dataset: { action: 'onboard-step', step: '3' } });
  assert.match(node('#modal').innerHTML, /Simple Mode/);
  assert.match(node('#modal').innerHTML, /Factory Mode/);
  await hooks.handleAction({ dataset: { action: 'onboard-finish', mode: 'simple' } });
  assert.equal(hooks.state.uiMode, 'simple');
});
