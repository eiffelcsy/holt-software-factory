'use strict';

const invoke = (...args) => window.__TAURI__.core.invoke(...args);
const KEYCHAIN_ERR_RE = /keychain.*(locked|denied|interaction|failed|auth)|seckeychain|user interaction is not allowed|errsecauthfailed|-25293|-25308/i;
let keychainHelpShownAt = 0;
function showKeychainHelpModal(detail) {
  if (typeof document === 'undefined' || !$('#modal')) return;
  showModal('macOS Keychain Unlock Needed', `
    <p style="font-size:12.5px;line-height:1.65;margin-bottom:12px">Holt stores API keys in the macOS Keychain, which reported a lock or permission error.</p>
    <div class="panel pad" style="margin-bottom:14px;font-size:12px;line-height:1.65">
      <strong>How to resolve:</strong>
      <ol style="margin:6px 0 0 18px;padding:0">
        <li>Open <strong>Keychain Access</strong> via Spotlight and make sure the <strong>login</strong> keychain is unlocked.</li>
        <li>If macOS prompts for permission, enter your Mac password and choose <strong>Always Allow</strong>.</li>
        <li>Then retry your action or re-save the key in <strong>Models &rarr; Configure</strong>.</li>
      </ol>
    </div>
    <pre class="mono muted" style="font-size:11px;white-space:pre-wrap;padding:8px;border:1px solid var(--rule);border-radius:4px">${esc(detail)}</pre>
  `, '<button type="button" class="primary small" data-action="close-modal">Got it</button>');
}
const api = async (method, params = {}) => {
  try {
    return await invoke('api', { method, params });
  } catch (err) {
    const msg = String(err?.message || err || '');
    if (KEYCHAIN_ERR_RE.test(msg) && Date.now() - keychainHelpShownAt > 8000) {
      keychainHelpShownAt = Date.now();
      setTimeout(() => showKeychainHelpModal(msg), 0);
    }
    throw err;
  }
};
const $ = s => document.querySelector(s);

const APPEARANCE_KEY = 'holt.appearance.v1';
const DEFAULT_APPEARANCE = { preset: 'temple', customUrl: '', panelBlur: 14, mainBlur: 8, tint: 62, tone: 'warm', activeWallpaper: null, wallpapers: [] };
function fromBackendAppearance(res) {
  if (!res || typeof res !== 'object') return {};
  return {
    preset: res.preset || 'temple',
    panelBlur: Number(res.panel_blur ?? 14),
    mainBlur: Number(res.main_blur ?? 8),
    tint: Number(res.tint ?? 62),
    tone: res.tone === 'cool' ? 'cool' : 'warm',
    activeWallpaper: res.active_wallpaper || null,
    wallpapers: Array.isArray(res.wallpapers) ? res.wallpapers : [],
    ...(res.wallpaper_data_url ? { customUrl: res.wallpaper_data_url } : res.active_wallpaper ? {} : { customUrl: '' }),
  };
}
function loadAppearance() {
  try {
    const raw = typeof localStorage !== 'undefined' ? localStorage.getItem(APPEARANCE_KEY) : null;
    return { ...DEFAULT_APPEARANCE, ...(raw ? JSON.parse(raw) : {}) };
  } catch {
    return { ...DEFAULT_APPEARANCE };
  }
}
function saveAppearance(cfg) {
  try {
    if (typeof localStorage !== 'undefined') localStorage.setItem(APPEARANCE_KEY, JSON.stringify(cfg));
  } catch {}
}
function persistAppearanceToBackend(cfg) {
  return api('save_appearance', {
    preset: cfg.preset,
    panel_blur: Number(cfg.panelBlur ?? 14),
    main_blur: Number(cfg.mainBlur ?? 8),
    tint: Number(cfg.tint ?? 62),
    tone: cfg.tone === 'cool' ? 'cool' : 'warm',
    active_wallpaper: cfg.activeWallpaper || '',
  }).catch(() => null);
}
async function hydrateAppearanceFromBackend() {
  try {
    const res = await api('get_appearance', {});
    if (res && res.preset) {
      const merged = { ...loadAppearance(), ...fromBackendAppearance(res) };
      saveAppearance(merged);
      applyAppearance(merged);
      if (state.view === 'settings') render(true);
    }
  } catch {}
}
function getAppearanceLabel() {
  const ap = loadAppearance();
  const names = { temple: 'Greek Temple', stone: 'Aged Stone', umber: 'Dark Umber', solid: 'Solid Dark', custom: 'Custom image' };
  const toneLabel = ap.tone === 'cool' ? ' · Cool' : '';
  return `${names[ap.preset] || 'Greek Temple'}${toneLabel} · ${ap.panelBlur}px`;
}
const IS_POPOVER = typeof location !== 'undefined' && typeof URLSearchParams !== 'undefined'
  && new URLSearchParams(location.search || '').get('popover') === '1';
const escCssUrl = (u) => String(u || '').replace(/\\/g, '\\\\').replace(/"/g, '\\"').replace(/[\r\n]/g, '');
function applyAppearance(cfg = loadAppearance()) {
  if (typeof document === 'undefined' || !document.body || !document.documentElement) return;
  const root = document.documentElement;
  document.body.classList.toggle('tone-cool', cfg.tone === 'cool');
  if (cfg.preset === 'solid') {
    document.body.classList.remove('has-wallpaper');
    root.style.removeProperty('--holt-wallpaper');
    return;
  }
  const map = {
    temple: 'url(assets/temple-bg.jpg)',
    stone: 'linear-gradient(160deg,#1b1713 0%,#2b241d 55%,#16120e 100%)',
    umber: 'linear-gradient(160deg,#18100b 0%,#2f1f14 55%,#130d09 100%)',
    custom: cfg.customUrl ? `url("${escCssUrl(cfg.customUrl)}")` : 'url(assets/temple-bg.jpg)',
  };
  document.body.classList.add('has-wallpaper');
  root.style.setProperty('--holt-wallpaper', map[cfg.preset] || map.temple);
  root.style.setProperty('--glass-blur', `${Number(cfg.panelBlur ?? 14)}px`);
  root.style.setProperty('--main-blur', `${Number(cfg.mainBlur ?? 8)}px`);
  root.style.setProperty('--glass-alpha', `${Math.max(0.2, Math.min(0.92, Number(cfg.tint ?? 62) / 100)).toFixed(2)}`);
}

const icons = {
  factory: '<rect x="3" y="3" width="6" height="6"/><rect x="15" y="3" width="6" height="6"/><rect x="3" y="15" width="6" height="6"/><rect x="15" y="15" width="6" height="6"/><path d="M9 6h6M6 9v6m12-6v6M9 18h6"/>',
  next: '<path d="m12 3 9 9-9 9-9-9 9-9Z"/><path d="M8 12h8m-3-3 3 3-3 3"/>',
  runs: '<path d="M3 15h4l3-10 4 15 3-9h4"/>',
  usage: '<path d="M12 3a9 9 0 1 0 9 9h-9V3Z"/><path d="M16 3.8a9 9 0 0 1 4.2 4.2H16V3.8Z"/>',
  direction: '<path d="m21 3-6 18-4-8-8-4 18-6Z"/><path d="m11 13 5-5"/>',
  workflow: '<circle cx="5" cy="5" r="2"/><circle cx="19" cy="19" r="2"/><rect x="3" y="16" width="4" height="4"/><path d="M7 5h8a4 4 0 0 1 4 4v8M5 7v9"/>',
  models: '<path d="m12 3 9 5-9 5-9-5 9-5ZM3 12l9 5 9-5M3 16l9 5 9-5"/>',
  route: '<circle cx="4" cy="12" r="2"/><circle cx="20" cy="5" r="2"/><circle cx="20" cy="19" r="2"/><path d="M6 12h4c4 0 2-7 8-7m-8 7c4 0 2 7 8 7"/>',
  settings: '<path d="M4 7h16M4 17h16"/><circle cx="8" cy="7" r="3" fill="var(--base)"/><circle cx="16" cy="17" r="3" fill="var(--base)"/>',
  pause: '<path d="M8 5v14M16 5v14"/>',
  play: '<path d="m8 5 11 7-11 7V5Z"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  arrow: '<path d="M5 12h14m-6-6 6 6-6 6"/>',
  check: '<path d="m5 12 4 4L19 6"/>',
  code: '<path d="m8 6-6 6 6 6m8-12 6 6-6 6m-3-14-2 16"/>',
  branch: '<circle cx="6" cy="5" r="2"/><circle cx="6" cy="19" r="2"/><circle cx="18" cy="5" r="2"/><path d="M6 7v10m0-5c0-4 12 2 12-5"/>',
  help: '<circle cx="12" cy="12" r="9"/><path d="M9 9a3 3 0 1 1 4 3c-1 .4-1 1-1 2m0 3h.01"/>',
  menu: '<path d="M4 6h16M4 12h16M4 18h16"/>',
  file: '<path d="M14 3H5v18h14V8l-5-5Zm0 0v5h5M8 12h8M8 16h6"/>',
  shield: '<path d="m12 3 8 3v6c0 5-8 9-8 9s-8-4-8-9V6l8-3Z"/><path d="m8 12 3 3 5-6"/>',
  clock: '<circle cx="12" cy="12" r="9"/><path d="M12 7v6l4 2"/>',
  external: '<path d="M14 3h7v7m0-7L10 14M10 4H4v16h16v-6"/>',
  spark: '<path d="m12 2 3 7 7 3-7 3-3 7-3-7-7-3 7-3 3-7Z"/>',
  close: '<path d="m6 6 12 12M18 6 6 18"/>',
  refresh: '<path d="M21 12a9 9 0 1 1-2.6-6.4M21 3v6h-6"/>',
};
const mark = '<svg class="holt-mark" viewBox="0 0 32 32" fill="none" aria-hidden="true"><path d="M6 5v22m20-22v22M6 16h20M11 5v8m10 6v8" stroke="currentColor" stroke-width="2"/></svg>';

function icon(n) {
  return n === 'holt' ? mark : `<svg class="ic" viewBox="0 0 24 24" aria-hidden="true">${icons[n] || icons.spark}</svg>`;
}
function hydrate(root = document) {
  (root?.querySelectorAll ? root : document).querySelectorAll('[data-icon]').forEach(e => { e.innerHTML = icon(e.dataset.icon); });
}
function esc(t) {
  return String(t ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
}
function fmtNum(n) {
  const v = Number(n || 0);
  if (v >= 1_000_000) return `${(v / 1_000_000).toFixed(2)}M`;
  if (v >= 1_000) return `${(v / 1_000).toFixed(1)}k`;
  return String(Math.round(v));
}
function fmtTime(iso) {
  if (!iso) return '—';
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return String(iso).slice(0, 16);
  return d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
}
function parseIsoMs(ts) {
  if (!ts) return NaN;
  const norm = String(ts).replace(/(\.\d{3})\d+(Z|[+-]\d{2}:\d{2})$/, '$1$2');
  return Date.parse(norm);
}
function fmtDur(start, end) {
  if (!start) return '—';
  const s = parseIsoMs(start);
  const e = end ? parseIsoMs(end) : Date.now();
  if (Number.isNaN(s) || Number.isNaN(e) || e < s) return '—';
  const sec = Math.round((e - s) / 1000);
  if (sec < 60) return `${sec}s`;
  const min = Math.floor(sec / 60);
  return `${min}m ${sec % 60}s`;
}
function tag(t, c = '') {
  return `<span class="tag ${c}">${c === 'blue' ? '<span class="dot"></span>' : ''}${esc(t)}</span>`;
}
function toggle(label, on, setting) {
  return `<button type="button" role="switch" aria-label="${esc(label)}" aria-checked="${Boolean(on)}" class="switch" data-wf-toggle="${esc(setting)}"></button>`;
}

const PRESETS = [
  { name: 'codex', label: 'Codex', detail: 'OpenAI Codex CLI · subscription', adapter: 'holt-agent-codex', account: 'codex-subscription' },
  { name: 'antigravity', label: 'Antigravity', detail: 'Antigravity CLI (agy) · subscription', adapter: 'holt-agent-antigravity', account: 'antigravity-subscription' },
  { name: 'claude', label: 'Claude', detail: 'Claude Code CLI · subscription', adapter: 'holt-agent-claude', account: 'claude-subscription' },
  { name: 'gemini', label: 'Gemini', detail: 'Gemini CLI · subscription', adapter: 'holt-agent-gemini', account: 'gemini-subscription' },
];

const API_PRESETS = [
  { id: 'openrouter', label: 'OpenRouter', url: 'https://openrouter.ai/api/v1', hint: '100+ models, 1 key' },
  { id: 'openai', label: 'OpenAI', url: 'https://api.openai.com/v1', hint: 'GPT-5 / o3 / Codex' },
  { id: 'deepseek', label: 'DeepSeek', url: 'https://api.deepseek.com/v1', hint: 'Fast, low-cost builder' },
  { id: 'gemini-api', label: 'Gemini API', url: 'https://generativelanguage.googleapis.com/v1beta/openai', hint: 'Google AI Studio key' },
  { id: 'moonshot', label: 'Moonshot / Kimi', url: 'https://api.moonshot.cn/v1', hint: 'Kimi K2 & long context' },
  { id: 'groq', label: 'Groq', url: 'https://api.groq.com/openai/v1', hint: 'Ultra-fast inference' },
  { id: 'ollama', label: 'Ollama (Local)', url: 'http://localhost:11434/v1', hint: 'Free · no key needed', local: true },
  { id: 'lmstudio', label: 'LM Studio', url: 'http://localhost:1234/v1', hint: 'Local server · no key', local: true },
];

const STARTER_TEMPLATES = [
  {
    name: 'habit-pulse',
    label: 'Habit & Focus Tracker',
    pitch: 'Build a clean local-first daily habit tracker and Pomodoro focus timer with streak stats, keyboard shortcuts, and JSON export.',
  },
  {
    name: 'pocket-ledger',
    label: 'Personal Finance Ledger',
    pitch: 'Build a fast local expense & cashflow tracker with instant search, category breakdown charts, recurring bills, and CSV export.',
  },
  {
    name: 'api-workbench',
    label: 'REST API Workbench',
    pitch: 'Build a sleek lightweight HTTP request tester with saved collections, environment variables, formatted JSON responses, and history.',
  },
];

let activeHsClose = null;
let activeVoiceSession = null;
const VIEW_ORDER = ['assistant', 'factory', 'next', 'runs', 'usage', 'direction', 'workflow', 'models', 'routing', 'settings'];

const state = {
  view: 'factory',
  assistantMessages: [],
  assistantThreads: [],
  assistantThreadId: '',
  assistantScope: '',
  assistantMode: 'direct',
  assistantSplitOpen: false,
  assistantSplitTab: 'live',
  activeDesignPreview: null,
  assistantRefiningOption: null,
  kickoffPreviews: {},
  assistantModel: '',
  assistantSending: false,
  assistantLoaded: false,
  tab: 'live',
  inspect: 'overview',
  selected: '',
  composerMode: 'tweak',
  project: '',
  projects: [],
  items: [],
  itemDetails: {},
  runs: [],
  needs: [],
  pending: 0,
  usage: [],
  config: { agents: {}, accounts: {}, limits: { max_parallel_runs: 2 } },
  telemetry: {},
  routes: {},
  answers: [],
  agentStatuses: {},
  online: false,
  period: 7,
  left: false,
  usageAccount: '',
  routingStage: 'build',
  reviewDiff: null,
  reviewComments: {},
  reviewNote: '',
  directionDraft: null,
  workflowDraft: null,
  composerDraft: '',
  composerAttachments: [],
  copilotDraft: '',
  copilotAttachments: [],
  copilotFast: false,
  copilotMode: 'copilot',
  copilotModel: (typeof localStorage !== 'undefined' && localStorage.getItem('holt.copilotModel')) || 'auto',
  uiMode: (typeof localStorage !== 'undefined' && localStorage.getItem('holt.uiMode')) || 'simple',
  previewOpen: false,
  previewUrl: '',
  previewViewport: 'desktop',
  previewRev: 0,
  previewLoading: false,
  _lastMergedSig: '',
  seenReplyRuns: new Set(),
  seenTraceIds: new Set(),
  traceRevealPos: new Map(),
  traceSeededRuns: new Set(),
  initialAnswersLoaded: false,
  cmdPaletteQuery: '',
  memoryDraft: null,
  globalMemoryDraft: null,
  updateChecked: false,
  updateInfo: null,
  updatingApp: false,
  updateProgressText: '',
  dismissedPhaseBanner: {},
  seenPhaseCompleteIds: new Set(),
  phaseEventsSeeded: false,
  onboardingPrompted: false,
  sidePreview: {},
  railOpen: true,
  inspectorOpen: true,
  termOpen: false,
  drawerTab: 'live',
  drawerRunId: null,
  termProcId: null,
  termDraft: '',
  kickoffDrafts: {},
  approvedIds: new Set(),
  liveModal: null,
};

let toastTimer = null;
let liveFeedTimer = null;
let refreshing = false;

function toast(msg) {
  const el = $('#toast');
  if (!el) return;
  el.textContent = String(msg);
  el.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => { el.hidden = true; }, 4500);
}
function showError(err) {
  const msg = String(err?.message || err);
  const modalErr = $('#modal-error');
  if ($('#modal')?.open && modalErr) {
    modalErr.textContent = msg;
    modalErr.hidden = false;
    return;
  }
  const el = $('#error');
  if (!el) return;
  el.textContent = msg;
  el.hidden = false;
}
function clearError() {
  const el = $('#error');
  if (el) el.hidden = true;
}

const currentProject = () => state.projects.find(p => p.name === state.project);
const isPaused = () => Boolean(currentProject()?.paused);
const projectRuns = () => state.runs.filter(r => r.project === state.project);
const projectNeeds = () => state.needs.filter(n => n.project === state.project);
const activeRunStatus = s => ['running', 'starting', 'checking', 'queued'].includes(s);

function itemVersion(f) {
  const tweaks = (f?.steps || []).filter(s => /^\[v\d+\]|^Tweak:/i.test(s.title || '')).length;
  return 1 + tweaks;
}

function itemStage(item) {
  if (!item) return 'idea';
  const runs = projectRuns().filter(r => r.item === item.id);
  if (runs.some(r => r.stage === 'review' && activeRunStatus(r.status))) return 'reviewing';
  if (runs.some(r => r.status === 'waiting_review')) return 'ready';
  if (runs.some(r => r.stage === 'build' && activeRunStatus(r.status))) return 'building';
  if (['parked', 'rejected', 'dropped'].includes(item.status)) return 'parked';
  if (item.status === 'shipped') return 'shipped';
  if (item.status === 'built') return 'ready';
  if (item.status === 'building') return 'building';
  if (item.status === 'planned') return 'planned';
  return 'idea';
}
function stageLabel(s) {
  return { idea: 'Proposed', planned: 'Planned', building: 'Building', reviewing: 'Focused review', ready: 'Ready to try', shipped: 'Shipped', parked: 'Dropped' }[s] || s;
}
function selectedItem() {
  return state.items.find(i => i.id === state.selected)
    || state.items.find(i => ['building', 'reviewing', 'ready'].includes(itemStage(i)))
    || state.items[0]
    || null;
}
function routeModel(stage) {
  const r = state.routes?.[stage];
  if (Array.isArray(r) && r.length) {
    const valid = enabledAgents();
    const match = r.find(w => valid.includes(w));
    if (match) return match;
    if (valid.length) return valid[0];
    return r[0];
  }
  if (r && typeof r === 'object' && r.vendor) return 'Different from builder';
  return enabledAgents()[0] || 'Not configured';
}
function modelDisplayName(worker) {
  const s = String(worker || '');
  const idx = s.indexOf(':');
  return idx >= 0 ? s.slice(idx + 1) : s;
}
function isModelHiddenFromCodingStages(agentName, modelId = '') {
  const a = state.config?.agents?.[agentName];
  if (!a) return false;
  if (modelId) {
    const ovr = a.model_overrides?.[modelId];
    if (ovr && typeof ovr.hide_from_stages === 'boolean') return ovr.hide_from_stages;
    // Smart default: models actively assigned to Image Generation or Voice Dictation APIs
    // are hidden from coding stages unless the user explicitly enables them.
    const ig = state.config?.image_gen;
    if (ig?.provider === 'api' && ig.agent === agentName && ig.model === modelId) return true;
    const vc = state.config?.voice;
    if (vc?.enabled && vc.agent === agentName && vc.model === modelId) return true;
  }
  return a.hide_from_stages === true;
}
function allConnectedModelEntries() {
  const out = [];
  for (const [name, a] of Object.entries(state.config?.agents || {})) {
    if (a.enabled === false) continue;
    if (Array.isArray(a.models) && a.models.length > 0) {
      for (const m of a.models) {
        const trimmed = String(m || '').trim();
        if (trimmed) {
          out.push({
            id: `${name}:${trimmed}`,
            agent: name,
            model: trimmed,
            hidden: isModelHiddenFromCodingStages(name, trimmed),
          });
        }
      }
    } else {
      out.push({
        id: name,
        agent: name,
        model: '',
        hidden: isModelHiddenFromCodingStages(name, ''),
      });
    }
  }
  return out;
}
function enabledAgents() {
  return allConnectedModelEntries().filter(x => !x.hidden).map(x => x.id);
}

async function ensureItemDetail(id) {
  if (!id || !state.project) return;
  try {
    const [itemData, uiItem] = await Promise.all([
      api('item', { project: state.project, id }),
      api('ui_item', { project: state.project, id }),
    ]);
    state.itemDetails[id] = { ...itemData, ...uiItem };
  } catch (_) {
    // Non-fatal; item card still renders from state.items
  }
}

function resetProjectScopedState() {
  state.selected = '';
  state.directionDraft = null;
  state.workflowDraft = null;
  state.memoryDraft = null;
  state.composerDraft = '';
  state.composerAttachments = [];
  state.copilotDraft = '';
  state.copilotAttachments = [];
  state.drawerRunId = null;
  state.termProcId = null;
  state.initialAnswersLoaded = false;
  state.seenReplyRuns = new Set();
  state.seenTraceIds = new Set();
  state.traceRevealPos = new Map();
  state.traceSeededRuns = new Set();
  state.items = [];
  state.itemDetails = {};
  state.telemetry = {};
  state.routes = {};
  state.answers = [];
  state.kickoffDrafts = {};
  state.previewUrl = '';
  state.previewLoading = false;
  state._lastMergedSig = '';
  state._lastMainHtml = '';
}

let refreshQueued = false;
let refreshForceQueued = false;

async function refresh(doRender = true, forceRender = false) {
  if (refreshing) {
    if (doRender) refreshQueued = true;
    if (forceRender) refreshForceQueued = true;
    return;
  }
  refreshing = true;
  try {
    const wasOnline = state.online;
    const status = await api('status');
    state.online = true;
    clearError();
    state.projects = status.projects || [];
    if (!state.projects.some(p => p.name === state.project)) {
      const nextProj = state.projects[0]?.name || '';
      if (nextProj !== state.project) {
        state.project = nextProj;
        resetProjectScopedState();
      }
    }
    const rev = typeof status.revision === 'number' ? status.revision : null;
    const hasRunningProcs = (state.telemetry?.running_processes_count || 0) > 0;
    const missingUsageTelemetry = state.view === 'usage' && !(state.telemetry?.accounts?.length);
    const unchanged = !forceRender
      && wasOnline
      && rev !== null
      && rev === state._lastRevision
      && state.project === state._lastProject
      && !hasRunningProcs
      && !missingUsageTelemetry;
    if (unchanged) {
      if ($('#updated')) $('#updated').textContent = `UPDATED ${new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}`;
      return;
    }
    state._lastRevision = rev;
    state._lastProject = state.project;
    if (IS_POPOVER) {
      const [runs, needs] = await Promise.all([api('runs'), api('needs_you')]);
      state.runs = runs || [];
      state.needs = needs || [];
      return;
    }
    const nowMs = Date.now();
    const needSlowConfig = forceRender
      || !state._lastSlowFetch
      || (nowMs - state._lastSlowFetch) > 10000
      || ['models', 'routing', 'settings', 'assistant'].includes(state.view);
    const needUsage = forceRender
      || !state._lastUsageFetch
      || (nowMs - state._lastUsageFetch) > 15000
      || state.view === 'usage';
    const [runs, needs, pending, usage, config] = await Promise.all([
      api('runs'),
      api('needs_you'),
      api('pending_needs'),
      needUsage ? api('usage') : Promise.resolve(state.usage),
      needSlowConfig ? api('machine_config') : Promise.resolve(state.config),
    ]);
    if (needSlowConfig) state._lastSlowFetch = nowMs;
    if (needUsage) state._lastUsageFetch = nowMs;
    state.runs = runs || [];
    state.needs = needs || [];
    state.usage = usage || [];
    state.pending = Number(pending || 0);
    state.config = config || { agents: {}, accounts: {}, limits: { max_parallel_runs: 8 } };
    if (state.project) {
      const mergedSig = state.runs
        .filter(r => r.project === state.project && r.stage === 'build' && r.status === 'merged')
        .map(r => r.id)
        .join(',');
      if (state._lastMergedSig && mergedSig !== state._lastMergedSig && state.previewOpen) {
        state.previewRev += 1;
        toast('Build merged — live preview refreshed.');
      }
      state._lastMergedSig = mergedSig;
    }
    if (!state.updateChecked) {
      state.updateChecked = true;
      api('check_update', {}).then(res => {
        if (res) {
          state.updateInfo = res;
          renderNav();
          if (state.view === 'settings') render(true);
        }
      }).catch(() => {});
    }
    const enabledModelsCount = Object.values(state.config?.agents || {}).filter(a => a?.enabled).length;
    if (!state.onboardingPrompted && enabledModelsCount === 0 && typeof document !== 'undefined' && !$('#modal')?.open && typeof localStorage !== 'undefined' && !localStorage.getItem('holt.onboarded')) {
      state.onboardingPrompted = true;
      localStorage.setItem('holt.onboarded', '1');
      setTimeout(() => showOnboardingModal(), 50);
    }
    const targetProject = state.project;
    if (targetProject) {
      const [items, telemetry, routes, answers] = await Promise.all([
        api('items', { project: targetProject }),
        api('ui_snapshot', { project: targetProject }),
        needSlowConfig || !Object.keys(state.routes || {}).length ? api('route_snapshot', { project: targetProject }) : Promise.resolve(state.routes),
        api('answers', { project: targetProject }),
      ]);
      // Discard stale fetch if the user switched projects mid-request.
      if (state.project !== targetProject) {
        refreshQueued = true;
        refreshForceQueued = true;
        return;
      }
      state.items = (items || []).slice().sort(compareItemId);
      state.telemetry = telemetry || {};
      state.routes = routes || {};
      state.answers = answers || [];
      const phaseEvs = (state.telemetry?.events || []).filter(ev => ev.kind === 'phase_complete');
      if (!state.phaseEventsSeeded) {
        for (const ev of phaseEvs) {
          if (ev.id != null) state.seenPhaseCompleteIds.add(ev.id);
        }
        state.phaseEventsSeeded = true;
      } else {
        for (const ev of phaseEvs) {
          if (ev.id != null && !state.seenPhaseCompleteIds.has(ev.id)) {
            state.seenPhaseCompleteIds.add(ev.id);
            toast(`🎉 Phase complete! ${ev.detail || 'All features are built and shipped.'}`);
          }
        }
      }
      if (!state.initialAnswersLoaded) {
        for (const a of state.answers) {
          if (!['queued', 'starting', 'running', 'checking'].includes(a.status)) {
            state.seenReplyRuns.add(a.run);
          }
        }
        state.initialAnswersLoaded = true;
      }
      if (state.selected !== '__copilot__') {
        const cur = selectedItem();
        if (cur) {
          state.selected = cur.id;
          const detailKey = `${targetProject}:${cur.id}:${rev ?? ''}`;
          if (forceRender || state._lastDetailKey !== detailKey) {
            state._lastDetailKey = detailKey;
            await ensureItemDetail(cur.id);
          }
        }
      }
    } else {
      const telemetry = await api('ui_snapshot', { project: '' }).catch(() => ({}));
      state.items = [];
      state.telemetry = telemetry || {};
      state.routes = {};
      state.answers = [];
    }
    if ($('#updated')) $('#updated').textContent = `UPDATED ${new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}`;
  } catch (e) {
    state.online = false;
    state._lastRevision = null;
    showError(e);
  } finally {
    refreshing = false;
    if (doRender) render(forceRender);
    if (refreshQueued) {
      const nextForce = refreshForceQueued;
      refreshQueued = false;
      refreshForceQueued = false;
      refresh(true, nextForce);
    }
  }
}

function pendingApprovalIdeas() {
  const runs = projectRuns();
  return state.items.filter(i =>
    ['idea', 'considering'].includes(i.status)
    && !state.approvedIds.has(i.id)
    && !runs.some(r => r.item === i.id && ['plan', 'build'].includes(r.stage) && r.status !== 'cancelled')
  );
}

function renderNav() {
  const activeWorkers = state.runs.filter(r => ['running', 'starting', 'checking'].includes(r.status)).length;
  const needCount = projectNeeds().length + pendingApprovalIdeas().length;
  const simple = state.uiMode === 'simple';
  const sections = simple
    ? [
        ['main-nav', [
          ['factory', 'Workspace', 'factory', ''],
          ...(needCount > 0 ? [['next', 'Next', 'next', `<span class="navcount amber">${needCount}</span>`]] : []),
          ['usage', 'Usage', 'usage', ''],
          ['models', 'Models', 'models', ''],
          ['settings', 'Settings', 'settings', state.updateInfo?.update_available ? '<span class="navcount amber">1</span>' : ''],
        ]],
        ['project-nav', []],
        ['resource-nav', []],
      ]
    : [
        ['main-nav', [
          ['factory', 'Factory', 'factory', ''],
          ['next', 'Next', 'next', needCount ? `<span class="navcount amber">${needCount}</span>` : ''],
          ['runs', 'Runs', 'runs', `<span class="navcount ${activeWorkers ? 'blue' : ''}">${isPaused() ? '—' : activeWorkers}</span>`],
          ['usage', 'Usage', 'usage', ''],
        ]],
        ['project-nav', [
          ['direction', 'Direction', 'direction', ''],
          ['workflow', 'Workflow', 'workflow', ''],
        ]],
        ['resource-nav', [
          ['models', 'Models', 'models', ''],
          ['routing', 'Routing', 'route', ''],
          ['settings', 'Settings', 'settings', state.updateInfo?.update_available ? '<span class="navcount amber">1</span>' : ''],
        ]],
      ];
  for (const [id, entries] of sections) {
    const el = $('#' + id);
    if (!el) continue;
    el.hidden = entries.length === 0;
    el.innerHTML = entries.map(([v, label, ic, badge]) =>
      `<button type="button" class="navbtn ${state.view === v ? 'active' : ''}" data-view="${v}" ${state.view === v ? 'aria-current="page"' : ''}>${icon(ic)}${label}${badge}</button>`
    ).join('');
  }
  if ($('#project-nav-label')) $('#project-nav-label').hidden = simple;
  if ($('#resource-nav-label')) $('#resource-nav-label').hidden = simple;
  const cmdBtn = $('#command-launch-btn');
  if (cmdBtn) {
    cmdBtn.classList?.toggle?.('active', state.view === 'assistant');
    if (state.view === 'assistant') cmdBtn.setAttribute?.('aria-current', 'page');
    else cmdBtn.removeAttribute?.('aria-current');
  }
  const seg = $('#ui-mode-seg');
  if (seg && seg.querySelectorAll) {
    seg.querySelectorAll('button[data-mode]').forEach(btn => {
      btn.classList.toggle('active', btn.dataset.mode === (simple ? 'simple' : 'factory'));
    });
  }
  const proj = currentProject();
  if ($('#project-name')) $('#project-name').textContent = proj ? proj.name : 'No project';
  if ($('#project-sub')) $('#project-sub').textContent = proj ? (proj.paused ? 'Paused · click to switch' : 'Running · click to switch') : 'Add a Git repository';
  if ($('#project-icon')) $('#project-icon').textContent = proj ? `${proj.name.slice(0, 1).toLowerCase()}.` : '+';
  if ($('#top-project')) $('#top-project').textContent = proj ? proj.name : 'Holt';
  const titles = { assistant: 'Chat', factory: 'Factory', next: 'Next', runs: 'Runs', usage: 'Usage', direction: 'Direction', workflow: 'Workflow', models: 'Models', routing: 'Routing', settings: 'Settings' };
  if ($('#breadcrumb')) $('#breadcrumb').textContent = titles[state.view] || 'Holt';
  const st = $('#project-state');
  if (st) {
    st.textContent = !state.online ? 'OFFLINE' : !proj ? 'SETUP' : proj.paused ? 'PAUSED' : 'RUNNING';
    st.className = `preview-tag ${!state.online ? '' : proj?.paused ? 'paused' : 'live'}`;
  }
  document.documentElement.classList.toggle('paused', isPaused() || !state.online);
  if ($('#machine-state')) $('#machine-state').textContent = !state.online ? 'Foreman offline' : isPaused() ? 'Factory paused' : 'Factory running';
  const dot = $('#connection .dot');
  if (dot) dot.className = `dot ${!state.online ? 'red' : isPaused() ? 'amber' : 'blue'}`;
  const maxW = state.config?.limits?.max_parallel_runs || 2;
  if ($('#machine-sub')) $('#machine-sub').textContent = !state.online ? 'Start foreman to connect' : `${activeWorkers} / ${maxW} workers · on your Mac`;
  const pb = $('#pause-btn');
  if (pb) {
    pb.innerHTML = icon(isPaused() ? 'play' : 'pause');
    pb.setAttribute('aria-label', isPaused() ? 'Resume factory' : 'Pause factory');
  }
  if ($('#new-idea')) $('#new-idea').disabled = !state.online || !state.project;
  if ($('#top-branch')) $('#top-branch').textContent = state.telemetry?.git_info?.branch || 'main';
  const gitEl = $('#git-controls');
  if (gitEl) gitEl.innerHTML = '';
  renderTerminalDrawer();
}

function pageHead(title, desc, right = '') {
  return `<div class="page-head"><div><h1>${title}</h1><p>${desc}</p></div><div class="flex">${right}</div></div>`;
}

function directionSummary() {
  const raw = String(state.telemetry?.direction || '').trim();
  if (!raw) return 'No direction written yet. Set the brief so Holt knows what matters.';
  const lines = raw.split('\n').map(l => l.trim()).filter(l => l && !l.startsWith('#'));
  const text = lines.join(' ');
  return text.length > 140 ? `${text.slice(0, 137)}…` : text;
}

function compareItemId(a, b) {
  const pa = String(a?.id || '').match(/^([A-Za-z]+)-?(\d+)$/);
  const pb = String(b?.id || '').match(/^([A-Za-z]+)-?(\d+)$/);
  if (pa && pb) {
    if (pa[1] !== pb[1]) return pa[1].localeCompare(pb[1]);
    return Number(pa[2]) - Number(pb[2]);
  }
  return String(a?.id || '').localeCompare(String(b?.id || ''), undefined, { numeric: true });
}

function renderTerminalDrawer() {
  const el = $('#terminal-drawer');
  if (!el) return;
  if (!state.project) {
    el.innerHTML = '';
    el.hidden = true;
    return;
  }
  el.hidden = false;
  const procs = state.telemetry?.processes || [];
  const runningCount = Number(state.telemetry?.running_processes_count || procs.filter(p => p.running).length || 0);
  const activeServer = procs.find(p => p.running && p.url);
  const selected = procs.find(p => p.id === state.termProcId) || procs[0] || null;
  if (selected && state.termProcId !== selected.id) state.termProcId = selected.id;
  // Don't clobber the terminal input while the user is typing in it during background polls.
  const typingInTerm = document.activeElement?.id === 'term-cmd-input';
  if (typingInTerm && state.termOpen) {
    const outEl = $('#term-output-pre');
    if (outEl && selected) outEl.textContent = selected.output || (selected.running ? 'Running…' : 'No output.');
    return;
  }
  el.innerHTML = `
    <div class="term-bar">
      <button type="button" class="textbtn term-title" data-action="toggle-term" title="Toggle Terminal drawer (⌘J)">
        ${icon('code')} Terminal
        ${runningCount > 0 ? `<span class="tag green live"><span class="dot"></span>${runningCount}</span>` : ''}
        <span class="muted" style="font-size:10px">${state.termOpen ? '▾' : '▴'}</span>
      </button>
      ${activeServer ? `<span class="inline mono muted" style="font-size:11px"><span class="dot green live"></span>${esc(activeServer.url)}</span>` : ''}
      <span class="spacer"></span>
      ${activeServer
        ? `<button type="button" class="small subtle" data-action="open-external-url" data-url="${esc(activeServer.url)}" title="Open dev server">${icon('external')} Open</button><button type="button" class="small danger" data-action="stop-term-proc" data-id="${activeServer.id}" title="Stop dev server">Stop</button>`
        : `<button type="button" class="small subtle" data-action="start-dev-server" title="Start dev server">${icon('play')} Start dev server</button>`}
      <button type="button" class="small subtle" data-action="open-deploy" title="One-click deploy & cloud databases (Cloudflare, Vercel, Supabase, Neon, Postgres)">${icon('external')} Deploy</button>
    </div>
    ${state.termOpen ? `<div class="term-body">
      ${procs.length ? `<div class="term-procs">${procs.slice(0, 8).map(p => `
        <button type="button" class="term-proc-tab ${selected?.id === p.id ? 'active' : ''}" data-action="select-term-proc" data-id="${p.id}">
          <span class="dot ${p.running ? 'green' : p.exit_code === 0 ? 'blue' : 'red'}"></span>
          <span>${esc(p.label || p.command.slice(0, 24))}</span>
          ${p.running ? '<span class="green">live</span>' : `<span class="muted">exit ${p.exit_code ?? 0}</span>`}
        </button>`).join('')}
        ${selected?.running ? `<button type="button" class="small danger" style="margin-left:auto" data-action="stop-term-proc" data-id="${selected.id}">Stop #${selected.id}</button>` : ''}
        ${procs.some(p => !p.running) ? `<button type="button" class="small ghost" ${selected?.running ? '' : 'style="margin-left:auto"'} data-action="clear-term-finished">Clear finished</button>` : ''}
      </div>` : ''}
      <pre id="term-output-pre" class="term-out">${esc(selected ? (selected.output || (selected.running ? `Running: $ ${selected.command}\n` : `$ ${selected.command}\n(exit ${selected.exit_code ?? 0})`)) : 'Run any command in this project (e.g. npm test, npm run dev, git status).')}</pre>
      <form id="terminal-form" class="term-form">
        <span class="mono muted">$</span>
        <input id="term-cmd-input" type="text" name="command" value="${esc(state.termDraft)}" placeholder="Run a command in ${esc(state.project)}…" autocomplete="off">
        <label class="inline mono muted" style="font-size:10px;cursor:pointer"><input type="checkbox" name="background" style="width:auto"> bg</label>
        <button type="submit" class="small primary">Run</button>
      </form>
    </div>` : ''}`;
}

function launchpadSteps() {
  const hasModel = Object.values(state.config?.agents || {}).some(a => a?.enabled);
  const hasProject = (state.projects || []).length > 0;
  const hasApprovedDir = hasProject && !projectNeeds().some(n => n.kind === 'direction');
  const hasShipped = (state.runs || []).some(r => r.stage === 'build' && r.status === 'merged');
  const hasPreview = typeof localStorage !== 'undefined' && localStorage.getItem('holt.previewed') === '1';
  const hasReturnLoop = Boolean(
    state.config?.limits?.daily_spend_cap_usd
    || (state.runs || []).some(r => r.stage === 'research')
    || (typeof localStorage !== 'undefined' && localStorage.getItem('holt.returnLoop') === '1')
  );
  return [
    { id: 'model', done: hasModel, title: 'Connect a Brain or Workhorse model', hint: 'Sign in with Codex / Antigravity / Claude CLI or add an OpenAI-compatible API endpoint.', cta: 'Open Models', attr: 'data-view="models"' },
    { id: 'project', done: hasProject, title: 'Create or link your first project', hint: 'Holt isolates every feature in its own Git worktree so your main branch stays spotless.', cta: 'New project', attr: 'data-action="add-project-modal"' },
    { id: 'direction', done: hasApprovedDir, title: 'Approve Direction & Blueprint', hint: 'Lock in the architecture and UI spec before parallel builders start shipping.', cta: 'Review Direction', attr: 'data-view="direction"' },
    { id: 'ship', done: hasShipped, title: 'Ship your first verified feature', hint: 'Approve an idea or run a step — Holt builds, runs checks, and merges cleanly.', cta: 'Open Next', attr: 'data-view="next"' },
    { id: 'preview', done: hasPreview, title: 'Preview your live app in browser', hint: 'Click Try in browser on any feature (includes built-in static server fallback).', cta: 'Start preview', attr: 'data-action="start-dev-server"' },
    { id: 'return', done: hasReturnLoop, title: 'Arm your Return Loop (Next Wave + Guardrails)', hint: 'Trigger the 4-lens critic or set a daily USD cap so Holt keeps proposing improvements while you’re away.', cta: 'Propose next wave', attr: hasProject ? 'data-action="propose-wave"' : 'data-action="configure-budget"' },
  ];
}

function renderLaunchpadChecklist(compact = false) {
  const dismissed = typeof localStorage !== 'undefined' && localStorage.getItem('holt.launchpad.dismissed') === '1';
  const steps = launchpadSteps();
  const doneCount = steps.filter(s => s.done).length;
  if (compact && (dismissed || doneCount === steps.length)) return '';
  const pct = Math.round((doneCount / steps.length) * 100);
  const readyToTry = state.items.filter(i => itemStage(i) === 'ready').length;
  const freshIdeas = pendingApprovalIdeas().length;
  const nextReset = (state.telemetry?.accounts || [])
    .flatMap(a => a.windows || [])
    .map(w => w.reset)
    .filter(Boolean)
    .sort()[0];
  const resetHint = nextReset ? `Next quota window resets ${fmtTime(nextReset)}` : 'Connect a CLI subscription to track reset windows';
  const nextStep = steps.find(s => !s.done);
  return `<section class="panel launchpad-card" style="margin-bottom:14px">
    <div class="between" style="padding:12px 16px;border-bottom:1px solid var(--rule);gap:12px;flex-wrap:wrap">
      <div>
        <div class="eyebrow">Getting Started · Launchpad</div>
        <div style="font-size:13px;font-weight:550;margin-top:2px">${doneCount}/${steps.length} milestones complete${nextStep ? ` — Next: ${esc(nextStep.title)}` : ' — Factory armed'}</div>
      </div>
      <div class="flex" style="gap:8px;align-items:center">
        <span class="mono muted" style="font-size:11px">${pct}%</span>
        <div class="launchpad-bar"><span style="width:${pct}%"></span></div>
        ${compact ? '<button type="button" class="small ghost" data-action="dismiss-launchpad">Hide</button>' : ''}
      </div>
    </div>
    <div class="launchpad-grid">
      ${steps.map((s, idx) => `<div class="launchpad-row ${s.done ? 'is-done' : ''}">
        <span class="mono launchpad-num">${s.done ? '✓' : idx + 1}</span>
        <div style="min-width:0">
          <strong>${esc(s.title)}</strong>
          <small>${esc(s.hint)}</small>
        </div>
        ${s.done ? '<span class="mono green" style="font-size:10.5px">Done</span>' : `<button type="button" class="small subtle" ${s.attr}>${esc(s.cta)}</button>`}
      </div>`).join('')}
    </div>
    <div class="launchpad-return">
      <span><strong>Return loop:</strong> ${readyToTry} ready to preview · ${freshIdeas} next-wave idea${freshIdeas === 1 ? '' : 's'} waiting · ${esc(resetHint)}</span>
      <button type="button" class="small ghost" data-action="configure-notifications">Alerts &amp; Quiet Hours</button>
    </div>
  </section>`;
}

function activeLocalServerUrl() {
  const procs = state.telemetry?.processes || [];
  const running = procs.find(
    p => p.running && p.project === state.project && p.url && /^https?:\/\/(127\.0\.0\.1|localhost)(:\d+)?(\/|$)/.test(p.url)
  );
  return running?.url || state.previewUrl || '';
}

function renderInlineThinkingTrace(run, opts = {}) {
  if (!run) return '';
  const isActive = ['queued', 'starting', 'running', 'checking', 'merging'].includes(run.status);
  // Events come from ui_snapshot newest-first; reverse to chronological (oldest -> newest) line-by-line order.
  // Filter out empty or whitespace-only [think] lines so there is never dead blank space.
  const evs = (state.telemetry?.events || [])
    .filter(ev => {
      if (ev.run !== run.id || !ev.detail) return false;
      const cleaned = String(ev.detail).replace(/^\[think\]\s*/, '').trim();
      return cleaned.length > 0;
    })
    .slice()
    .reverse();

  // Seed historical events on first sight of a run so we only typewrite newly arriving live lines.
  if (!state.traceSeededRuns.has(run.id)) {
    state.traceSeededRuns.add(run.id);
    for (const ev of evs) {
      if (ev.id != null) state.seenTraceIds.add(ev.id);
    }
  } else if (!isActive) {
    for (const ev of evs) {
      if (ev.id != null) state.seenTraceIds.add(ev.id);
    }
  } else {
    // If multiple new lines arrived in a single batch, immediately reveal earlier backlog lines
    // so only the newest line smoothly streams in — never stacking blank placeholder rows.
    const unseen = evs.filter(ev => ev.id != null && !state.seenTraceIds.has(ev.id));
    if (unseen.length > 1) {
      for (let i = 0; i < unseen.length - 1; i++) {
        state.seenTraceIds.add(unseen[i].id);
        state.traceRevealPos.delete(unseen[i].id);
      }
    }
  }

  const key = opts.key || `trace-run-${run.id}`;
  const elapsed = run.started ? fmtDur(run.started, isActive ? null : run.ended) : '';
  const modelLabel = modelDisplayName(run.agent || routeModel(run.stage));
  const stepLabel = evs.length ? `${evs.length} ${evs.length === 1 ? 'step' : 'steps'}` : '';
  const summaryMain = isActive
    ? `<span class="trace-shimmer">Thinking</span><span class="trace-dots" aria-hidden="true"><i></i><i></i><i></i></span>${run.started ? `<span class="trace-elapsed mono" data-live-since="${esc(run.started)}">${elapsed}</span>` : ''}`
    : `<span class="trace-done-label">Thought${elapsed ? ` for ${elapsed}` : ''}</span>${stepLabel ? `<span class="trace-meta-sep">·</span><span class="trace-step-count">${stepLabel}</span>` : ''}`;

  const linesHtml = evs.length
    ? evs.map(ev => {
        const raw = String(ev.detail || '').trim();
        const evId = ev.id ?? '';
        const alreadySeen = !isActive || evId === '' || state.seenTraceIds.has(evId);
        const revealN = alreadySeen ? Infinity : (state.traceRevealPos.get(evId) ?? 4);
        const clip = (full) => (alreadySeen ? full : full.slice(0, Math.max(1, revealN)));
        const typingAttr = alreadySeen ? '' : ' data-trace-typing="1"';

        const think = raw.match(/^\[think\]\s*(.*)$/);
        if (think) {
          const full = think[1].trim();
          return `<div class="trace-line is-think" data-trace-id="${esc(String(evId))}" data-trace-full="${esc(full)}"${typingAttr}><span class="trace-glyph">·</span><span class="trace-txt">${esc(clip(full))}</span></div>`;
        }
        const tool = raw.match(/^\[tool:([^\]]+)\]\s*(.*)$/);
        if (tool) {
          const kind = tool[1];
          const target = tool[2] || '';
          return `<div class="trace-line is-tool" data-trace-id="${esc(String(evId))}" data-trace-full="${esc(target)}"${typingAttr}><span class="trace-cmd">${esc(kind)}</span><span class="trace-txt mono">${esc(clip(target))}</span>${ev.at ? `<span class="trace-time">${fmtTime(ev.at)}</span>` : ''}</div>`;
        }
        return `<div class="trace-line is-meta" data-trace-id="${esc(String(evId))}" data-trace-full="${esc(raw)}"${typingAttr}><span class="trace-cmd">${esc(ev.kind || 'step')}</span><span class="trace-txt">${esc(clip(raw))}</span>${ev.at ? `<span class="trace-time">${fmtTime(ev.at)}</span>` : ''}</div>`;
      }).join('')
    : (isActive
        ? `<div class="trace-line is-think is-waiting"><span class="trace-dots" aria-hidden="true"><i></i><i></i><i></i></span><span class="trace-shimmer">Thinking…</span></div>`
        : `<div class="trace-line is-meta"><span class="trace-txt muted">${esc(run.summary || 'Completed.')}</span></div>`);

  const tailHtml = isActive && evs.length
    ? `<div class="trace-live-tail"><span class="trace-dots" aria-hidden="true"><i></i><i></i><i></i></span><span class="trace-shimmer">Thinking</span></div>`
    : '';

  return `<details class="trace-disclosure ${isActive ? 'is-live' : ''}" data-details-key="${esc(key)}">
    <summary class="trace-summary">
      <span class="trace-caret" aria-hidden="true">▸</span>
      <span class="trace-status">${summaryMain}</span>
      <span class="trace-right">
        ${isActive && stepLabel ? `<span class="trace-step-count mono">${stepLabel}</span>` : ''}
        <span class="trace-model mono">${esc(modelLabel)}</span>
        <button type="button" class="textbtn mono trace-link" data-action="open-run" data-id="${run.id}" title="Inspect full run log">Log ↗</button>
        ${isActive ? `<button type="button" class="textbtn mono trace-stop" data-action="stop-run" data-id="${run.id}" title="Stop run">Stop</button>` : ''}
      </span>
    </summary>
    <div class="trace-body">
      <div class="trace-stream" data-scroll-key="${esc(key)}-stream">${linesHtml}${tailHtml}</div>
    </div>
  </details>`;
}

let traceTypewriterTimer = null;
function scheduleTraceTypewriter() {
  if (traceTypewriterTimer || typeof document === 'undefined') return;
  traceTypewriterTimer = setInterval(() => {
    const typingNodes = document.querySelectorAll?.('.trace-line[data-trace-typing="1"]');
    if (!typingNodes || typingNodes.length === 0) {
      clearInterval(traceTypewriterTimer);
      traceTypewriterTimer = null;
      return;
    }
    // Typewrite sequentially: advance the first unfinished line so lines write out cleanly one after another.
    const node = typingNodes[0];
    const evIdRaw = node.getAttribute('data-trace-id');
    const evId = Number.isNaN(Number(evIdRaw)) ? evIdRaw : Number(evIdRaw);
    const full = node.getAttribute('data-trace-full') || '';
    const txtEl = node.querySelector?.('.trace-txt');
    const cur = state.traceRevealPos.get(evId) ?? 0;
    const step = full.length > 140 ? 5 : 3;
    const next = Math.min(full.length, cur + step);
    state.traceRevealPos.set(evId, next);
    if (txtEl) {
      txtEl.textContent = full.slice(0, next);
    }
    const stream = node.closest?.('.trace-stream');
    if (stream && (stream.scrollHeight - stream.scrollTop - stream.clientHeight) < 48) {
      stream.scrollTop = stream.scrollHeight;
    }
    if (next >= full.length) {
      node.removeAttribute('data-trace-typing');
      state.seenTraceIds.add(evId);
      state.traceRevealPos.delete(evId);
    }
  }, 26);
}

function renderLivePreviewPane() {
  const url = activeLocalServerUrl();
  const vp = state.previewViewport || 'desktop';
  const cacheUrl = url ? `${url}${url.includes('?') ? '&' : '?'}_holt_rev=${state.previewRev}` : '';
  return `<aside class="live-preview-pane" aria-label="Embedded live app preview">
    <div class="preview-bar">
      <div class="preview-bar-top">
        <div class="preview-url-box" title="${esc(url || 'Starting local dev server…')}">
          <span class="dot ${url ? 'green live' : 'amber'}"></span>
          <span class="truncate">${esc(url || (state.previewLoading ? 'Starting local server…' : 'Server not running'))}</span>
        </div>
        <div class="flex" style="gap:4px;flex-shrink:0">
          ${url ? `<button type="button" class="small subtle" data-action="reload-live-preview" title="Reload preview">${icon('refresh')}</button>` : ''}
          ${url ? `<button type="button" class="small subtle" data-action="open-external-url" data-url="${esc(url)}" title="Open in system browser">${icon('external')}</button>` : ''}
          ${url ? `<button type="button" class="small danger" data-action="stop-live-preview" title="Stop dev server">Stop</button>` : ''}
          <button type="button" class="small ghost" data-action="close-live-preview" title="Close preview">×</button>
        </div>
      </div>
      <div class="preview-bar-vp">
        <span class="mono muted" style="font-size:10px">VIEWPORT</span>
        <div class="preview-vp-seg" role="group" aria-label="Preview viewport">
          <button type="button" class="${vp === 'desktop' ? 'active' : ''}" data-action="set-preview-viewport" data-vp="desktop">Desktop</button>
          <button type="button" class="${vp === 'tablet' ? 'active' : ''}" data-action="set-preview-viewport" data-vp="tablet">Tablet</button>
          <button type="button" class="${vp === 'mobile' ? 'active' : ''}" data-action="set-preview-viewport" data-vp="mobile">Mobile</button>
        </div>
      </div>
    </div>
    <div class="preview-stage ${vp !== 'desktop' ? 'is-framed' : ''}">
      ${url
        ? `<iframe id="live-preview-iframe" class="live-preview-frame vp-${esc(vp)}" data-preview-src="${esc(cacheUrl)}" src="${esc(cacheUrl)}" title="Live preview of ${esc(state.project || 'app')}"></iframe>`
        : `<div class="preview-empty">
            <span class="dot amber live"></span>
            <div>${state.previewLoading ? 'Starting your local dev server…' : 'Dev server is stopped.'}</div>
            ${!state.previewLoading ? `<button type="button" class="primary small" data-action="toggle-live-preview">${icon('play')} Start live preview</button>` : ''}
          </div>`}
    </div>
  </aside>`;
}

function renderFactory() {
  if (!state.project) {
    const enabledCount = Object.values(state.config?.agents || {}).filter(a => a?.enabled).length;
    return pageHead('Your ideas, <span class="serif">in motion.</span>', 'Connect a model and create or open a project — Holt handles planning, isolated builds, checks, and live preview.')
      + renderLaunchpadChecklist(false)
      + `<section class="panel pad">
          <div class="empty" style="padding:28px 18px">
            <div style="font-size:15px;font-weight:550;color:var(--ink);margin-bottom:6px">${enabledCount ? 'Model connected — ready for your first project.' : 'Get started in 60 seconds.'}</div>
            <p class="muted" style="max-width:460px;margin:0 auto 18px;font-size:12.5px;line-height:1.6">${enabledCount ? 'Build a brand-new app from a short prompt or open any local folder (Holt initializes Git automatically if needed).' : 'Walk through our 3-step setup to connect an OpenAI-compatible API key or CLI, pick a folder, and ship your first change.'}</p>
            <div class="flex" style="justify-content:center;gap:8px;flex-wrap:wrap">
              <button type="button" class="primary" data-action="open-onboarding">${icon('spark')} ${enabledCount ? 'Open Setup Wizard' : 'Start 3-Step Setup'}</button>
              <button type="button" class="subtle" data-action="add-project-modal">${icon('plus')} New app from idea</button>
              <button type="button" class="ghost" data-action="open-existing-project">${icon('branch')} Open existing folder</button>
            </div>
          </div>
        </section>`;
  }
  const f = selectedItem();
  const dirNeed = projectNeeds().find(n => n.kind === 'direction');
  const ideasCount = state.items.filter(i => itemStage(i) === 'idea').length;
  const readyCount = state.items.filter(i => itemStage(i) === 'ready').length;
  const isCopilot = state.selected === '__copilot__';
  const simple = state.uiMode === 'simple';
  const copilotActive = projectRuns().some(r => r.stage === 'copilot' && ['queued', 'starting', 'running', 'checking'].includes(r.status));
  const rightControls = `
    <div class="flex" style="gap:8px;flex-wrap:wrap;align-items:center">
      ${dirNeed ? `<button type="button" class="small primary" data-action="approve-direction">Approve direction</button>` : ''}
      <span class="status-chip ${isPaused() ? '' : 'live'}"><span class="dot"></span>${isPaused() ? 'Paused' : 'Running'}</span>
      <button type="button" class="small ${state.previewOpen ? 'primary' : 'subtle'}" data-action="toggle-live-preview" title="Toggle embedded live app preview">${icon('external')} ${state.previewOpen ? 'Preview on' : 'Preview'}</button>
      ${!simple ? `<button type="button" class="small ghost" data-action="open-checkpoints" title="View shipped versions & restore">${icon('clock')} Checkpoints</button>` : ''}
      ${!simple ? `<button type="button" class="small ghost mono" data-action="open-palette" title="Command palette (⌘K)">⌘K</button>` : ''}
      <button type="button" class="small ${isPaused() ? 'primary' : 'subtle'}" data-action="toggle-project">${icon(isPaused() ? 'play' : 'pause')} ${isPaused() ? 'Start' : 'Pause'}</button>
    </div>
  `;
  if (state.tab === 'shipped') state.tab = 'live';
  const tabs = `<div class="tabs" role="tablist" aria-label="Factory views">${[
    ['live', 'Workspace', ''],
    ['ideas', 'Ideas', ideasCount],
    ['ready', 'Ready to try', readyCount],
  ].map(([v, label, n]) =>
    `<button type="button" role="tab" aria-selected="${state.tab === v}" class="${state.tab === v ? 'active' : ''}" data-tab="${v}">${label}${n !== '' ? `<span>${n}</span>` : ''}</button>`
  ).join('')}</div>`;
  const topBar = `<div class="factory-bar">${tabs}${rightControls}</div>`;
  const launchpadBanner = state.tab === 'live' ? renderLaunchpadChecklist(true) : '';

  if (state.tab !== 'live') {
    return topBar + renderFeatureList(state.tab);
  }

  const visibleItems = state.items.filter(i => !['parked', 'dropped'].includes(i.status));
  const activePrepRun = projectRuns().find(r =>
    ['kickoff', 'blueprint', 'direction', 'evolve'].includes(r.stage) &&
    ['queued', 'starting', 'running', 'checking'].includes(r.status)
  );
  const shippedItems = visibleItems.filter(i => ['built', 'shipped', 'done'].includes(i.status));
  const remainingItems = visibleItems.filter(i => ['planned', 'building'].includes(i.status));
  const anyActiveBuild = projectRuns().some(r =>
    ['plan', 'build', 'ui_build', 'review'].includes(r.stage) &&
    ['queued', 'starting', 'running', 'checking', 'merging'].includes(r.status)
  );
  const phaseKey = `${state.project}:${shippedItems.length}`;
  const phaseCelebration = (shippedItems.length > 0 && remainingItems.length === 0 && !activePrepRun && !anyActiveBuild && !state.dismissedPhaseBanner[phaseKey])
    ? `<div class="phase-celebration" role="status">
        <div class="phase-celebration-copy">
          <strong>🎉 Phase implemented — all ${shippedItems.length} feature${shippedItems.length === 1 ? '' : 's'} shipped!</strong>
          <span>Everything in your current plan for <strong>${esc(state.project)}</strong> is built, checked, and merged. Try it live or propose your next wave.</span>
        </div>
        <div class="flex" style="gap:6px;flex-wrap:wrap">
          <button type="button" class="primary small" data-action="toggle-live-preview">${icon('external')} Preview app</button>
          <button type="button" class="subtle small" data-action="propose-wave">${icon('spark')} Propose next wave</button>
          <button type="button" class="ghost small" data-action="dismiss-phase-banner" data-key="${esc(phaseKey)}" aria-label="Dismiss celebration">×</button>
        </div>
      </div>`
    : '';
  const prepBanner = activePrepRun ? (() => {
    const latestEv = (state.telemetry?.events || []).find(ev => ev.run === activePrepRun.id && ev.detail);
    const snippet = latestEv ? String(latestEv.detail).replace(/^\[(think|tool:[^\]]+)\]\s*/, '').slice(0, 120) : (activePrepRun.summary || 'Thinking…');
    const title = activePrepRun.stage === 'kickoff' ? 'Designing Kickoff Proposal' : activePrepRun.stage === 'blueprint' ? 'Writing Architecture Blueprint & UI Spec' : activePrepRun.stage === 'evolve' ? 'Evolving Living Blueprint, UI Spec & Direction' : 'Drafting Direction';
    return `<div class="panel pad" style="margin-bottom:10px;border-left:3px solid var(--blue);flex:none">
      <div class="between" style="gap:10px;align-items:center">
        <span class="inline mono blue" style="font-size:11.5px"><span class="dot blue live"></span><strong>${title}</strong> · ${esc(activePrepRun.agent || routeModel('plan'))} · <span data-live-since="${esc(activePrepRun.started || '')}">${fmtDur(activePrepRun.started, null)}</span></span>
        <div class="flex" style="gap:6px">
          <button type="button" class="small subtle" data-action="open-run" data-id="${activePrepRun.id}">Live log ↗</button>
          <button type="button" class="small danger" data-action="stop-run" data-id="${activePrepRun.id}">Cancel</button>
        </div>
      </div>
      <div class="muted" style="font-size:11.5px;margin-top:6px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${esc(snippet)}</div>
    </div>`;
  })() : '';
  const pendingApproval = projectNeeds().find(n => ['kickoff', 'direction', 'ideas'].includes(n.kind));
  const nextStepBar = (!phaseCelebration && !activePrepRun && pendingApproval)
    ? `<div class="next-step-bar">
        <span><strong style="color:var(--ink)">Next step:</strong> ${pendingApproval.kind === 'kickoff' ? 'Your build plan is ready for review.' : pendingApproval.kind === 'direction' ? 'Approve your project direction to start building.' : 'New feature ideas are waiting for your review.'}</span>
        <button type="button" class="primary small" data-view="next">Review &amp; approve →</button>
      </div>`
    : (!phaseCelebration && !activePrepRun && isPaused() && remainingItems.length > 0)
      ? `<div class="next-step-bar">
          <span><strong style="color:var(--ink)">Paused:</strong> ${remainingItems.length} feature${remainingItems.length === 1 ? '' : 's'} waiting to build.</span>
          <button type="button" class="primary small" data-action="toggle-project">${icon('play')} Resume building</button>
        </div>`
      : '';
  return topBar
    + launchpadBanner
    + phaseCelebration
    + nextStepBar
    + `<div class="factory-layout ${state.previewOpen ? 'preview-open' : (state.railOpen ? '' : 'rail-collapsed')}">
        <section class="workspace">
          ${prepBanner}${isCopilot ? renderCopilotThread() : (f ? renderThread(f) : `<div class="panel pad"><div class="empty"><p style="margin-bottom:16px">No features yet. Open Holt Chat to preview designs &amp; edit directly, or submit an idea for autonomous building.</p><div class="flex" style="justify-content:center"><button type="button" class="primary small" data-action="open-in-command">${icon('spark')} Open Chat</button><button type="button" class="subtle small" data-action="idea">${icon('plus')} New idea</button><button type="button" class="subtle small" data-action="propose-wave">${icon('spark')} Propose next wave</button></div></div></div>`)}
        </section>
        ${state.previewOpen ? renderLivePreviewPane() : (state.railOpen ? `<aside class="rail" aria-label="Features">
          <section class="panel chat-list">
            <div class="between pad-head"><h3>Features</h3><span class="mono muted">${visibleItems.length}</span></div>
            <div class="chat-list-items">
              ${visibleItems.map(it => {
                const st = itemStage(it);
                const ver = itemVersion(it);
                const dot = st === 'building' || st === 'reviewing' ? 'blue' : st === 'ready' || st === 'shipped' ? 'green' : 'amber';
                const active = !isCopilot && f?.id === it.id;
                return `<button type="button" class="chat-row ${active ? 'active' : ''}" data-feature="${esc(it.id)}">
                  <span class="dot ${dot}"></span>
                  <span class="chat-row-body"><strong>${esc(it.title)}</strong><small>${esc(it.id)}${ver > 1 ? ` · v${ver}` : ''} · ${esc(stageLabel(st))}</small></span>
                </button>`;
              }).join('') || '<p class="muted" style="font-size:11px;padding:10px 14px">No features yet.</p>'}
            </div>
            <button type="button" class="rail-chat-link" data-action="open-in-command">
              <span>${icon('spark')} Open full Chat &amp; Design Previews</span>
              <span class="mono">⌘1 ↗</span>
            </button>
          </section>
        </aside>` : '')}
      </div>`;
}

function renderMarkdown(raw) {
  const src = String(raw || '').replace(/\r\n/g, '\n');
  const codeBlocks = [];
  const withPlaceholders = src.replace(/```([a-zA-Z0-9_-]*)\n([\s\S]*?)```/g, (_m, lang, code) => {
    const idx = codeBlocks.length;
    const cleanCode = code.replace(/\n$/, '');
    codeBlocks.push(
      `<div class="md-code-wrap"><div class="md-code-head"><span>${esc(lang || 'code')}</span><button type="button" class="copy-btn" data-action="copy-text" data-copy="${esc(cleanCode)}">Copy</button></div><pre><code>${esc(cleanCode)}</code></pre></div>`
    );
    return `\n@@CODEBLOCK_${idx}@@\n`;
  });

  const inline = s => esc(s)
    .replace(/`([^`]+)`/g, '<code class="md-inline">$1</code>')
    .replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>')
    .replace(/(^|[^*])\*([^*]+)\*(?!\*)/g, '$1<em>$2</em>')
    .replace(/\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)/g, '<a href="$2" target="_blank" rel="noopener noreferrer">$1</a>');

  const lines = withPlaceholders.split('\n');
  const out = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    const trimmed = line.trim();
    const cb = trimmed.match(/^@@CODEBLOCK_(\d+)@@$/);
    if (cb) {
      out.push(codeBlocks[Number(cb[1])]);
      i++;
      continue;
    }
    if (!trimmed) {
      i++;
      continue;
    }
    if (/^---+$/.test(trimmed)) {
      out.push('<hr class="md-hr">');
      i++;
      continue;
    }
    const h = trimmed.match(/^(#{1,4})\s+(.*)$/);
    if (h) {
      const lvl = Math.min(6, h[1].length + 2);
      out.push(`<h${lvl} class="md-h">${inline(h[2])}</h${lvl}>`);
      i++;
      continue;
    }
    // Markdown table: header | row + separator |---|
    if (trimmed.includes('|') && i + 1 < lines.length && /^\s*\|?[\s:-]+\|[\s|:-]*$/.test(lines[i + 1])) {
      const parseRow = r => r.trim().replace(/^\|/, '').replace(/\|$/, '').split('|').map(c => c.trim());
      const headers = parseRow(line);
      i += 2;
      const rows = [];
      while (i < lines.length && lines[i].trim().includes('|') && !lines[i].trim().startsWith('@@CODEBLOCK_')) {
        rows.push(parseRow(lines[i]));
        i++;
      }
      out.push(
        `<div class="md-table-wrap"><table class="md-table"><thead><tr>${headers.map(c => `<th>${inline(c)}</th>`).join('')}</tr></thead><tbody>${rows.map(r => `<tr>${r.map(c => `<td>${inline(c)}</td>`).join('')}</tr>`).join('')}</tbody></table></div>`
      );
      continue;
    }
    if (/^>\s?/.test(trimmed)) {
      const bq = [];
      while (i < lines.length && /^>\s?/.test(lines[i].trim())) {
        bq.push(inline(lines[i].trim().replace(/^>\s?/, '')));
        i++;
      }
      out.push(`<blockquote class="md-quote">${bq.join('<br>')}</blockquote>`);
      continue;
    }
    if (/^[-*•]\s+/.test(trimmed)) {
      const items = [];
      while (i < lines.length && /^[-*•]\s+/.test(lines[i].trim())) {
        items.push(`<li>${inline(lines[i].trim().replace(/^[-*•]\s+/, ''))}</li>`);
        i++;
      }
      out.push(`<ul class="md-list">${items.join('')}</ul>`);
      continue;
    }
    if (/^\d+\.\s+/.test(trimmed)) {
      const items = [];
      while (i < lines.length && /^\d+\.\s+/.test(lines[i].trim())) {
        items.push(`<li>${inline(lines[i].trim().replace(/^\d+\.\s+/, ''))}</li>`);
        i++;
      }
      out.push(`<ol class="md-list">${items.join('')}</ol>`);
      continue;
    }
    const para = [];
    while (
      i < lines.length &&
      lines[i].trim() &&
      !/^(#{1,4}\s+|[-*•]\s+|\d+\.\s+|>\s?|---+$|@@CODEBLOCK_)/.test(lines[i].trim())
    ) {
      para.push(inline(lines[i]));
      i++;
    }
    out.push(`<p class="md-p">${para.join('<br>')}</p>`);
  }
  return out.join('');
}

function renderCopilotThread() {
  const turns = state.answers.filter(a => a.stage === 'copilot');
  const activeRun = projectRuns().find(r => r.stage === 'copilot' && ['queued', 'starting', 'running', 'checking'].includes(r.status));
  const copilotChoices = enabledAgents();
  const autoModel = routeModel('plan');
  const activeModel = state.copilotModel && state.copilotModel !== 'auto' ? modelDisplayName(state.copilotModel) : `Auto (${modelDisplayName(autoModel)})`;
  const quickPrompts = [
    'Why is anything stuck right now? Fix it and keep building.',
    'Give me a status table of all features & what ships next.',
    'Start the dev server and check if the app is healthy.',
    'Propose the next wave of improvements for this app.',
  ];
  return `<div class="panel">
    <div class="work-head">
      ${icon('spark')}
      <strong>Project Chat</strong>
      <span class="muted" style="font-size:11px;margin-left:4px">· Copilot</span>
      <span class="spacer"></span>
      <button type="button" class="small ghost" data-action="open-in-command" title="Open this project in full-screen Command chat">Command ↗</button>
      ${turns.length ? `<button type="button" class="small ghost" data-action="clear-copilot">Clear</button>` : ''}
      <select id="copilot-model-select" class="copilot-model-select" aria-label="Copilot model" title="Choose which model powers Project Copilot">
        <option value="auto" ${state.copilotModel === 'auto' ? 'selected' : ''}>Auto (${esc(modelDisplayName(autoModel))})</option>
        ${copilotChoices.map(w => `<option value="${esc(w)}" ${state.copilotModel === w ? 'selected' : ''}>${esc(modelDisplayName(w))}</option>`).join('')}
      </select>
      ${!state.previewOpen ? `<button type="button" class="small ghost" data-action="toggle-rail">${state.railOpen ? 'Hide panel' : 'Show panel'}</button>` : ''}
    </div>
    <div class="thread">
      ${!turns.length ? `<div class="message">
        <span class="agent-avatar brain">${mark}</span>
        <div>
          <div class="msghead"><strong>Copilot</strong>${tag(activeModel, 'blue')}</div>
          <div class="msgbody md-body"><p class="md-p">Ask me anything about <strong>${esc(state.project || 'this project')}</strong> — build or tweak features, run interactive browser tests, switch target branch, push/PR, or change routing &amp; models.</p></div>
          <div class="copilot-chips">
            ${quickPrompts.slice(0, 3).map(q => `<button type="button" class="small ghost copilot-chip" data-action="copilot-prompt" data-prompt="${esc(q)}">${esc(q)}</button>`).join('')}
          </div>
        </div>
      </div>` : ''}
      ${(() => {
        const ordered = [...turns].reverse();
        const latestTurnRunId = ordered.length ? ordered[ordered.length - 1].run : null;
        const activeAnyRun = projectRuns().find(r => ['queued', 'starting', 'running', 'checking', 'merging'].includes(r.status));
        const turnsHtml = ordered.map(a => {
          const pending = ['queued', 'starting', 'running', 'checking'].includes(a.status);
          const reply = a.answer && typeof a.answer === 'object'
            ? (a.answer.reply || a.answer.answer || '')
            : (typeof a.answer === 'string' ? a.answer : '');
          const actions = Array.isArray(a.answer?.actions) ? a.answer.actions : [];
          const body = reply || (a.summary || 'Completed.');
          const isFresh = !pending && !state.seenReplyRuns.has(a.run);
          if (isFresh) state.seenReplyRuns.add(a.run);
          const shownModel = a.agent || activeModel;
          const isLatestTurn = a.run === latestTurnRunId;
          const turnRunObj = projectRuns().find(r => r.id === a.run) || {
            id: a.run,
            stage: 'copilot',
            status: a.status,
            agent: shownModel,
            started: a.started,
            ended: a.ended,
            summary: a.summary,
          };
          const showTraceHere = isLatestTurn && (pending || (state.telemetry?.events || []).some(ev => ev.run === a.run));
          return `
          <div class="message">
            <span class="agent-avatar">YOU</span>
            <div>
              <div class="msghead"><strong>You</strong><span class="mono muted">copilot · run #${a.run}</span></div>
              <div class="msgbody">${esc(a.question || '')}</div>
            </div>
          </div>
          <div class="message">
            <span class="agent-avatar brain">${mark}</span>
            <div style="min-width:0;width:100%">
              <div class="msghead">
                <strong>Holt Copilot</strong>
                ${tag(pending ? `${shownModel} · thinking` : shownModel, pending ? 'blue' : 'green')}
                ${a.started ? `<span class="mono muted" ${pending ? `data-live-since="${esc(a.started)}"` : ''}>${fmtDur(a.started, pending ? null : a.ended)}</span>` : ''}
                ${!pending && reply ? `<button type="button" class="copy-btn" style="margin-left:auto" data-action="copy-text" data-copy="${esc(reply)}">Copy</button>` : ''}
              </div>
              ${showTraceHere ? renderInlineThinkingTrace(turnRunObj, { key: `trace-copilot-${a.run}` }) : ''}
              ${pending
                ? ''
                : `<div class="msgbody md-body ${isFresh ? 'msg-reveal' : ''}">${renderMarkdown(body)}</div>`}
              ${actions.length ? `<div class="copilot-actions">${actions.map(act => `
                <div class="copilot-action-row ${act.ok ? 'ok' : 'err'}">
                  <span class="mono">${act.ok ? '✓' : '✗'} ${esc(act.type || 'action')}</span>
                  <span>${esc(act.detail || '')}</span>
                </div>`).join('')}</div>` : ''}
            </div>
          </div>`;
        }).join('');
        // If a non-copilot build/stage run is currently active and Copilot itself isn't running,
        // show ONLY that single most current active thinking instance right inside the Copilot box.
        const currentInstanceTrace = !activeRun && activeAnyRun
          ? renderInlineThinkingTrace(activeAnyRun, { key: `trace-copilot-live-${activeAnyRun.id}` })
          : '';
        return turnsHtml + currentInstanceTrace;
      })()}
    </div>
    <form class="composer" id="copilot-composer">
      <label class="sr-only" for="copilot-text">Message Project Copilot</label>
      ${state.copilotAttachments.length ? `<div class="attach-chips">${state.copilotAttachments.map((at, idx) => `<span class="attach-chip"><span>🖼 ${esc(at.name)}</span><button type="button" data-action="remove-attachment" data-target="copilot" data-idx="${idx}">×</button></span>`).join('')}</div>` : ''}
      <textarea id="copilot-text" name="message" placeholder="${state.copilotMode === 'quick' ? `Describe a fast-lane code edit for ${esc(state.project || 'this project')} — builds in an isolated worktree, runs quick checks, and merges straight to main…` : 'Ask anything about the whole project, paste a screenshot (⌘V), troubleshoot a stuck run, tweak multiple features, or add & build new ones…'}" required>${esc(state.copilotDraft)}</textarea>
      <div class="composer-bottom">
        <div class="composer-mode-seg" role="group" aria-label="Composer mode">
          <button type="button" class="${state.copilotMode !== 'quick' ? 'active' : ''}" data-action="set-copilot-mode" data-mode="copilot">Copilot</button>
          <button type="button" class="${state.copilotMode === 'quick' ? 'active' : ''}" data-action="set-copilot-mode" data-mode="quick" title="Fast-lane direct edit: isolated worktree, quick checks, direct merge">Quick Edit</button>
        </div>
        <button type="button" class="small ghost" data-action="pick-attachment" data-target="copilot">📎 Screenshot</button>
        <span class="muted">${state.copilotMode === 'quick' ? 'Fast lane · quick checks + auto-merge' : `Model: <strong>${esc(activeModel)}</strong>`}</span>
        <button type="submit" class="primary inline">${state.copilotMode === 'quick' ? 'Run Edit' : 'Send'} ${icon('arrow')}</button>
      </div>
    </form>
  </div>`;
}

function renderThread(f) {
  const stage = itemStage(f);
  const done = ['ready', 'shipped'].includes(stage);
  const isIdea = stage === 'idea';
  const itemRuns = projectRuns().filter(r => r.item === f.id);
  const activeBuildRun = itemRuns.find(r => r.stage === 'build' && ['starting', 'running', 'checking'].includes(r.status));
  const steps = ['Blueprint', 'Plan', 'Build', 'Check', 'Review', 'Shipped'];
  const idx = isIdea ? 0 : stage === 'planned' ? 1 : activeBuildRun?.status === 'checking' ? 3 : stage === 'building' ? 2 : stage === 'reviewing' ? 4 : 5;
  const detail = state.itemDetails[f.id] || {};
  const itemRunIds = new Set(itemRuns.map(r => r.id));
  const latestShot = (state.telemetry?.events || []).find(ev => ev.kind === 'screenshot' && itemRunIds.has(ev.run))?.detail || '';
  const wf = state.telemetry?.workflow || {};
  const recipeLabel = wf.default_recipe === 'careful' ? 'Sensitive change' : wf.default_recipe === 'bug' ? 'Bug fix' : 'Fast feature';
  const itemAnswers = state.answers.filter(a => a.target === `item:${f.id}`);
  const latestEvent = (state.telemetry?.events || []).find(ev => itemRuns.some(r => r.id === ev.run));
  const rawBody = (detail.text || '').split('---').slice(2).join('---').trim();

  const workerRows = (f.steps || []).map(s => {
    const r = itemRuns.find(x => x.step === s.n && x.stage === 'build');
    const st = r?.status || s.status || 'planned';
    const running = ['running', 'starting', 'checking'].includes(st);
    const queued = st === 'queued';
    const complete = ['built', 'merged', 'shipped', 'waiting_review'].includes(st);
    return `<div class="worker-row">
      <span class="worker-icon">${String(s.n).padStart(2, '0')}</span>
      <div>
        <strong>${esc(s.title)}</strong>
        <small>${esc(r?.agent || routeModel('build'))} · effort ${esc(s.effort || 'S')}${r?.id ? ` · run #${r.id}` : ''}${queued && r?.summary ? ` · ${esc(r.summary)}` : ''}</small>
      </div>
      <div class="flex" style="gap:6px">
        ${queued && r?.id ? `<button type="button" class="primary small" data-action="start-run" data-id="${r.id}">${icon('play')} Start now</button>` : ''}
        ${tag(st.replace('_', ' '), running ? 'blue' : complete ? 'green' : st === 'failed' ? 'red' : queued ? 'amber' : '')}
        ${running ? '<div class="pulse-bar"><i></i></div>' : ''}
      </div>
    </div>`;
  }).join('');

  const activeItemRun = itemRuns.find(r => ['queued', 'starting', 'running', 'checking', 'merging'].includes(r.status));
  const traceRun = activeItemRun || itemRuns[0] || null;

  return `<div class="panel">
    <div class="work-head">
      ${icon('branch')}
      <button type="button" class="textbtn mono muted" style="min-height:20px" data-action="open-feature-modal" data-id="${esc(f.id)}">${esc(f.id)}${itemVersion(f) > 1 ? ` · v${itemVersion(f)}` : ''}</button>
      <button type="button" class="textbtn" style="min-height:20px" data-action="open-feature-modal" data-id="${esc(f.id)}"><strong>${esc(f.title)}</strong></button>
      <span class="spacer"></span>
      <button type="button" class="small subtle" data-action="open-feature-modal" data-id="${esc(f.id)}">Full page ↗</button>
      ${!state.previewOpen ? `<button type="button" class="small ghost" data-action="toggle-rail">${state.railOpen ? 'Hide panel' : 'Show panel'}</button>` : ''}
      ${tag(stageLabel(stage), done ? 'green' : isIdea ? 'amber' : 'blue')}
    </div>
    <div class="pipeline">${steps.map((s, i) =>
      `<div class="pipe ${i < idx ? 'done' : i === idx ? 'active' : ''}"><span class="node"></span>${s}<small>${['Architect', 'Planner', 'Workhorse', 'Local', 'Focused', 'You'][i]}</small></div>`
    ).join('')}</div>
    <div class="thread">
      ${!isIdea && workerRows ? `<div class="delegation" style="margin-top:0;margin-bottom:14px"><div class="delegation-label"><span>BUILD STEPS</span><span>${(f.steps || []).length} STEP(S)</span></div>${workerRows}</div>` : ''}
      ${traceRun ? renderInlineThinkingTrace(traceRun, { key: `trace-item-${f.id}-${traceRun.id}` }) : ''}
      ${isIdea ? `<div class="eventline" style="border-top:0;padding-top:0">${icon('spark')}<span>Waiting for approval before planning.</span></div>` : ''}
      ${rawBody ? `<details data-details-key="spec-${esc(f.id)}" style="margin-bottom:16px"><summary class="mono muted" style="cursor:pointer;font-size:11px">Feature spec (${esc(f.id)})</summary><div class="md-body" style="margin-top:8px;padding:12px 14px;border:1px solid var(--rule);border-radius:6px;background:#1d1c1a;font-size:12.5px">${renderMarkdown(rawBody)}</div></details>` : ''}
      ${[...itemAnswers].reverse().map(a => {
        const pending = ['queued', 'starting', 'running', 'checking'].includes(a.status);
        const answerText = typeof a.answer === 'string'
          ? a.answer
          : (a.answer && typeof a.answer === 'object'
            ? (a.answer.answer || a.answer.rewrite || a.answer.fit || JSON.stringify(a.answer, null, 2))
            : '');
        const body = answerText || (pending ? 'Thinking…' : a.summary || 'Waiting for answer…');
        return `
        <div class="message">
          <span class="agent-avatar">YOU</span>
          <div>
            <div class="msghead"><strong>You</strong><span class="mono muted">ask · run #${a.run}</span></div>
            <div class="msgbody">${esc(a.question || '')}</div>
          </div>
        </div>
        <div class="message">
          <span class="agent-avatar brain">${mark}</span>
          <div>
            <div class="msghead"><strong>Holt</strong>${tag(pending ? `${a.agent || 'Planner'} · thinking` : (a.agent || 'Answer'), pending ? 'blue' : '')}${!pending && answerText ? `<button type="button" class="copy-btn" style="margin-left:auto" data-action="copy-text" data-copy="${esc(answerText)}">Copy</button>` : ''}</div>
            ${pending
              ? `<div class="msgbody typing-bubble"><span class="typing-dots"><i></i><i></i><i></i></span><span>Thinking…</span></div>`
              : `<div class="msgbody md-body">${renderMarkdown(body)}</div>`}
          </div>
        </div>`;
      }).join('')}
      ${done ? `<div class="feedback-bar">
        <div class="flex" style="gap:8px;min-width:0">
          <span class="dot green"></span>
          <span style="font-size:12px"><strong>${esc(f.id)} v${itemVersion(f)} is ready!</strong> Test it live, then send feedback to spin up <strong>v${itemVersion(f) + 1}</strong>.</span>
        </div>
        <div class="flex" style="gap:6px;flex-shrink:0">
          <button type="button" class="primary small" data-action="preview-item" data-id="${esc(f.id)}">${icon('external')} Try in browser</button>
          <button type="button" class="subtle small" data-action="focus-iterate" data-id="${esc(f.id)}">Iterate → v${itemVersion(f) + 1}</button>
        </div>
      </div>` : ''}
      <div class="eventline">
        ${icon(done ? 'check' : 'file')}
        <span>${esc(latestEvent?.detail || (done ? 'Local checks passed. Ready for you to preview or ship.' : isIdea ? 'Waiting for your approval before planning.' : 'Ready in queue — start project to execute.'))}</span>
        <span class="mono">${latestEvent?.at ? fmtTime(latestEvent.at) : stageLabel(stage)}</span>
      </div>
    </div>
    <form class="composer" id="composer">
      <label class="sr-only" for="composer-text">Request a change to this feature</label>
      ${state.composerAttachments.length ? `<div class="attach-chips">${state.composerAttachments.map((at, idx) => `<span class="attach-chip"><span>🖼 ${esc(at.name)}</span><button type="button" data-action="remove-attachment" data-target="composer" data-idx="${idx}">×</button></span>`).join('')}</div>` : ''}
      <textarea id="composer-text" name="message" placeholder="${activeBuildRun ? (state.uiMode === 'simple' ? 'Send a live note while this builds…' : `Steer live build #${activeBuildRun.id} mid-flight…`) : (state.uiMode === 'simple' ? `Ask for a tweak to ${esc(f.title)} (paste screenshot with ⌘V)…` : `Give feedback on ${f.id} to iterate → v${itemVersion(f) + 1} (paste screenshot with ⌘V)…`)}" required>${esc(state.composerDraft)}</textarea>
      <div class="composer-bottom">
        <span class="tag blue">${icon('code')} ${activeBuildRun ? (state.uiMode === 'simple' ? 'Live note' : 'Steer live') : (state.uiMode === 'simple' ? 'Tweak feature' : `Iterate → v${itemVersion(f) + 1}`)}</span>
        <button type="button" class="ghost" data-action="pick-attachment" data-target="composer" title="Attach screenshot">📎 Add screenshot</button>
        <button type="submit" class="primary inline">Send ${icon('arrow')}</button>
      </div>
    </form>
  </div>`;
}

function renderLiveRunCard(f) {
  const allProjectRuns = projectRuns();
  const itemRuns = f ? allProjectRuns.filter(r => r.item === f.id) : allProjectRuns;
  const itemActive = itemRuns.find(r => ['starting', 'running', 'checking', 'merging'].includes(r.status));
  const anyActive = allProjectRuns.find(r => ['starting', 'running', 'checking', 'merging'].includes(r.status));
  const activeRun = itemActive || anyActive;
  const latestRun = activeRun || itemRuns[0];
  const targetRunIds = new Set(activeRun ? [activeRun.id] : itemRuns.map(r => r.id));
  const feed = (state.telemetry?.events || [])
    .filter(ev => ev.run && targetRunIds.has(ev.run) && ev.detail)
    .slice(0, 8);
  const elapsed = activeRun?.started ? fmtDur(activeRun.started, null) : null;

  return `<section class="panel live-run-card">
    <div class="between pad-head">
      <div class="flex" style="gap:7px">
        <span class="dot ${activeRun ? 'blue' : latestRun?.status === 'merged' ? 'green' : 'amber'} ${activeRun ? 'live' : ''}"></span>
        <h3>${activeRun ? 'Live thinking' : 'Latest run'}</h3>
      </div>
      ${latestRun ? `<span class="mono muted">#${latestRun.id} · ${activeRun?.started ? `<span data-live-since="${esc(activeRun.started)}">${elapsed}</span>` : esc(latestRun.status.replace('_', ' '))}</span>` : `<span class="mono muted">IDLE</span>`}
    </div>
    <div class="live-run-body">
      ${latestRun ? `<div class="between" style="font-size:11px;margin-bottom:8px">
        <span class="muted">${esc(latestRun.item)} · ${esc(latestRun.stage)}${latestRun.step ? `/${latestRun.step}` : ''} · <strong>${esc(latestRun.agent || routeModel(latestRun.stage))}</strong></span>
        <button type="button" class="textbtn mono" style="font-size:10px" data-action="open-run" data-id="${latestRun.id}">Full feed ↗</button>
      </div>` : `<p class="muted" style="font-size:11px">No active run right now.</p>`}
      ${feed.length ? `<div class="tool-feed" style="margin-top:0">${feed.map(ev => {
        const d = String(ev.detail || '');
        const think = d.match(/^\[think\]\s*(.*)$/);
        if (think) {
          return `<div class="think-block"><span class="think-label">thinking</span><span class="think-text">${esc(think[1])}</span></div>`;
        }
        const m = d.match(/^\[tool:([^\]]+)\]\s*(.*)$/);
        if (m) {
          return `<div class="tool-chip"><span class="tool-kind">${esc(m[1])}</span><span class="tool-target">${esc(m[2])}</span><span class="muted">${ev.at ? fmtTime(ev.at) : ''}</span></div>`;
        }
        return `<div class="tool-chip"><span class="tool-kind">${esc(ev.kind || 'event')}</span><span class="tool-target">${esc(d.slice(0, 110))}</span><span class="muted">${ev.at ? fmtTime(ev.at) : ''}</span></div>`;
      }).join('')}</div>` : (activeRun ? `<div class="think-block"><span class="think-label">thinking</span><span class="think-text">Working on ${esc(activeRun.stage)} (${esc(activeRun.agent || 'model')})…</span></div>` : '')}
    </div>
  </section>`;
}

function renderInspector(f) {
  const stage = itemStage(f);
  const done = ['ready', 'shipped'].includes(stage);
  const itemRuns = projectRuns().filter(r => r.item === f.id);
  const waitingReview = itemRuns.find(r => r.status === 'waiting_review');
  const queuedRun = itemRuns.find(r => r.status === 'queued');
  const mergedRun = itemRuns.find(r => r.status === 'merged' && r.stage === 'build');
  const detail = state.itemDetails[f.id] || {};
  const itemRunIds = new Set(itemRuns.map(r => r.id));
  const latestShot = (state.telemetry?.events || []).find(ev => ev.kind === 'screenshot' && itemRunIds.has(ev.run))?.detail || '';
  const evidence = detail.evidence || [];
  const latestEv = evidence[0] || {};
  const defaultChecks = state.telemetry?.default_checks || [];
  const wf = state.telemetry?.workflow || {};

  let body = '';
  if (state.inspect === 'preview') state.inspect = 'overview';
  if (state.inspect === 'overview') {
    const outcomes = (f.done_when || []).length ? f.done_when : ['Scoped to approved direction', 'Local verification checks pass'];
    body = `<div class="section-label">The outcome</div>
      ${outcomes.map(o => `<div class="step">${icon(done ? 'check' : 'clock')}<div>${esc(o)}</div></div>`).join('')}
      <div class="test-preview">
        <div class="mini-brand">${esc(state.project)} / ${esc(f.id)}</div>
        <div class="mini-title">${esc(f.title)}</div>
        <div class="mini-sub">${done ? 'Ready to try in your browser.' : 'Ready to try as soon as this feature finishes building.'}</div>
      </div>
      <button type="button" class="${done ? 'primary' : 'subtle'} full inline" style="justify-content:center" data-action="preview-item" data-id="${esc(f.id)}">${icon('external')} ${done ? 'Try the feature' : 'Open local server'}</button>
      ${(f.steps || []).filter(s => s.owner && s.status !== 'built' && s.status !== 'done').map(s => `<button type="button" class="primary full inline" style="margin-top:8px;justify-content:center" data-action="complete-step" data-id="${esc(f.id)}" data-step="${s.n}">${icon('check')} Mark step ${s.n} done & continue</button>`).join('')}
      ${queuedRun ? `<button type="button" class="primary full inline" style="margin-top:8px;justify-content:center" data-action="start-run" data-id="${queuedRun.id}">${icon('play')} Start now (run #${queuedRun.id})</button>` : ''}
      ${stage === 'idea' ? `<button type="button" class="primary full" style="margin-top:8px" data-action="approve-idea" data-id="${esc(f.id)}">Approve & build</button>` : ''}
      ${waitingReview ? `<button type="button" class="subtle full small" style="margin-top:8px" data-action="review-run" data-id="${waitingReview.id}">${icon('shield')} Review changes yourself</button>` : ''}
      ${mergedRun ? `<button type="button" class="ghost full small" style="margin-top:8px" data-action="undo-run" data-id="${mergedRun.id}">Undo this change</button>` : ''}
      <button type="button" class="ghost danger full small" style="margin-top:8px" data-action="confirm-delete-item" data-id="${esc(f.id)}" data-title="${esc(f.title)}">Delete feature</button>
      ${latestShot ? `<div class="panel" style="padding:10px 12px;margin-top:8px;background:#1d1c1a">
        <div class="between"><span class="mono green" style="font-size:10px">HEADLESS CHROME CHECK ✓</span><button type="button" class="copy-btn" data-action="open-file-path" data-path="${esc(latestShot)}">Open PNG ↗</button></div>
        <small class="muted" style="display:block;margin-top:4px;word-break:break-all;font-size:10px">${esc(latestShot.split('/').pop())}</small>
      </div>` : ''}
      <div class="mini-grid">
        <div><small>WORKFLOW</small><span>${esc(wf.default_recipe || 'fast')} · ${esc(f.effort || 'S')}</span></div>
        <div><small>IMPACT</small><span>${esc(f.impact || 'M')} · ${esc(f.pillar || 'core')}</span></div>
      </div>`;
  } else if (state.inspect === 'changes') {
    const diffStat = latestEv.diff || 'No diff recorded for this branch yet.';
    body = `<div class="section-label">Branch changes</div>
      <pre class="code">${esc(diffStat)}</pre>
      ${itemRuns[0] ? `<button type="button" class="subtle full small" style="margin-top:14px" data-action="review-run" data-id="${itemRuns[0].id}">Inspect full diff</button>` : ''}`;
  } else {
    body = `<div class="section-label">Verification checks</div>
      ${defaultChecks.length ? defaultChecks.map(c => `<div class="check">${icon(latestEv.checks ? 'check' : 'clock')}<span>${esc(c.name)}</span><span class="mono">${esc(c.run)}</span></div>`).join('') : '<p class="muted">No check commands configured.</p>'}
      ${latestEv.checks ? `<details style="margin-top:12px"><summary class="mono muted" style="cursor:pointer">Latest check output</summary><pre class="code" style="margin-top:8px">${esc(latestEv.checks)}</pre></details>` : ''}
      <p class="muted" style="margin-top:12px;font-size:11px">Checks are bound to the verified commit. A failed review retries without discarding code.</p>`;
  }

  return `<section class="panel inspector">
    <button type="button" class="inspector-toggle" data-action="toggle-inspector" aria-expanded="${state.inspectorOpen}">
      <div>
        <div class="between"><span class="eyebrow">In focus</span><span class="mono muted">${esc(f.id)} · ${state.inspectorOpen ? '▾' : '▸'}</span></div>
        <h2>${esc(f.title)}</h2>
        <p>${esc(stageLabel(stage))} · ${(f.steps || []).length} step(s)</p>
      </div>
    </button>
    ${state.inspectorOpen ? `
      <div class="tabs" role="tablist" aria-label="Feature details">${['overview', 'changes', 'checks'].map(t =>
        `<button type="button" role="tab" aria-selected="${state.inspect === t}" class="${state.inspect === t ? 'active' : ''}" data-inspect="${t}">${t[0].toUpperCase() + t.slice(1)}</button>`
      ).join('')}</div>
      <div class="pad">${body}</div>
    ` : ''}
  </section>`;
}

function featureNaturalOverview(f) {
  const detail = state.itemDetails[f.id] || {};
  const rawBody = (detail.text || '').split('---').slice(2).join('---').trim();
  const cleanParas = rawBody
    .replace(/```[\s\S]*?```/g, '')
    .split(/\n{2,}/)
    .map(p => p.replace(/^#+\s*/gm, '').replace(/[*_`]/g, '').replace(/\s+/g, ' ').trim())
    .filter(p => p.length > 20 && !/^files to create/i.test(p));
  const lead = cleanParas[0] ? (cleanParas[0].length > 300 ? `${cleanParas[0].slice(0, 297)}…` : cleanParas[0]) : '';
  const steps = f.steps || [];
  const builtSteps = steps.filter(s => ['built', 'merged', 'shipped'].includes(s.status));
  const stepSummary = steps.length
    ? `Completed ${builtSteps.length || steps.length} of ${steps.length} verified step${steps.length === 1 ? '' : 's'}: ${steps.map(s => s.title).join('; ')}.`
    : 'Verified and merged with passing local checks.';
  return lead ? `${lead} ${stepSummary}` : stepSummary;
}

function renderFeatureList(tab) {
  const stageMap = { ideas: 'idea', ready: 'ready', shipped: 'shipped' };
  const rows = state.items.filter(i => itemStage(i) === stageMap[tab]);
  const copy = {
    ideas: 'Ideas aligned with your direction. You decide what gets built.',
    ready: 'Built and verified features ready to test live in your browser.',
    shipped: 'Completed improvements merged to main.',
  }[tab];

  if (tab === 'ready') {
    const cards = rows.map(f => {
      const ver = itemVersion(f);
      const itemRuns = projectRuns().filter(r => r.item === f.id);
      const latestRun = itemRuns[0];
      const overview = featureNaturalOverview(f);
      const steps = f.steps || [];
      return `<article class="panel ready-card">
        <div class="ready-card-body">
          <div class="flex" style="gap:8px;align-items:center;flex-wrap:wrap;margin-bottom:8px">
            <span class="mono muted" style="font-size:11px">${esc(f.id)}${ver > 1 ? ` · v${ver}` : ''}</span>
            ${tag('Ready to try', 'green')}
            ${f.pillar ? `<span class="tag">${esc(f.pillar)}</span>` : ''}
            ${f.effort ? `<span class="mono muted" style="font-size:10.5px">Effort ${esc(f.effort)}</span>` : ''}
          </div>
          <h3 class="ready-card-title">${esc(f.title)}</h3>
          <p class="ready-card-overview">${esc(overview)}</p>
          ${steps.length ? `<div class="ready-steps">${steps.map(s => `<span class="ready-step-chip">${icon('check')}<span>${esc(s.title)}</span></span>`).join('')}</div>` : ''}
        </div>
        <div class="ready-card-actions">
          <button type="button" class="primary small full inline" style="justify-content:center" data-action="preview-item" data-id="${esc(f.id)}">${icon('external')} Try in browser</button>
          <button type="button" class="subtle small full" data-action="focus-iterate" data-id="${esc(f.id)}">Iterate → v${ver + 1}</button>
          <div class="flex" style="gap:6px;width:100%">
            <button type="button" class="ghost small" style="flex:1" data-feature="${esc(f.id)}">Thread</button>
            <button type="button" class="ghost small" style="flex:1" data-action="${latestRun ? 'review-run' : 'open-feature-modal'}" data-id="${esc(latestRun ? latestRun.id : f.id)}">Diff ↗</button>
          </div>
        </div>
      </article>`;
    }).join('');
    return `<div class="between" style="margin:0 0 16px"><p class="quiet" style="font-size:12px">${copy}</p></div>
      <div class="stack" style="gap:14px">${cards || '<div class="panel pad empty">No features ready to try yet.</div>'}</div>`;
  }

  return `<div class="between" style="margin:0 0 16px">
      <p class="quiet" style="font-size:12px">${copy}</p>
      ${tab === 'ideas' ? `<div class="flex"><button type="button" class="small subtle inline" data-action="propose-wave">${icon('spark')} Propose next wave</button><button type="button" class="small primary inline" data-action="idea">${icon('plus')} New idea</button></div>` : ''}
    </div>
    <div class="panel">${rows.map(f => `<div class="feature-row">
      <span class="id">${esc(f.id)}</span>
      <div>
        <button type="button" class="textbtn" data-action="open-feature-modal" data-id="${esc(f.id)}"><strong>${esc(f.title)}</strong></button>
        <small>${esc(f.pillar || 'general')} · Impact ${esc(f.impact || 'M')} · Effort ${esc(f.effort || 'S')}</small>
      </div>
      <div class="actions">
        ${tab === 'ideas' ? `<button type="button" class="small primary" data-action="approve-idea" data-id="${esc(f.id)}">Approve & build ${icon('arrow')}</button><button type="button" class="small ghost" data-action="drop-idea" data-id="${esc(f.id)}">Drop</button>`
          : `<button type="button" class="small subtle" data-feature="${esc(f.id)}">View feature ${icon('arrow')}</button>`}
      </div>
    </div>`).join('') || `<div class="empty">Nothing in ${tab} yet.</div>`}</div>`;
}

function renderNext() {
  const needs = projectNeeds();
  const batchedIds = new Set(needs.filter(n => n.kind === 'ideas').flatMap(n => n.payload?.items || []));
  const ideas = pendingApprovalIdeas().filter(i => !batchedIds.has(i.id));
  const total = needs.length + ideas.length;
  const events = (state.telemetry?.events || []).slice(0, 6);

  // Order: kickoff -> direction -> ideas batch (top) -> failed/attention -> standalone ideas
  const orderedNeeds = [
    ...needs.filter(n => n.kind === 'kickoff'),
    ...needs.filter(n => n.kind === 'direction'),
    ...needs.filter(n => n.kind === 'ideas'),
    ...needs.filter(n => !['kickoff', 'direction', 'ideas'].includes(n.kind)),
  ];

  const cards = orderedNeeds.map(n => {
    const p = n.payload || {};
    if (n.kind === 'kickoff') {
      const feats = p.recommended_features || [];
      const phases = p.phases || [];
      if (!state.kickoffDrafts[n.id]) {
        state.kickoffDrafts[n.id] = {
          checked: new Set(feats.filter(ft => ft.recommended !== false).map(ft => ft.title)),
          ui_note: p.ui_direction || '',
          extra_note: '',
        };
      }
      const kd = state.kickoffDrafts[n.id];
      return `<article class="decision">
        <span class="eyebrow inline blue">${icon('spark')} Interactive App Kickoff · Pick Features & Phases</span>
        <h2 style="margin-top:6px">${esc(p.summary || 'Confirm features, phases, and UI direction')}</h2>
        <p style="margin-top:6px">Check the features you want built, adjust the UI direction if you like, and Holt will generate a super-detailed architecture blueprint + dedicated UI spec and start building Phase 1.</p>
        ${phases.length ? `<div class="stack" style="margin-top:14px;gap:8px">${phases.map(ph => `<div class="panel" style="padding:10px 14px;background:#1e1d1b"><span class="mono blue">PHASE ${esc(String(ph.phase || ''))}</span> · <strong>${esc(ph.name || '')}</strong><div class="muted" style="font-size:11.5px;margin-top:3px">${esc(ph.goal || '')}</div></div>`).join('')}</div>` : ''}
        <form id="kickoff-approve-form" data-need="${n.id}" style="margin-top:16px">
          <div class="section-label">Recommended features (${kd.checked.size}/${feats.length} selected)</div>
          <div class="panel" style="background:#1e1d1b;margin-bottom:14px">
            ${feats.map((ft, idx) => `<label style="display:flex;align-items:flex-start;gap:10px;padding:11px 14px;border-bottom:1px solid var(--rule);cursor:pointer">
              <input type="checkbox" name="feat" data-kickoff-need="${n.id}" value="${esc(ft.title)}" ${kd.checked.has(ft.title) ? 'checked' : ''} style="width:auto;margin-top:3px">
              <div style="min-width:0;flex:1">
                <div class="flex" style="gap:8px"><strong>${esc(ft.title)}</strong><span class="tag">Phase ${esc(String(ft.phase || (idx < 2 ? 1 : 2)))}</span></div>
                <div class="muted" style="font-size:11.5px;margin-top:3px">${esc(ft.why || '')}</div>
              </div>
            </label>`).join('')}
          </div>
          <div class="between" style="margin-bottom:6px;flex-wrap:wrap;gap:8px">
            <span class="section-label" style="margin:0">UI &amp; Visual Direction (grounds .factory/ui-spec.md)</span>
            <button type="button" class="small subtle" data-action="kickoff-preview-designs" data-need="${n.id}" ${state.kickoffPreviews[n.id]?.loading ? 'disabled' : ''}>${icon('spark')} ${state.kickoffPreviews[n.id]?.loading ? 'Generating 3 previews…' : (state.kickoffPreviews[n.id]?.options?.length ? 'Regenerate 3 designs' : 'Preview 3 visual designs first')}</button>
          </div>
          ${(() => {
            const kp = state.kickoffPreviews[n.id];
            if (!kp) return '';
            if (kp.loading) return `<div class="panel pad" style="margin-bottom:12px;background:#1a1816"><span class="muted mono" style="font-size:11.5px">● Designing 3 interactive HTML/CSS mockups so you can see and pick your favorite before building…</span></div>`;
            if (kp.error) return `<div class="ep-status-banner is-err" style="margin-bottom:12px">✗ ${esc(kp.error)}</div>`;
            const opts = kp.options || [];
            if (!opts.length) return '';
            return `<div class="design-preview-grid" style="margin-top:0;margin-bottom:14px">${opts.map((opt, idx) => {
              const sel = kp.selectedIdx === idx;
              const blobUrl = designBlobUrl(opt.html || '');
              const swatches = (opt.palette || []).slice(0, 5).map(c => `<span class="design-swatch" style="background:${esc(c)}" title="${esc(c)}"></span>`).join('');
              return `<div class="design-card ${sel ? 'is-selected' : ''}">
                <div class="design-iframe-wrap">${blobUrl ? `<iframe class="design-iframe-thumb" sandbox="allow-scripts" src="${esc(blobUrl)}" title="${esc(opt.name || `Option ${idx + 1}`)}"></iframe>` : ''}</div>
                <div class="design-card-body">
                  <div class="design-card-title"><strong>${esc(opt.name || `Direction ${idx + 1}`)}</strong><span class="design-swatches">${swatches}</span></div>
                  <div class="design-card-tag">${esc(opt.tagline || '')}</div>
                  ${opt.fonts ? `<div class="design-card-fonts">${esc(opt.fonts)}</div>` : ''}
                  <div class="design-card-actions">
                    <button type="button" class="small ${sel ? 'primary' : 'subtle'}" data-action="kickoff-select-design" data-need="${n.id}" data-idx="${idx}">${sel ? '✓ Selected' : 'Use this design'}</button>
                    <button type="button" class="small ghost" data-action="kickoff-inspect-design" data-need="${n.id}" data-idx="${idx}">Expand ↗</button>
                  </div>
                </div>
              </div>`;
            }).join('')}</div>`;
          })()}
          <label class="field"><textarea name="ui_note" data-kickoff-need="${n.id}" rows="2">${esc(kd.ui_note)}</textarea></label>
          <label class="field"><span>Extra features or custom notes (optional)</span><input name="extra_note" data-kickoff-need="${n.id}" value="${esc(kd.extra_note)}" placeholder="e.g. Add keyboard shortcuts, dark glass cards, export to JSON…"></label>
          <div class="actions" style="justify-content:space-between;flex-wrap:wrap;gap:10px">
            <button type="submit" class="primary small">${icon('spark')} Approve Blueprint, UI Spec & Start Building ${icon('arrow')}</button>
            <button type="button" class="small ghost" data-action="open-redo-kickoff" data-need="${n.id}">Redo kickoff…</button>
          </div>
        </form>
      </article>`;
    }
    if (n.kind === 'direction') {
      const fullDir = p.draft || state.telemetry?.direction || '';
      return `<article class="decision">
        <span class="eyebrow inline">${icon('direction')} Direction approval</span>
        <h2>Approve project direction</h2>
        <p>Review the full direction brief below before starting autonomous work.</p>
        <div class="panel pad md-body" style="margin-top:14px;max-height:360px;overflow:auto;background:#1e1d1b">${renderMarkdown(fullDir || 'No direction text found.')}</div>
        <div class="actions">
          <button type="button" class="primary small" data-action="approve-direction">Approve direction ${icon('check')}</button>
          <button type="button" class="small" data-view="direction">Edit brief</button>
        </div>
      </article>`;
    }
    if (n.kind === 'ideas') {
      const liveMap = new Map(state.items.map(i => [i.id, i]));
      const batch = (p.ideas || []).filter(it => {
        if (state.approvedIds.has(it.id)) return false;
        const live = liveMap.get(it.id);
        return !live || ['idea', 'considering'].includes(live.status);
      });
      if (!batch.length) return '';
      return `<article class="decision">
        <div class="between">
          <div>
            <span class="eyebrow inline">${icon('spark')} Proposed wave · ${batch.length} new idea${batch.length === 1 ? '' : 's'}</span>
            <h2 style="margin-top:6px">Review proposed ideas</h2>
            <p>Approve all to queue them for planning, or expand below to pick individual ideas. Dismiss clears this batch without building them.</p>
          </div>
        </div>
        <div class="actions">
          <button type="button" class="primary small" data-action="approve-ideas-batch" data-need="${n.id}">Approve all (${batch.length}) ${icon('arrow')}</button>
          <button type="button" class="ghost small" data-action="dismiss-ideas-batch" data-need="${n.id}">Dismiss batch</button>
        </div>
        <details open style="margin-top:16px">
          <summary class="mono muted" style="cursor:pointer;font-size:11px">Show / hide ${batch.length} proposed ideas</summary>
          <div class="panel" style="margin-top:10px;background:#1e1d1b">
            ${batch.map(it => `<div class="feature-row" style="padding:12px 14px">
              <span class="id">${esc(it.id)}</span>
              <div>
                <button type="button" class="textbtn" data-action="open-feature-modal" data-id="${esc(it.id)}"><strong>${esc(it.title)}</strong></button>
                <small>Impact ${esc(it.impact || 'M')} · Effort ${esc(it.effort || 'S')} · ${esc(it.pillar || 'core')}</small>
              </div>
              <div class="actions" style="margin-top:0">
                <button type="button" class="small primary" data-action="approve-idea" data-id="${esc(it.id)}">Approve</button>
                <button type="button" class="small ghost" data-action="drop-idea" data-id="${esc(it.id)}">Drop</button>
              </div>
            </div>`).join('')}
          </div>
        </details>
      </article>`;
    }
    if (n.kind === 'failed') {
      const refRun = projectRuns().find(r => r.id === p.run);
      const hasBranch = Boolean(refRun?.branch);
      const msg = p.report || p.reason || 'This step paused and needs your decision.';
      const diag = p.diagnosis;
      const diagnosing = projectRuns().some(r => r.item === n.item && r.stage === 'diagnose' && activeRunStatus(r.status));
      const diagBlock = diag ? `<div class="panel pad" style="margin-top:14px;background:#1e1d1b;border-left:2px solid var(--blue)">
        <div class="between" style="margin-bottom:8px"><span class="eyebrow blue">Diagnosis · cause: ${esc(diag.cause || 'unknown')}</span>${tag('Planner analysis', 'blue')}</div>
        <p style="font-size:12px;color:var(--ink);line-height:1.7;margin-bottom:10px"><strong>What happened:</strong> ${esc(diag.explanation || '')}</p>
        <p style="font-size:12px;color:var(--quiet);line-height:1.7"><strong>Recommended next step:</strong> ${esc(diag.action || '')}</p>
      </div>` : '';
      return `<article class="decision"><span class="eyebrow inline">${icon('clock')} ${esc(p.stage === 'review' ? 'Review attention needed' : 'Run needs attention')}${refRun?.agent ? ` · ${esc(refRun.agent)}` : ''}${diagnosing ? ' · Diagnosing…' : ''}</span><h2><button type="button" class="textbtn" data-action="open-feature-modal" data-id="${esc(n.item || '')}">${esc(n.item || 'Task')}</button> — ${esc(refRun?.stage || p.stage || 'build')}</h2><p>${esc(msg)}</p>${diagBlock}<div class="actions">
        ${p.run ? `<button type="button" class="small subtle" data-action="open-run" data-id="${p.run}">View log & details</button>` : ''}
        ${p.run && hasBranch ? `<button type="button" class="${refRun?.status === 'waiting_review' ? 'primary' : 'small'} small" data-action="review-run" data-id="${p.run}">${refRun?.status === 'waiting_review' ? 'Review diff yourself' : 'Inspect diff'}</button>` : ''}
        ${n.item && hasBranch ? `<button type="button" class="small" data-action="preview-item" data-id="${esc(n.item)}">Try preview</button>` : ''}
        ${p.stage === 'review' && p.run ? `<button type="button" class="small" data-action="retry-review" data-id="${p.run}">Retry review</button>` : `<button type="button" class="${diag ? 'ghost' : 'small'} small" data-action="diagnose" data-need="${n.id}" ${diagnosing ? 'disabled' : ''}>${diagnosing ? 'Diagnosing & fixing…' : diag ? 'Re-diagnose & fix' : 'Diagnose & fix'}</button>`}
        <button type="button" class="primary small" data-action="answer-need" data-need="${n.id}" data-answer="retry">Retry</button>
        <button type="button" class="ghost small" data-action="answer-need" data-need="${n.id}" data-answer="park">Park</button>
      </div></article>`;
    }
    if (n.kind === 'stalled') {
      const refRun = projectRuns().find(r => r.id === p.run);
      const msg = p.reason || `No worker activity for ${Math.round(Number(p.idle_seconds || 0) / 60)}m.`;
      return `<article class="decision" style="border-left:2px solid var(--amber)"><span class="eyebrow inline amber">${icon('clock')} Stalled run · ${esc(p.stage || refRun?.stage || 'build')}${p.agent ? ` · ${esc(p.agent)}` : ''}</span><h2><button type="button" class="textbtn" data-action="open-feature-modal" data-id="${esc(n.item || '')}">${esc(n.item || 'Task')}</button> — idle watchdog</h2><p>${esc(msg)}</p><div class="actions">
        ${p.run ? `<button type="button" class="small subtle" data-action="open-run" data-id="${p.run}">Inspect live log</button>` : ''}
        <button type="button" class="primary small" data-action="answer-need" data-need="${n.id}" data-answer="retry">Retry</button>
        <button type="button" class="small danger" data-action="answer-need" data-need="${n.id}" data-answer="stop">Stop run</button>
        <button type="button" class="ghost small" data-action="answer-need" data-need="${n.id}" data-answer="dismiss">Keep waiting</button>
      </div></article>`;
    }
    if (n.kind === 'conflict') {
      const files = Array.isArray(p.files) ? p.files : [];
      const fileList = files.length ? `<div class="mono muted" style="font-size:11px;margin:8px 0">Conflicted files: ${esc(files.join(', '))}</div>` : '';
      return `<article class="decision" style="border-left:2px solid var(--amber)"><span class="eyebrow inline amber">${icon('branch')} Merge conflict · ${esc(p.branch || '')} &rarr; ${esc(p.target || 'main')}</span><h2><button type="button" class="textbtn" data-action="open-feature-modal" data-id="${esc(n.item || '')}">${esc(n.item || 'Task')}</button> — rebase needed</h2><p>${esc(p.reason || 'Branch conflicts with target branch.')}</p>${fileList}<div class="actions">
        ${p.run ? `<button type="button" class="small subtle" data-action="review-run" data-id="${p.run}">Inspect diff</button>` : ''}
        <button type="button" class="primary small" data-action="answer-need" data-need="${n.id}" data-answer="rebase_retry">Rebase &amp; resolve</button>
        <button type="button" class="ghost small" data-action="answer-need" data-need="${n.id}" data-answer="park">Park</button>
      </div></article>`;
    }
    if (n.kind === 'circuit_breaker') {
      return `<article class="decision" style="border-left:2px solid var(--red)"><span class="eyebrow inline red">${icon('shield')} Circuit breaker · ${esc(p.failures || 3)} consecutive failures</span><h2>Project auto-paused</h2><p>${esc(p.reason || 'Holt paused this project after repeated failures.')}</p><div class="actions">
        <button type="button" class="primary small" data-action="answer-need" data-need="${n.id}" data-answer="resume">Resume project</button>
        <button type="button" class="ghost small" data-action="answer-need" data-need="${n.id}" data-answer="dismiss">Dismiss</button>
      </div></article>`;
    }
    if (n.kind === 'budget_cap') {
      return `<article class="decision" style="border-left:2px solid var(--amber)"><span class="eyebrow inline amber">${icon('clock')} Daily spend cap · $${esc(String(p.spent_usd ?? 0))} / $${esc(String(p.cap_usd ?? 0))}</span><h2>New runs paused for today</h2><p>${esc(p.reason || 'Daily USD spend cap reached.')}</p><div class="actions">
        <button type="button" class="primary small" data-action="answer-need" data-need="${n.id}" data-answer="clear_cap">Clear daily cap</button>
        <button type="button" class="ghost small" data-action="answer-need" data-need="${n.id}" data-answer="dismiss">Keep cap</button>
      </div></article>`;
    }
    return `<article class="decision"><span class="eyebrow inline">${icon('spark')} ${esc(n.kind)}</span><h2>${esc(n.item || n.kind)}</h2><p>${esc(p.reason || p.version || JSON.stringify(p).slice(0, 180))}</p><div class="actions"><button type="button" class="primary small" data-action="answer-need" data-need="${n.id}" data-answer="approve">Approve</button><button type="button" class="ghost small" data-action="answer-need" data-need="${n.id}" data-answer="reject">Dismiss</button></div></article>`;
  }).join('') + ideas.map(i => `<article class="decision">
    <div class="between">
      <span class="eyebrow inline">${icon('spark')} Proposed idea · ${esc(i.id)}</span>
      <span class="mono muted">Impact ${esc(i.impact || 'M')} · Effort ${esc(i.effort || 'S')}</span>
    </div>
    <h2><button type="button" class="textbtn" data-action="open-feature-modal" data-id="${esc(i.id)}">${esc(i.title)}</button></h2>
    <div class="actions">
      <button type="button" class="primary small" data-action="approve-idea" data-id="${esc(i.id)}">Approve & build ${icon('arrow')}</button>
      <button type="button" class="small" data-action="open-feature-modal" data-id="${esc(i.id)}">Full details</button>
      <button type="button" class="ghost small" data-action="drop-idea" data-id="${esc(i.id)}">Not now</button>
    </div>
  </article>`).join('');

  const activePrepRuns = projectRuns().filter(r =>
    ['kickoff', 'blueprint', 'direction'].includes(r.stage) &&
    ['queued', 'starting', 'running', 'checking'].includes(r.status)
  );
  const prepCards = activePrepRuns.map(r => {
    const latestEv = (state.telemetry?.events || []).find(ev => ev.run === r.id && ev.detail);
    const snippet = latestEv ? String(latestEv.detail).replace(/^\[(think|tool:[^\]]+)\]\s*/, '').slice(0, 140) : (r.summary || 'Thinking…');
    return `<article class="decision" style="border-left:3px solid var(--blue)">
      <div class="between" style="gap:10px">
        <span class="eyebrow inline blue"><span class="dot blue live"></span> ${r.stage === 'kickoff' ? 'Designing Kickoff Proposal' : r.stage === 'blueprint' ? 'Writing Architecture Blueprint & UI Spec' : 'Drafting Direction'}</span>
        <span class="mono blue">${esc(r.agent || routeModel('plan'))} · <span data-live-since="${esc(r.started || '')}">${fmtDur(r.started, null)}</span></span>
      </div>
      <h2 style="margin-top:8px">${r.stage === 'kickoff' ? 'Architect is scoping your features, phases, and UI style…' : 'Architect is writing the full blueprint & UI spec…'}</h2>
      <p class="muted" style="margin-top:6px;font-size:12px">${esc(snippet)}</p>
      <div class="actions" style="margin-top:12px">
        <button type="button" class="small subtle" data-action="open-run" data-id="${r.id}">View live log ↗</button>
        <button type="button" class="small danger" data-action="stop-run" data-id="${r.id}">Cancel</button>
      </div>
    </article>`;
  }).join('');

  return pageHead('Next', 'Pending approvals, proposed ideas, and blocked runs that need your input.', tag(`${total} pending`, total ? 'amber' : ''))
    + `<div class="split">
        <section class="panel">${prepCards}${cards || (prepCards ? '' : '<div class="empty">You’re all caught up. Holt can keep working.</div>')}</section>
        <aside class="stack">
          <section class="panel pad">
            <h3 style="margin-bottom:14px">Recent factory activity</h3>
            ${events.map(e => `<div class="step">${icon(e.kind.includes('fail') ? 'clock' : 'check')}<div>${esc(e.detail || e.kind)}<small>${fmtTime(e.at)}</small></div></div>`).join('') || '<p class="muted" style="font-size:11px">No recent events yet.</p>'}
          </section>
          <div class="review-policy">
            <strong>You set the level of autonomy.</strong>
            Approve ideas yourself, fast-track low-risk green builds, and keep sensitive changes for your review.
            <button type="button" class="textbtn" style="margin-top:10px;font-size:11px" data-view="workflow">Customise your workflow ↗</button>
          </div>
        </aside>
      </div>`;
}

function renderPipelineItemChip(item, latestRun, colStage) {
  const shortTitle = item?.title || latestRun?.stage || 'Task';
  const status = latestRun?.status || item?.status || 'planned';
  const isLive = ['running', 'starting', 'checking'].includes(status);
  const needsOwner = ['failed', 'needs_owner'].includes(status);
  const tone = isLive ? 'live' : colStage === 'shipped' ? 'green' : needsOwner ? 'red' : status === 'queued' || status === 'waiting_review' ? 'amber' : '';
  const dotColor = isLive ? 'blue' : colStage === 'shipped' ? 'green' : needsOwner ? 'red' : 'amber';
  const openAction = latestRun && (isLive || colStage === 'building')
    ? `data-action="open-live-feature" data-id="${esc(item.id)}" data-run="${latestRun.id}"`
    : `data-action="open-feature-modal" data-id="${esc(item.id)}"`;
  return `<div class="run-chip ${tone}">
    <div class="run-chip-top">
      <span class="dot ${dotColor} ${isLive ? 'live' : ''}"></span>
      <button type="button" class="textbtn mono" style="min-height:18px" ${openAction}>${esc(item.id)}</button>
      ${status === 'queued' && latestRun ? `<button type="button" class="run-chip-act" data-action="start-run" data-id="${latestRun.id}">▶ Start</button>`
        : status === 'waiting_review' && latestRun ? `<button type="button" class="run-chip-act" data-action="review-run" data-id="${latestRun.id}">Review</button>`
        : needsOwner ? `<button type="button" class="run-chip-act" style="color:var(--red);border-color:#d16d6a66;background:#d16d6a14" data-view="next">Needs you</button>`
        : colStage === 'shipped' ? `<button type="button" class="run-chip-act" style="color:var(--green);border-color:#87a98755;background:#87a98714" data-action="preview-item" data-id="${esc(item.id)}">Try it</button>`
        : `<span style="margin-left:auto" ${isLive && latestRun?.started ? `class="blue" data-live-since="${esc(latestRun.started)}"` : ''}>${latestRun?.started ? fmtDur(latestRun.started, isLive ? null : latestRun.ended) : (latestRun ? `#${latestRun.id}` : '')}</span>`}
    </div>
    <button type="button" class="textbtn run-chip-title" style="min-height:20px" ${openAction} title="${esc(shortTitle)}">${esc(shortTitle)}</button>
    ${latestRun?.started ? `<div class="between mono muted" style="font-size:9.5px"><span>${esc(latestRun.agent || latestRun.stage || '')}</span><span ${isLive ? `class="blue" data-live-since="${esc(latestRun.started)}"` : ''}>${fmtDur(latestRun.started, isLive ? null : latestRun.ended)}</span></div>` : ''}
  </div>`;
}

function renderRuns() {
  const runs = projectRuns();
  const activeCount = runs.filter(r => ['running', 'starting', 'checking'].includes(r.status)).length;
  const maxW = state.config?.limits?.max_parallel_runs || 2;
  const reviews = (state.telemetry?.reviews || []).length;
  const passedReviews = (state.telemetry?.reviews || []).filter(r => r.passed).length;

  // One chip per feature item in its actual current stage (never duplicate internal plan/review/diagnose runs into Shipped).
  const buckets = { scheduling: [], planning: [], building: [], review: [], shipped: [] };
  // Include active/queued project-level @ runs (@research, @prioritise, @direction, @workflow, @blueprint) so no active worker is ever invisible.
  for (const r of runs.filter(x => x.item?.startsWith('@') && ['queued', 'starting', 'running', 'checking', 'failed', 'needs_owner'].includes(x.status))) {
    const label = { research: 'Discovering next wave', prioritise: 'Prioritising ideas', direction: 'Drafting direction', workflow: 'Analyzing project workflow', blueprint: 'Designing app blueprint & roadmap' }[r.stage] || r.stage;
    const synth = { id: r.item, title: label, status: r.status };
    if (r.status === 'queued') buckets.scheduling.push([synth, r]);
    else buckets.planning.push([synth, r]);
  }
  for (const item of state.items) {
    if (['parked', 'dropped'].includes(item.status)) continue;
    const iruns = runs.filter(r => r.item === item.id);
    const buildRuns = iruns.filter(r => r.stage === 'build');
    const latestBuild = buildRuns[0] || iruns[0] || null;
    if (['built', 'shipped'].includes(item.status)) {
      buckets.shipped.push([item, latestBuild]);
    } else if (iruns.some(r => r.status === 'waiting_review' || (r.stage === 'review' && activeRunStatus(r.status)))) {
      buckets.review.push([item, iruns.find(r => r.status === 'waiting_review' || r.stage === 'review') || latestBuild]);
    } else if (iruns.some(r => r.stage === 'build' && ['starting', 'running', 'checking', 'failed', 'needs_owner'].includes(r.status))) {
      buckets.building.push([item, buildRuns.find(r => ['starting', 'running', 'checking', 'failed', 'needs_owner'].includes(r.status)) || latestBuild]);
    } else if (iruns.some(r => r.stage === 'plan' && r.status !== 'merged' && r.status !== 'cancelled')) {
      buckets.planning.push([item, iruns.find(r => r.stage === 'plan')]);
    } else if (iruns.some(r => r.status === 'queued') || item.status === 'planned') {
      buckets.scheduling.push([item, iruns.find(r => r.status === 'queued') || latestBuild]);
    }
  }

  const cols = [
    ['Scheduling', 'scheduling', buckets.scheduling],
    ['Planning', 'planning', buckets.planning],
    ['Building', 'building', buckets.building],
    ['Review', 'review', buckets.review],
    ['Shipped', 'shipped', buckets.shipped],
  ];

  return pageHead('Runs', 'Click any run card to inspect live logs, diff, or preview.', `<button type="button" class="small subtle inline" data-action="toggle-project">${icon(isPaused() ? 'play' : 'pause')} ${isPaused() ? 'Resume' : 'Pause'}</button>`)
    + `<div class="summary-strip">
        <div><span class="eyebrow">Workers active</span><strong>${activeCount}<span class="muted" style="font-size:14px"> / ${maxW}</span></strong><small>Local machine capacity</small></div>
        <div><span class="eyebrow">Queued</span><strong>${buckets.scheduling.length}</strong><small>Waiting for dispatch</small></div>
        <div><span class="eyebrow">Reviews</span><strong>${passedReviews} / ${reviews}</strong><small>Passed focused reviews</small></div>
        <div><span class="eyebrow">Shipped</span><strong>${buckets.shipped.length}</strong><small>Merged to main</small></div>
      </div>
      <section class="runs-board" aria-label="Pipeline stages">
        ${cols.map(([label, key, list]) => `<div class="runs-col">
          <div class="runs-col-head"><span>${label}</span><span class="mono muted">${list.length}</span></div>
          <div class="runs-col-body">${list.length ? list.map(([it, r]) => renderPipelineItemChip(it, r, key)).join('') : '<span class="muted mono" style="padding:10px 4px;font-size:10px">—</span>'}</div>
        </div>`).join('')}
      </section>`;
}

function effectiveWindows(acct) {
  const pu = acct?.provider_usage;
  if (pu?.available === true && Array.isArray(pu.windows) && pu.windows.length) {
    return pu.windows
      .filter(w => Number.isFinite(w.used_percent))
      .map(w => ({
        name: w.name,
        pct: Math.min(100, Math.max(0, Math.round(w.used_percent))),
        reset: w.reset_unix ? new Date(w.reset_unix * 1000).toISOString() : null,
        live: true,
        source: pu.source || 'Live provider CLI',
      }));
  }
  return (acct?.windows || []).map(w => ({
    name: w.name,
    pct: w.capacity > 0 ? Math.min(100, Math.max(0, Math.round((w.used / w.capacity) * 100))) : 0,
    reset: w.reset || null,
    live: Boolean(w.learned),
    source: w.learned ? 'Learned from provider' : 'Holt-only estimate',
  }));
}

function renderWheel(acct) {
  let ticks = '';
  for (let i = 0; i < 60; i++) {
    const a = i * 6 * Math.PI / 180;
    const x = 110 + 94 * Math.sin(a), y = 110 - 94 * Math.cos(a), r = i % 5 === 0 ? 88 : 91;
    ticks += `<line x1="${x.toFixed(1)}" y1="${y.toFixed(1)}" x2="${(110 + r * Math.sin(a)).toFixed(1)}" y2="${(110 - r * Math.cos(a)).toFixed(1)}" stroke="${i % 5 === 0 ? '#777166' : '#464238'}" stroke-width="1"/>`;
  }
  const win = effectiveWindows(acct)[0];
  const pct = win ? win.pct : 0;
  const shown = state.left ? 100 - pct : pct;
  const label = win ? `${win.name.toUpperCase()} WINDOW` : 'NO WINDOW DATA';
  const suffix = win?.live ? ' · LIVE' : ' · ESTIMATE';
  return `<svg class="wheel" viewBox="0 0 220 220" role="img" aria-label="${esc(acct?.name || 'Account')}: ${shown}% ${state.left ? 'remaining' : 'used'}">
    <circle cx="110" cy="110" r="103" fill="none" stroke="#3c3932"/>${ticks}
    <circle cx="110" cy="110" r="76" fill="none" stroke="#36342e" stroke-width="9"/>
    <circle cx="110" cy="110" r="76" fill="none" stroke="#79accb" stroke-width="9" stroke-dasharray="${(pct * 4.775).toFixed(1)} 478" transform="rotate(-90 110 110)"/>
    <circle cx="110" cy="110" r="59" fill="none" stroke="#464138" stroke-width="1" stroke-dasharray="2 4"/>
    <text x="110" y="107" text-anchor="middle" class="big">${shown}%</text>
    <text x="110" y="127" text-anchor="middle" class="sub">${state.left ? 'REMAINING' : 'USED'}${suffix}</text>
    <text x="110" y="149" text-anchor="middle">${esc(label)}</text>
    <text x="110" y="16" text-anchor="middle">00</text><text x="204" y="113" text-anchor="middle">06</text>
    <text x="110" y="211" text-anchor="middle">12</text><text x="15" y="113" text-anchor="middle">18</text>
  </svg>`;
}

function modelColor(name) {
  const n = String(name || '').toLowerCase();
  if (n.includes('antigravity') || n.includes('gemini')) return '#60a5fa';
  if (n.includes('deepseek')) return '#34d399';
  if (n.includes('muse') || n.includes('glimmer')) return '#f472b6';
  if (n.includes('codex') || n.includes('openai') || n.includes('gpt')) return '#f59e0b';
  if (n.includes('claude')) return '#c084fc';
  if (n.includes('qwen')) return '#2dd4bf';
  if (n.includes('llama') || n.includes('mistral')) return '#fb7185';
  return '#a3a3a3';
}

function renderUsage() {
  const accounts = state.telemetry?.accounts || [];
  const samples = state.telemetry?.samples || [];
  const cutoff = Date.now() - state.period * 86400 * 1000;
  const filtered = samples.filter(s => !s.at || new Date(s.at).getTime() >= cutoff);
  const totalInput = filtered.reduce((n, s) => n + (s.input || 0), 0);
  const totalOutput = filtered.reduce((n, s) => n + (s.output || 0), 0);
  const totalTokens = totalInput + totalOutput;
  const totalCost = filtered.reduce((n, s) => n + (s.cost || 0), 0);
  const distinctRuns = new Set(filtered.map(s => s.run).filter(Boolean)).size;
  const routeStats = state.telemetry?.route_stats || [];

  const usageKey = s => (s.model && String(s.model).trim()) || s.account || 'unknown';
  const acctTotals = new Map();
  const modelTotals = new Map();
  const modelNames = new Set();
  for (const a of accounts) {
    if (Array.isArray(a.agents)) {
      for (const ag of a.agents) {
        const agCfg = state.config?.agents?.[ag];
        if (agCfg && Array.isArray(agCfg.models) && agCfg.models.length) {
          for (const m of agCfg.models) modelNames.add(m);
        } else {
          modelNames.add(ag);
        }
      }
    }
  }
  for (const s of filtered) {
    const akey = s.account || 'unknown';
    const curA = acctTotals.get(akey) || { input: 0, output: 0, cost: 0, runs: new Set() };
    curA.input += s.input || 0;
    curA.output += s.output || 0;
    curA.cost += s.cost || 0;
    if (s.run) curA.runs.add(s.run);
    acctTotals.set(akey, curA);

    const mkey = usageKey(s);
    modelNames.add(mkey);
    const curM = modelTotals.get(mkey) || { input: 0, output: 0, cost: 0, runs: new Set() };
    curM.input += s.input || 0;
    curM.output += s.output || 0;
    curM.cost += s.cost || 0;
    if (s.run) curM.runs.add(s.run);
    modelTotals.set(mkey, curM);
  }
  const activeModels = [...modelNames].filter(m => m !== 'unknown' || modelTotals.has('unknown'));

  const bucketCount = Math.min(state.period === 1 ? 12 : state.period, 14);
  const spanMs = state.period * 86400 * 1000;
  const bucketMs = spanMs / bucketCount;
  const nowMs = Date.now();
  const buckets = Array.from({ length: bucketCount }, (_, idx) => {
    const startMs = nowMs - spanMs + idx * bucketMs;
    const d = new Date(startMs);
    const label = state.period === 1
      ? d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
      : d.toLocaleDateString([], { month: 'short', day: 'numeric' });
    return { label, total: 0, byModel: {} };
  });
  for (const s of filtered) {
    const t = s.at ? new Date(s.at).getTime() : nowMs;
    const age = Math.max(0, nowMs - t);
    const idx = Math.min(bucketCount - 1, Math.max(0, Math.floor((1 - age / spanMs) * bucketCount)));
    const tok = (s.input || 0) + (s.output || 0);
    const m = usageKey(s);
    buckets[idx].total += tok;
    buckets[idx].byModel[m] = (buckets[idx].byModel[m] || 0) + tok;
  }
  const maxB = Math.max(1, ...buckets.map(b => b.total));

  const stageOrder = ['build', 'blueprint', 'plan', 'review', 'kickoff', 'research', 'copilot'];
  const stageMap = new Map();
  for (const s of filtered) {
    const st = String(s.stage || 'build').toLowerCase();
    const cur = stageMap.get(st) || { stage: st, total: 0, input: 0, output: 0, runs: new Set(), byModel: {} };
    const tok = (s.input || 0) + (s.output || 0);
    const m = usageKey(s);
    cur.total += tok;
    cur.input += s.input || 0;
    cur.output += s.output || 0;
    if (s.run) cur.runs.add(s.run);
    cur.byModel[m] = (cur.byModel[m] || 0) + tok;
    stageMap.set(st, cur);
  }
  const stageRows = [...stageMap.values()].sort((a, b) => {
    const ia = stageOrder.indexOf(a.stage);
    const ib = stageOrder.indexOf(b.stage);
    if (ia !== -1 && ib !== -1) return ia - ib;
    if (ia !== -1) return -1;
    if (ib !== -1) return 1;
    return b.total - a.total;
  });

  return pageHead('Usage', 'Live model clocks, allowances, per-model token activity, and stage breakdown.', `<div class="periods" aria-label="Usage period">${[1, 7, 30].map(n => `<button type="button" class="${state.period === n ? 'selected' : ''}" data-period="${n}" aria-pressed="${state.period === n}">${n === 1 ? 'Today' : `${n} days`}</button>`).join('')}</div>`)
    + `<div class="between" style="margin-bottom:12px">
        <span class="eyebrow">Your usage clock · all connected models</span>
        <span class="mono muted" style="font-size:10px">API SPEND (${state.period}D): $${totalCost.toFixed(2)}</span>
      </div>
      <div class="usage-clocks-grid">${accounts.map(a => {
        const tot = acctTotals.get(a.name) || { input: 0, output: 0, cost: 0, runs: new Set() };
        const color = modelColor(a.name);
        const reservePct = Math.round((a.reserve ?? 0) * 100);
        return `<article class="panel usage-model-card">
          <div class="usage-model-wheel">${renderWheel(a)}</div>
          <div class="usage-model-meta">
            <div class="flex" style="gap:7px;align-items:center;justify-content:center">
              <span class="model-swatch" style="background:${color}"></span>
              <strong style="font-size:15px">${esc(a.name)}</strong>
            </div>
            <small class="muted" style="font-size:11.5px">${esc((a.agents || []).join(', ') || a.billing || 'account')}${a.provider_usage?.plan ? ` · ${esc(a.provider_usage.plan)}` : ''}</small>
          </div>
          <div class="usage-model-stats">
            <div><small>Tokens (${state.period}d)</small><strong>${fmtNum(tot.input + tot.output)}</strong></div>
            <div><small>Runs</small><strong>${tot.runs.size}</strong></div>
            <div><small>In / Out</small><strong>${fmtNum(tot.input)} / ${fmtNum(tot.output)}</strong></div>
            <div><small>${tot.cost > 0 ? 'API spend' : 'Reserve'}</small><strong>${tot.cost > 0 ? `$${tot.cost.toFixed(3)}` : `${reservePct}%`}</strong></div>
          </div>
        </article>`;
      }).join('') || '<div class="panel pad empty">Connect a model in Models to track usage.</div>'}</div>
      <div class="between" style="margin:22px 0 12px"><h2 style="font-size:14px">Connected allowances</h2><div class="periods">${[false, true].map(v => `<button type="button" data-allowance="${v}" class="${state.left === v ? 'selected' : ''}" aria-pressed="${state.left === v}">${v ? 'Remaining' : 'Used'}</button>`).join('')}</div></div>
      <div class="allowances">${accounts.map(a => {
        const wins = effectiveWindows(a);
        const live = a.provider_usage?.available === true;
        const color = modelColor(a.name);
        return `<article class="panel allowance">
          <div class="provider"><span class="letter" style="border-color:${color}66;color:${color}">${esc(a.name.slice(0, 1).toUpperCase())}</span><div><strong>${esc(a.name)}</strong><small>${esc((a.agents || []).join(', ') || a.billing || 'account')}${a.provider_usage?.plan ? ` · ${esc(a.provider_usage.plan)}` : ''}</small></div></div>
          ${wins.map(w => {
            const val = state.left ? 100 - w.pct : w.pct;
            return `<div class="meter-label"><span>${esc(w.name)} window</span><strong>${val}% ${state.left ? 'left' : 'used'}</strong></div><div class="meter ${w.live ? 'blue' : ''}"><i style="width:${val}%;background:${color}"></i></div><span class="meter-note">${esc(w.source)}${w.reset ? ` · resets ${fmtTime(w.reset)}` : ''}</span>`;
          }).join('') || '<span class="meter-note">Uncapped / pay-as-you-go API</span>'}
          <footer>${live ? esc(a.provider_usage.source || 'Live CLI provider reading') : esc(a.provider_usage?.reason || 'Holt-only accounting')}</footer>
        </article>`;
      }).join('') || '<div class="panel pad empty">Connect a model in Models to track allowances.</div>'}</div>
      <div class="summary-strip" style="margin-top:18px">
        <div><span class="eyebrow">Runs with usage</span><strong>${distinctRuns}</strong><small>In selected period</small></div>
        <div><span class="eyebrow">Input tokens</span><strong>${fmtNum(totalInput)}</strong><small>Context + prompts</small></div>
        <div><span class="eyebrow">Output tokens</span><strong>${fmtNum(totalOutput)}</strong><small>Generated responses</small></div>
        <div><span class="eyebrow">API cost</span><strong>$${totalCost.toFixed(2)}</strong><small>Excludes subscriptions</small></div>
      </div>
      <div class="split">
        <section class="panel pad">
          <div class="between" style="flex-wrap:wrap;gap:8px">
            <h3>Token activity by model</h3>
            <div class="chart-legend">${activeModels.map(m => {
              const t = modelTotals.get(m);
              const sum = t ? t.input + t.output : 0;
              return `<span class="legend-item" data-legend-model="${esc(m)}" title="Hover to highlight ${esc(m)}"><i style="background:${modelColor(m)}"></i>${esc(modelDisplayName(m))} <span class="mono muted">${fmtNum(sum)}</span></span>`;
            }).join('')}</div>
          </div>
          <div class="usage-chart stacked" role="img" aria-label="Token activity by model">${buckets.map(b => {
            const pct = b.total > 0 ? Math.max(4, Math.round((b.total / maxB) * 100)) : 0;
            const entries = Object.entries(b.byModel).filter(([, v]) => v > 0).sort((a, c) => c[1] - a[1]);
            const segs = entries.map(([m, v]) => {
              const share = Math.max(3, Math.round((v / Math.max(1, b.total)) * 100));
              const col = modelColor(m);
              return `<span class="usage-seg" data-seg-model="${esc(m)}" data-seg-tokens="${v}" style="height:${share}%;background:${col};color:${col}"></span>`;
            }).join('');
            const tipRows = entries.length
              ? entries.map(([m, v]) => `<div class="tip-row" data-tip-model="${esc(m)}"><span class="flex" style="gap:5px"><i style="background:${modelColor(m)}"></i>${esc(modelDisplayName(m))}</span><strong class="mono">${fmtNum(v)}</strong></div>`).join('')
              : '<div class="muted" style="font-size:10px">No activity</div>';
            return `<div class="usage-bar-col" tabindex="0">
              <div class="usage-tooltip">
                <div class="tip-head"><span>${esc(b.label)}</span><strong class="mono">${fmtNum(b.total)}</strong></div>
                ${tipRows}
              </div>
              <div class="usage-bar-stack ${b.total === 0 ? 'is-empty' : ''}" style="height:${pct}%">${segs}</div>
            </div>`;
          }).join('')}</div>
          <div class="chart-days"><span>${esc(buckets[0]?.label || 'START')}</span><span>${esc(buckets[Math.floor(buckets.length / 2)]?.label || 'MID')}</span><span>NOW</span></div>
        </section>
        <section class="panel pad">
          <div class="between" style="margin-bottom:12px">
            <h3>Breakdown by stage</h3>
            <span class="mono muted">${fmtNum(totalTokens)} TOTAL</span>
          </div>
          ${stageRows.length ? `<div class="stage-breakdown">${stageRows.map(row => {
            const pct = totalTokens ? Math.round((row.total / totalTokens) * 100) : 0;
            const modelEntries = Object.entries(row.byModel).filter(([, v]) => v > 0).sort((a, b) => b[1] - a[1]);
            return `<div class="stage-row">
              <div class="between" style="margin-bottom:5px">
                <div class="flex" style="gap:8px;align-items:center">
                  <strong style="text-transform:capitalize;font-size:12.5px">${esc(row.stage)}</strong>
                  <span class="mono muted" style="font-size:10px">${row.runs.size} run${row.runs.size === 1 ? '' : 's'}</span>
                </div>
                <span class="mono" style="font-size:11.5px">${fmtNum(row.total)} <span class="muted">(${pct}%)</span></span>
              </div>
              <div class="stage-bar">${modelEntries.map(([m, v]) => `<span style="width:${Math.max(2, (v / Math.max(1, row.total)) * 100)}%;background:${modelColor(m)}" title="${esc(m)}: ${fmtNum(v)}"></span>`).join('')}</div>
              <div class="stage-models">${modelEntries.map(([m, v]) => `<span class="stage-model-chip"><i style="background:${modelColor(m)}"></i>${esc(m)}: <strong class="mono">${fmtNum(v)}</strong></span>`).join('')}</div>
            </div>`;
          }).join('')}</div>` : '<p class="muted" style="font-size:12px">No stage usage recorded in this period.</p>'}
        </section>
      </div>
      <section class="panel section-space" style="overflow:hidden">
        <div class="panel-head"><h3>First-pass rate by stage &amp; model</h3></div>
        <table class="usage-table"><thead><tr><th>Stage / Model</th><th>Runs</th><th>1st-pass</th><th>Input</th><th>Output</th><th>Total</th></tr></thead><tbody>
          ${routeStats.map(s => `<tr><td><strong style="text-transform:capitalize">${esc(s.stage)}</strong> · ${esc(s.agent)}</td><td>${s.runs}</td><td>${s.runs ? Math.round((s.first_pass / s.runs) * 100) : 0}%</td><td class="mono">${fmtNum(s.input || 0)}</td><td class="mono">${fmtNum(s.output || 0)}</td><td class="mono">${fmtNum((s.input || 0) + (s.output || 0))}</td></tr>`).join('') || '<tr><td colspan="6" class="muted">No completed runs recorded yet.</td></tr>'}
        </tbody></table>
      </section>`;
}

function parseMarkdownSections(md) {
  const lines = String(md || '').replace(/\r\n/g, '\n').split('\n');
  const sections = [];
  let curTitle = '';
  let curLines = [];
  for (const line of lines) {
    const h = line.trim().match(/^#{1,3}\s+(.+)$/);
    if (h) {
      if (curTitle || curLines.some(l => l.trim())) {
        sections.push({ title: curTitle || 'Overview', body: curLines.join('\n').trim() });
      }
      curTitle = h[1].trim();
      curLines = [];
    } else {
      curLines.push(line);
    }
  }
  if (curTitle || curLines.some(l => l.trim())) {
    sections.push({ title: curTitle || 'Overview', body: curLines.join('\n').trim() });
  }
  return sections.filter(s => s.body || s.title);
}

function renderStructuredBlueprint(bp) {
  const sections = parseMarkdownSections(bp);
  const roadmapItems = state.items.filter(i => !['parked', 'dropped'].includes(i.status));
  return `
    ${roadmapItems.length ? `
      <div class="spec-card" style="margin-top:12px">
        <div class="between" style="margin-bottom:8px">
          <span class="mono blue" style="font-size:10px">ROADMAP FEATURES (${roadmapItems.length})</span>
          <span class="mono muted" style="font-size:10px">CLICK TO OPEN</span>
        </div>
        <div class="stack" style="gap:6px">
          ${roadmapItems.map((it, idx) => {
            const st = itemStage(it);
            const ver = itemVersion(it);
            const tone = st === 'ready' || st === 'shipped' ? 'green' : st === 'building' || st === 'reviewing' ? 'blue' : 'amber';
            return `<button type="button" class="bp-feature-row" data-feature="${esc(it.id)}">
              <span class="mono muted">Phase ${idx + 1} · ${esc(it.id)}${ver > 1 ? ` v${ver}` : ''}</span>
              <strong>${esc(it.title)}</strong>
              ${tag(stageLabel(st), tone)}
            </button>`;
          }).join('')}
        </div>
      </div>` : ''}
    <div data-scroll-key="bp-sections" class="stack" style="gap:10px;margin-top:12px;max-height:420px;overflow-y:auto">
      ${sections.map(sec => {
        const phaseMatch = sec.title.match(/^(Phase\s*\d+)\s*[:\-–—]?\s*(.*)$/i);
        return `<div class="spec-card">
          <div class="flex" style="gap:8px;margin-bottom:8px;flex-wrap:wrap">
            ${phaseMatch ? `<span class="tag blue">${esc(phaseMatch[1].toUpperCase())}</span><strong>${esc(phaseMatch[2] || sec.title)}</strong>` : `<strong>${esc(sec.title)}</strong>`}
          </div>
          ${sec.body ? `<div class="md-body" style="font-size:12.5px">${renderMarkdown(sec.body)}</div>` : ''}
        </div>`;
      }).join('')}
    </div>
    <details data-details-key="raw-blueprint" style="margin-top:10px"><summary class="mono muted" style="cursor:pointer;font-size:10px">View raw .factory/blueprint.md</summary><pre data-scroll-key="bp-raw" class="code" style="margin-top:8px;max-height:240px;overflow:auto;white-space:pre-wrap;word-break:break-word">${esc(bp)}</pre></details>
  `;
}

function renderStructuredUiSpec(uiSpec) {
  const sections = parseMarkdownSections(uiSpec);
  const hexes = [...new Set((String(uiSpec).match(/#[0-9a-fA-F]{6}\b/g) || []).slice(0, 12))];
  return `
    ${hexes.length ? `
      <div class="swatch-strip" style="margin-top:12px">
        ${hexes.map(hex => `<button type="button" class="swatch-chip" data-action="copy-text" data-copy="${esc(hex)}" title="Click to copy ${esc(hex)}"><span class="swatch-dot" style="background:${esc(hex)}"></span><span class="mono">${esc(hex)}</span></button>`).join('')}
      </div>` : ''}
    <div data-scroll-key="ui-spec-sections" class="stack" style="gap:10px;margin-top:12px;max-height:380px;overflow-y:auto">
      ${sections.map(sec => `<div class="spec-card">
        <div style="margin-bottom:8px"><strong>${esc(sec.title)}</strong></div>
        ${sec.body ? `<div class="md-body" style="font-size:12.5px">${renderMarkdown(sec.body)}</div>` : ''}
      </div>`).join('')}
    </div>
    <details data-details-key="raw-ui-spec" style="margin-top:10px"><summary class="mono muted" style="cursor:pointer;font-size:10px">View raw .factory/ui-spec.md</summary><pre data-scroll-key="ui-spec-raw" class="code" style="margin-top:8px;max-height:240px;overflow:auto;white-space:pre-wrap;word-break:break-word">${esc(uiSpec)}</pre></details>
  `;
}

function renderDirection() {
  const text = state.directionDraft ?? (state.telemetry?.direction || '');
  const pending = projectNeeds().some(n => n.kind === 'direction');
  const bp = state.telemetry?.blueprint || '';
  const uiSpec = state.telemetry?.ui_spec || '';
  const codebaseMap = state.telemetry?.codebase_map || '';
  const mem = state.memoryDraft ?? (state.telemetry?.memory || '');
  const gmem = state.globalMemoryDraft ?? (state.telemetry?.global_memory || '');
  const bpRunning = projectRuns().some(r => r.stage === 'blueprint' && activeRunStatus(r.status));
  const evolveRunning = projectRuns().some(r => r.stage === 'evolve' && activeRunStatus(r.status));
  const roadmapItems = state.items.filter(i => !['parked', 'dropped'].includes(i.status));
  const uiSections = uiSpec ? parseMarkdownSections(uiSpec) : [];
  const uiHexes = uiSpec ? [...new Set((String(uiSpec).match(/#[0-9a-fA-F]{6}\b/g) || []).slice(0, 10))] : [];
  const uiLead = uiSections.find(s => /aesthetic|direction|visual|overview/i.test(s.title))?.body || uiSections[0]?.body || '';
  const uiSummary = uiLead.replace(/```[\s\S]*?```/g, '').replace(/[#*_`]/g, '').replace(/\s+/g, ' ').trim().slice(0, 320);

  return pageHead('Direction', 'The project brief, living blueprint, UI spec, and learned rules guiding every run.', `<button type="button" class="small subtle inline" data-action="evolve-blueprint" ${evolveRunning ? 'disabled' : ''} title="Sync blueprint, UI spec & direction with the real shipped codebase">${icon('spark')} ${evolveRunning ? 'Evolving…' : 'Evolve blueprint'}</button><button type="button" class="small subtle inline" data-action="analyze-blueprint" ${bpRunning ? 'disabled' : ''}>${icon('spark')} ${bpRunning ? 'Analyzing…' : 'Analyze blueprint'}</button><button type="button" class="small subtle inline" data-action="draft-direction">${icon('direction')} Draft brief</button>${pending ? `<button type="button" class="small primary" data-action="approve-direction">Approve direction</button>` : ''}`)
    + `<div class="stack" style="gap:18px">
        <section class="panel pad">
          <h2>Project brief</h2>
          <p class="quiet" style="font-size:12px;margin-top:6px">Vision, pillars, what to build now, and what never to do.</p>
          <form id="direction-form">
            <label class="sr-only" for="direction-text">Project direction</label>
            <textarea id="direction-text" class="editor" style="min-height:320px" required>${esc(text)}</textarea>
            <div class="flex" style="margin-top:14px">
              <button type="submit" class="primary small">Save direction</button>
              <span class="muted" style="font-size:11px">Editing pauses the project until approved.</span>
            </div>
          </form>
        </section>
        <section class="panel pad">
          <div class="between">
            <h2>Blueprint &amp; roadmap</h2>
            ${bp ? `<button type="button" class="copy-btn" data-action="copy-text" data-copy="${esc(bp)}">Copy</button>` : ''}
          </div>
          ${roadmapItems.length ? `<div class="stack" style="gap:6px;margin-top:12px">${roadmapItems.map((it, idx) => {
            const st = itemStage(it);
            const ver = itemVersion(it);
            const tone = st === 'ready' || st === 'shipped' ? 'green' : st === 'building' || st === 'reviewing' ? 'blue' : 'amber';
            return `<button type="button" class="bp-feature-row" data-feature="${esc(it.id)}">
              <span class="mono muted">Phase ${idx + 1} · ${esc(it.id)}${ver > 1 ? ` v${ver}` : ''}</span>
              <strong>${esc(it.title)}</strong>
              ${tag(stageLabel(st), tone)}
            </button>`;
          }).join('')}</div>` : ''}
          ${bp ? `<details data-details-key="dir-blueprint" style="margin-top:12px">
            <summary class="mono muted" style="cursor:pointer;font-size:11px">Full architecture blueprint (.factory/blueprint.md)</summary>
            ${renderStructuredBlueprint(bp)}
          </details>` : `<p class="muted" style="font-size:12px;margin-top:10px">${bpRunning ? 'Planner is writing the architecture blueprint and feature roadmap…' : 'Click “Analyze blueprint” to map this repo and propose features.'}</p>`}
        </section>
        ${uiSpec ? `<section class="panel pad">
          <div class="between">
            <h2>UI Design Spec</h2>
            <button type="button" class="copy-btn" data-action="copy-text" data-copy="${esc(uiSpec)}">Copy</button>
          </div>
          ${uiSummary ? `<p class="quiet" style="font-size:12.5px;margin-top:10px;line-height:1.6">${esc(uiSummary)}${uiSummary.length >= 320 ? '…' : ''}</p>` : ''}
          ${uiHexes.length ? `<div class="swatch-strip" style="margin-top:12px">${uiHexes.map(hex => `<button type="button" class="swatch-chip" data-action="copy-text" data-copy="${esc(hex)}" title="Click to copy ${esc(hex)}"><span class="swatch-dot" style="background:${esc(hex)}"></span><span class="mono">${esc(hex)}</span></button>`).join('')}</div>` : ''}
          <details data-details-key="dir-ui-spec" style="margin-top:12px">
            <summary class="mono muted" style="cursor:pointer;font-size:11px">Full UI tokens &amp; component spec (.factory/ui-spec.md)</summary>
            ${renderStructuredUiSpec(uiSpec)}
          </details>
        </section>` : ''}
        ${codebaseMap ? `<details data-details-key="dir-codebase-map" class="panel">
          <summary style="padding:16px 20px;cursor:pointer;font-size:13px;font-weight:500">Living codebase map &amp; live CSS tokens <span class="muted" style="font-size:11px;font-weight:400;margin-left:8px">Auto-refreshed after every merged build (.factory/codebase-map.md)</span></summary>
          <div class="pad" style="padding-top:4px">
            <div class="between" style="margin-bottom:8px">
              <span class="quiet" style="font-size:11.5px">Injected into every planner, builder, and reviewer run so new waves stay on theme and avoid hot-file merge conflicts.</span>
              <button type="button" class="copy-btn" data-action="copy-text" data-copy="${esc(codebaseMap)}">Copy</button>
            </div>
            <pre data-scroll-key="codebase-map-raw" class="code" style="max-height:320px;overflow:auto;white-space:pre-wrap;word-break:break-word">${esc(codebaseMap)}</pre>
          </div>
        </details>` : ''}
        <details data-details-key="dir-project-memory" class="panel">
          <summary style="padding:16px 20px;cursor:pointer;font-size:13px;font-weight:500">Project memory <span class="muted" style="font-size:11px;font-weight:400;margin-left:8px">Auto-learned rules and review catches for this repo</span></summary>
          <div class="pad" style="padding-top:4px">
            <form id="memory-form">
              <label class="sr-only" for="memory-text">Project memory</label>
              <textarea id="memory-text" name="memory" rows="4" style="width:100%" placeholder="- Prefer dark minimal UI with crisp borders">${esc(mem)}</textarea>
              <div class="flex" style="margin-top:10px">
                <button type="submit" class="small subtle">Save memory</button>
              </div>
            </form>
          </div>
        </details>
        <details data-details-key="dir-global-memory" class="panel">
          <summary style="padding:16px 20px;cursor:pointer;font-size:13px;font-weight:500">Global memory <span class="muted" style="font-size:11px;font-weight:400;margin-left:8px">Personal coding &amp; UI standards shared across all projects</span></summary>
          <div class="pad" style="padding-top:4px">
            <form id="global-memory-form">
              <label class="sr-only" for="global-memory-text">Global user memory</label>
              <textarea id="global-memory-text" name="global_memory" rows="4" style="width:100%" placeholder="- Keep functions small and readable">${esc(gmem)}</textarea>
              <div class="flex" style="margin-top:10px">
                <button type="submit" class="small subtle">Save global memory</button>
              </div>
            </form>
          </div>
        </details>
      </div>`;
}

function renderWorkflow() {
  const wf = state.telemetry?.workflow || { profile: 'auto', default_recipe: 'fast', keep_code_on_retry: true, preview_before_release: true, merge_low_risk_after_checks: true, review_failure_policy: 'retry_keep_code' };
  const rev = state.telemetry?.review_config || { timeout_seconds: 120, fast_track_low_risk: true, mode: 'blocker_only', max_fix_rounds: 1 };
  const maxW = state.config?.limits?.max_parallel_runs || 2;
  const overnightHeal = Boolean(state.config?.limits?.overnight_auto_heal);
  const overnightWaves = Number(state.config?.limits?.overnight_max_waves ?? 0);
  const curReviewMode = rev.mode || 'blocker_only';
  const curMaxRounds = Number(rev.max_fix_rounds ?? 1);
  const researchOn = Boolean(state.telemetry?.research_config);
  const detected = state.telemetry?.detected_profile || 'web';
  const activeProfile = wf.profile === 'auto' ? detected : wf.profile;
  const wfText = state.workflowDraft ?? (state.telemetry?.workflow_prompt || '');
  const saved = Boolean(state.telemetry?.workflow_prompt_saved);
  const curRecipe = wf.default_recipe || 'fast';
  const curTimeout = Number(rev.timeout_seconds ?? 120);
  const curAutonomy = state.config?.autonomy || 'split';

  const analyzing = projectRuns().some(r => r.stage === 'workflow' && activeRunStatus(r.status));
  const modeLabel = curRecipe === 'straight' ? 'Straight through' : curRecipe === 'careful' ? 'Detailed review' : 'Fast-track (1 review)';
  return pageHead(
    'Workflow',
    'Smart planner scopes the blueprint & UI shell; fast workhorse implements and ships cleanly.',
    tag(modeLabel, 'blue')
  )
    + `<section class="panel pad">
        <div class="workflow-line" style="margin-top:0">${['Scope', 'Build', 'Local checks', curRecipe === 'straight' ? 'Auto-merge' : curRecipe === 'careful' ? 'Full review' : '1 Focused review', 'Preview'].map((s, i) => `${i ? '<span class="wf-edge"></span>' : ''}<div class="workflow-stage"><span class="circle">${i === 4 ? icon('external') : i === 2 ? icon('check') : String(i + 1).padStart(2, '0')}</span>${s}<small>${[modelDisplayName(routeModel('plan')), modelDisplayName(routeModel('build')), 'LOCAL RUNNER', curRecipe === 'straight' ? 'FAST-TRACK' : modelDisplayName(routeModel('review')), 'YOU'][i]}</small></div>`).join('')}</div>
      </section>
      <div class="split section-space">
        <section class="panel pad">
          <h3 style="margin-bottom:4px">Execution &amp; review</h3>
          <div class="setting-row stacked">
            <div><strong>Review & merge mode</strong><small>How features ship after local checks pass.</small></div>
            <div class="seg-group" role="group" aria-label="Review and merge mode">
              ${[['straight', 'Straight'], ['fast', 'Fast-track'], ['careful', 'Detailed']].map(([v, l]) => `<button type="button" class="seg-btn ${curRecipe === v ? 'active' : ''}" data-wf-recipe="${v}">${l}</button>`).join('')}
            </div>
          </div>
          <div class="setting-row stacked">
            <div><strong>Review depth</strong><small>Blocker-only skips nitpicks; Phase-end reviews once per wave; Skip w/ E2E trusts green Chrome tests.</small></div>
            <div class="seg-group" role="group" aria-label="Review depth">
              ${[['blocker_only', 'Blocker-only'], ['phase_end', 'Phase-end'], ['skip_when_e2e_passes', 'Skip w/ E2E'], ['strict', 'Strict']].map(([v, l]) => `<button type="button" class="seg-btn ${curReviewMode === v ? 'active' : ''}" data-wf-review-mode="${v}">${l}</button>`).join('')}
            </div>
          </div>
          <div class="setting-row stacked">
            <div><strong>Max review fix rounds</strong><small>Cap review → rebuild loops per feature so models never spin on polish.</small></div>
            <div class="seg-group" role="group" aria-label="Max review fix rounds">
              ${[[1, '1 round (default)'], [2, '2 rounds']].map(([v, l]) => `<button type="button" class="seg-btn ${curMaxRounds === v ? 'active' : ''}" data-wf-max-rounds="${v}">${l}</button>`).join('')}
            </div>
          </div>
          <div class="setting-row stacked">
            <div><strong>Review time budget</strong><small>Escalate stalled reviews instead of waiting forever.</small></div>
            <div class="seg-group" role="group" aria-label="Review time budget">
              ${[[120, '2m'], [300, '5m'], [600, '10m'], [0, 'Off']].map(([v, l]) => `<button type="button" class="seg-btn ${curTimeout === v ? 'active' : ''}" data-wf-timeout="${v}">${l}</button>`).join('')}
            </div>
          </div>
          <div class="setting-row"><div><strong>Keep completed code on retry</strong><small>Retry a failed check or review without discarding work.</small></div>${toggle('Keep code on retry', wf.keep_code_on_retry, 'keep_code_on_retry')}</div>
          <div class="setting-row"><div><strong>Preview before release</strong><small>Offer one-click live dev server preview before shipping.</small></div>${toggle('Preview before release', wf.preview_before_release, 'preview_before_release')}</div>
        </section>
        <section class="panel pad">
          <h3 style="margin-bottom:4px">Autonomy &amp; concurrency</h3>
          <div class="setting-row stacked">
            <div><strong>Autonomy mode</strong><small>Full runs unattended next-wave discovery; Split waits for your approval.</small></div>
            <div class="seg-group" role="group" aria-label="Autonomy mode">
              ${[['full', 'Full (auto)'], ['split', 'Split (manual)']].map(([v, l]) => `<button type="button" class="seg-btn ${curAutonomy === v ? 'active' : ''}" data-autonomy-set="${v}">${l}</button>`).join('')}
            </div>
          </div>
          <div class="setting-row stacked">
            <div><strong>Overnight Auto-Heal</strong><small>Auto-retry API &amp; subscription failures, auto-diagnose stuck runs, and auto-start escalated/evolve passes.</small></div>
            <div class="seg-group" role="group" aria-label="Overnight Auto-Heal">
              ${[['true', 'On (unattended)'], ['false', 'Off']].map(([v, l]) => `<button type="button" class="seg-btn ${String(overnightHeal) === v ? 'active' : ''}" data-overnight-heal="${v}">${l}</button>`).join('')}
            </div>
          </div>
          <div class="setting-row stacked">
            <div><strong>Overnight auto-continue waves</strong><small>When Overnight Auto-Heal is On, auto-propose &amp; build up to N extra waves after each phase evolves.</small></div>
            <div class="seg-group" role="group" aria-label="Overnight auto-continue waves">
              ${[[0, 'Off'], [1, '+1 wave'], [2, '+2 waves'], [3, '+3 waves']].map(([v, l]) => `<button type="button" class="seg-btn ${overnightWaves === v ? 'active' : ''}" data-overnight-waves="${v}">${l}</button>`).join('')}
            </div>
          </div>
          <div class="setting-row"><div><strong>Auto next-wave discovery</strong><small>Automatically propose 4 high-impact upgrades when planned work finishes.</small></div>${toggle('Auto research', researchOn, 'research_enabled')}</div>
          <div class="setting-row stacked">
            <div><strong>Parallel workers</strong><small>Max concurrent build &amp; stage workers across projects.</small></div>
            <div class="seg-group" role="group" aria-label="Maximum parallel workers">
              ${[1, 2, 4, 8, 16].map(n => `<button type="button" class="seg-btn ${maxW === n ? 'active' : ''}" data-workers-set="${n}">${n}</button>`).join('')}
            </div>
          </div>
        </section>
      </div>
      <details data-details-key="wf-skills" class="section-space panel">
        <summary style="padding:16px 20px;cursor:pointer;font-size:12px">Craft skills &amp; tools <span class="muted" style="font-size:11px;margin-left:8px">${(state.telemetry?.skills || []).length} auto-matched skill(s) · generate_image, browser_interact, ask_frontier, api_smoke_test</span></summary>
        <div class="pad">
          <p class="quiet" style="font-size:12px;margin-bottom:12px">Skills in <code>~/.holt/skills/</code> are automatically injected into every blueprint, plan, and build run alongside <code>generate_image</code>, <code>browser_interact</code>, <code>search_web</code>, and headless Chrome Vision QA.</p>
          <div class="stack" style="gap:10px;margin-bottom:14px">
            ${(state.telemetry?.skills || []).map(sk => `<div class="spec-card">
              <div class="between" style="margin-bottom:6px"><strong class="mono">${esc(sk.name)}.md</strong><button type="button" class="small ghost" data-action="edit-skill" data-name="${esc(sk.name)}">Edit</button></div>
              <div class="md-body" style="font-size:11.5px;max-height:140px;overflow:auto">${renderMarkdown(sk.content)}</div>
            </div>`).join('')}
          </div>
          <button type="button" class="small subtle" data-action="edit-skill" data-name="">${icon('plus')} New skill</button>
        </div>
      </details>
      <details data-details-key="wf-custom-prompt" class="section-space panel" ${saved || analyzing ? 'open' : ''}>
        <summary style="padding:16px 20px;cursor:pointer;font-size:12px">Customise workflow prompt (optional) <span class="muted" style="font-size:11px;margin-left:8px">${saved ? '.factory/workflow.md active' : 'Generate with planner or paste your own'}</span></summary>
        <div class="pad">
          <div class="between" style="margin-bottom:12px;flex-wrap:wrap;gap:10px">
            <p class="quiet" style="font-size:12px">Leave blank to use Holt's built-in fast workflow, or let your smart planner draft a custom prompt from <code>direction.md</code> and your codebase.</p>
            <button type="button" class="subtle small inline" data-action="analyze-workflow" ${analyzing ? 'disabled' : ''}>${icon('spark')} ${analyzing ? 'Planner analyzing…' : 'Generate with planner'}</button>
          </div>
          <form id="workflow-prompt-form">
            <label class="sr-only" for="workflow-prompt-text">Custom workflow prompt</label>
            <textarea id="workflow-prompt-text" class="editor" style="min-height:200px" placeholder="Optional: paste custom workflow instructions or click Generate with planner…">${esc(wfText)}</textarea>
            <div class="flex" style="margin-top:12px">
              <button type="submit" class="primary small">Save custom prompt</button>
              <span class="muted" style="font-size:11px">Saved to .factory/workflow.md and injected into every planning run.</span>
            </div>
          </form>
        </div>
      </details>`;
}

function renderModels() {
  const agents = state.config?.agents || {};
  const allEntries = allConnectedModelEntries();
  const enabled = allEntries.filter(x => !x.hidden).map(x => x.id);
  const hiddenStageCount = allEntries.filter(x => x.hidden).length;
  const connectedNames = Object.keys(agents);
  const unconnected = PRESETS.filter(p => !agents[p.name]);
  const simple = state.uiMode === 'simple';

  const stageGridHtml = `<div class="role-grid">${[
        ['kickoff', 'Kickoff & Blueprint', 'Proposes features, phases, architecture blueprint & UI design spec.', 'plan'],
        ['plan', 'Planner', 'Scopes each feature into concrete implementation steps.', null],
        ['ui_build', 'UI Builder', 'Builds UI shells, layouts, CSS & visual revamps (pick a frontier model for polish).', 'build'],
        ['build', 'Code Builder', 'Fast workhorse for logic, wiring, tests & quick tasks.', null],
        ['review', 'Reviewer', 'Runs one focused review pass after local tests.', null],
        ['research', 'Next-Wave Critic', 'Recursively proposes UX, UI, security & efficiency upgrades.', 'plan'],
      ].map(([stage, role, desc, fallbackStage]) => {
        const validWorkerSet = new Set(enabled);
        const explicit = Array.isArray(state.routes?.[stage]) && state.routes[stage].length ? state.routes[stage] : null;
        const rawEffective = explicit || (fallbackStage && Array.isArray(state.routes?.[fallbackStage]) && state.routes[fallbackStage].length ? state.routes[fallbackStage] : [routeModel(fallbackStage || stage)]);
        const chain = rawEffective.map(x => String(x || '').trim()).filter(x => x && (validWorkerSet.size === 0 || validWorkerSet.has(x)));
        const shownChain = chain.length ? chain : (enabled.length ? [] : rawEffective.map(x => String(x || '').trim()).filter(Boolean));
        return `<section class="panel role">
          <div class="between"><h2>${role}</h2><span class="mono muted">${esc(shownChain.length ? shownChain.map(modelDisplayName).join(' → ') : 'Auto')}${!explicit && fallbackStage ? ' (inherited)' : ''}</span></div>
          <p>${desc}</p>
          <div class="role-pills" role="group" aria-label="${role} model">${enabled.length ? enabled.map(n => {
            const idx = shownChain.indexOf(n);
            const sel = idx >= 0;
            const mc = modelColor(n);
            const label = modelDisplayName(n);
            return `<button type="button" class="role-pill ${sel ? 'selected' : ''}" style="--mc:${mc}" aria-pressed="${sel}" title="${esc(n)}" data-pick-stage="${stage}" data-pick-model="${esc(n)}">${sel ? `<span class="role-rank" style="background:${mc};color:#111">#${idx + 1}</span>` : `<span class="model-swatch" style="background:${mc}"></span>`}${esc(label)}</button>`;
          }).join('') : '<span class="muted mono">Enable a model below</span>'}</div>
        </section>`;
      }).join('')}</div>`;

  return pageHead(
    'Models',
    'Connect your AI subscriptions or API keys. Click Auto-assign to let Holt pick the best model for each job, or customize stages below.',
    `${enabled.length ? `<button type="button" class="subtle small inline" data-action="auto-assign-models" title="Automatically assign your smartest model to planning/UI/review and fastest workhorse to coding">${icon('spark')} Auto-assign</button>` : ''}<button type="button" class="subtle small inline" data-action="filter-stage-models">Stage visibility${hiddenStageCount ? ` (${hiddenStageCount} hidden)` : ''}</button><button type="button" class="subtle small inline" data-action="probe-models">${icon('refresh')} Check status</button><button type="button" class="primary small inline" data-action="provider-modal">${icon('plus')} Add API provider</button>`
  )
    + (simple
        ? `<details class="stage-grid-disclosure" data-details-key="models-stage-grid"><summary><span><span class="disclosure-caret">▸</span>Customize model per stage <span class="muted" style="font-weight:400;margin-left:6px">(Kickoff, Planner, UI Builder, Code Builder, Reviewer, Critic)</span></span><span class="mono muted" style="font-size:10.5px">${esc(modelDisplayName(routeModel('plan')))} · ${esc(modelDisplayName(routeModel('build')))}</span></summary>${stageGridHtml}</details>`
        : stageGridHtml)
    + `
      <div class="between" style="margin-bottom:14px"><h2 style="font-size:14px">Your connected models</h2><button type="button" class="textbtn small" data-view="routing">Manage routing & limits ↗</button></div>
      <section class="panel">${connectedNames.map(name => {
        const a = agents[name];
        const st = state.agentStatuses[name];
        const isCustom = Boolean(a.secret_ref);
        const statusTxt = st ? (st.signed_in ? `Signed in${st.version ? ` · ${st.version}` : ''}` : st.installed ? 'Sign in needed' : 'Not installed') : (a.enabled === false ? 'Switched off' : 'Available');
        const badges = [];
        if (Array.isArray(a.models) && a.models.length > 0) badges.unshift(`${a.models.length} model${a.models.length === 1 ? '' : 's'} active`);
        if (a.vision === true) badges.push('vision');
        else if (a.vision === false) badges.push('text-only');
        if (a.reasoning_effort) badges.push(`effort: ${a.reasoning_effort}`);
        if (a.context_window) badges.push(`${Math.round(a.context_window / 1000)}k ctx`);
        if (a.max_output_tokens) badges.push(`${a.max_output_tokens} out`);
        if (a.max_turns) badges.push(`${a.max_turns} turns`);
        return `<div class="model-row ${a.enabled === false ? 'off' : ''}">
          <span class="letter">${esc(name.slice(0, 1).toUpperCase())}</span>
          <div><strong>${esc(name)}</strong><small>${esc(a.adapter)} · accounts: ${esc((a.accounts || []).join(', ') || 'none')}${badges.length ? ` · ${esc(badges.join(' · '))}` : ''}</small></div>
          <span class="mono ${a.enabled === false ? 'muted' : 'quiet'}">${esc(statusTxt)}</span>
          <span class="mono muted">${isCustom ? 'API' : 'CLI'}</span>
          <div class="model-actions">
            <button type="button" class="small subtle" data-action="configure-model" data-name="${esc(name)}">Configure</button>
            <button type="button" class="switch" role="switch" aria-label="Enable ${esc(name)}" aria-checked="${a.enabled !== false}" data-model-toggle="${esc(name)}"></button>
            <button type="button" class="small danger" data-action="${isCustom ? 'remove-custom' : 'remove-agent'}" data-name="${esc(name)}">Remove</button>
          </div>
        </div>`;
      }).join('') || '<div class="empty">No models connected yet. Add a CLI preset below or connect an OpenAI-compatible API.</div>'}</section>
      ${unconnected.length ? `<div class="between section-space" style="margin-bottom:12px"><h2 style="font-size:14px">Available CLI presets</h2></div><section class="panel">${unconnected.map(p => `<div class="model-row"><span class="letter">${p.label[0]}</span><div><strong>${p.label}</strong><small>${p.detail}</small></div><span class="mono muted">Not connected</span><span></span><button type="button" class="small subtle" data-action="connect-preset" data-preset="${p.name}">Add</button></div>`).join('')}</section>` : ''}`;
}

function renderSettings() {
  const ig = state.config?.image_gen || {};
  const igApi = ig.provider === 'api';
  const igLabel = igApi
    ? `${ig.model || 'gpt-image-1'}${ig.agent ? ` via ${ig.agent}` : ''}`
    : 'Antigravity (agy) · built-in';
  const vc = state.config?.voice || {};
  const vcLabel = vc.enabled
    ? `${vc.model || 'whisper-1'}${vc.agent ? ` via ${vc.agent}` : ''}`
    : 'Not connected';
  const sf = state.config?.safety || { block_destructive_commands: true, sandbox_workers: false };
  const sfLabel = `${sf.block_destructive_commands !== false ? 'Guardrails on' : 'Guardrails off'}${sf.sandbox_workers ? ' · Sandbox' : ''}`;
  const lim = state.config?.limits || {};
  const limLabel = `${lim.daily_spend_cap_usd ? `$${lim.daily_spend_cap_usd}/day` : 'No daily cap'} · CB ${lim.circuit_breaker_failures ?? 3} fails`;
  const nf = state.config?.notifications || { enabled: true };
  const nfLabel = nf.enabled === false ? 'Muted' : (nf.quiet_start_hour != null && nf.quiet_end_hour != null ? `Quiet ${nf.quiet_start_hour}:00–${nf.quiet_end_hour}:00` : 'Active');

  return pageHead('Settings', 'Customize how Holt looks, stays updated, alerts you, and handles voice or images.', '')
    + `<div class="between" style="margin-bottom:12px"><h2 style="font-size:14px">General</h2><span class="mono muted" style="font-size:11px">Appearance, updates &amp; alerts</span></div>
      <section class="panel" style="margin-bottom:22px">
        <div class="model-row">
          <span class="letter">A</span>
          <div><strong>Appearance</strong><small>Wallpaper background, presets, glass blur, and tint.</small></div>
          <span class="mono quiet">${esc(getAppearanceLabel())}</span>
          <span class="mono muted">UI</span>
          <div class="model-actions"><button type="button" class="small subtle" data-action="configure-appearance">Customize</button></div>
        </div>
        <div class="model-row">
          <span class="letter">U</span>
          <div><strong>Updates</strong><small>${state.updatingApp ? esc(state.updateProgressText || 'Downloading & installing update…') : (state.updateInfo?.update_available ? (state.updateInfo?.note ? esc(state.updateInfo.note) : `Version ${esc(state.updateInfo.latest)} is available on GitHub.`) : (state.updateInfo?.note ? esc(state.updateInfo.note) : 'Check for new Holt releases and update in one click.'))}</small></div>
          <span class="mono ${state.updatingApp ? 'blue' : (state.updateInfo?.update_available ? 'amber' : 'muted')}">${state.updatingApp ? 'Updating…' : (state.updateInfo?.update_available ? `${esc(state.updateInfo.latest)} available` : `v${esc(state.updateInfo?.current || '0.2.5')}`)}</span>
          <span class="mono muted">APP</span>
          <div class="model-actions">${state.updatingApp ? `<button type="button" class="small subtle" disabled>Updating…</button><button type="button" class="small ghost" data-action="open-update-url">Release ↗</button>` : (state.updateInfo?.update_available ? `<button type="button" class="small primary" data-action="${state.updateInfo?.can_self_update ? 'apply-update' : 'open-update-url'}">${state.updateInfo?.can_self_update ? 'Update now' : 'Download ↗'}</button><button type="button" class="small ghost" data-action="open-update-url" title="Open GitHub Release page">↗</button>` : `<button type="button" class="small subtle" data-action="check-update">Check updates</button>`)}</div>
        </div>
        <div class="model-row">
          <span class="letter">N</span>
          <div><strong>Notifications</strong><small>Desktop alerts when a phase finishes or Holt needs your input, plus Quiet Hours.</small></div>
          <span class="mono quiet">${esc(nfLabel)}</span>
          <span class="mono muted">ALT</span>
          <div class="model-actions"><button type="button" class="small subtle" data-action="configure-notifications">Configure</button></div>
        </div>
      </section>
      <div class="between" style="margin-bottom:12px"><h2 style="font-size:14px">Voice &amp; Images (Optional)</h2><span class="mono muted" style="font-size:11px">Dictation &amp; generated artwork</span></div>
      <section class="panel" style="margin-bottom:22px">
        <div class="model-row">
          <span class="letter">V</span>
          <div><strong>Voice Dictation</strong><small>Speak into any chatbox using a mic button powered by your speech API.</small></div>
          <span class="mono ${vc.enabled ? 'quiet' : 'muted'}">${esc(vcLabel)}</span>
          <span class="mono muted">API</span>
          <div class="model-actions"><button type="button" class="small subtle" data-action="configure-voice">${vc.enabled ? 'Configure' : 'Connect'}</button></div>
        </div>
        <div class="model-row">
          <span class="letter">I</span>
          <div><strong>Image Generation</strong><small>Generates hero artwork, illustrations, and visual assets for your apps.</small></div>
          <span class="mono ${igApi ? 'quiet' : 'muted'}">${esc(igLabel)}</span>
          <span class="mono muted">${igApi ? 'API' : 'CLI'}</span>
          <div class="model-actions"><button type="button" class="small subtle" data-action="configure-image-gen">Configure</button></div>
        </div>
      </section>
      <details class="settings-advanced-disclosure" data-details-key="settings-advanced">
        <summary>
          <span><span class="disclosure-caret">▸</span>Advanced &amp; Developer Controls <span class="muted" style="font-weight:400;margin-left:6px">Safety guardrails, spend limits, system health &amp; backups</span></span>
          <span class="mono muted" style="font-size:10.5px">${esc(sfLabel)}</span>
        </summary>
        <div>
          <div class="model-row">
            <span class="letter">S</span>
            <div><strong>Safety &amp; Guardrails</strong><small>Block destructive commands and optionally confine build workers on macOS.</small></div>
            <span class="mono quiet">${esc(sfLabel)}</span>
            <span class="mono muted">SEC</span>
            <div class="model-actions"><button type="button" class="small subtle" data-action="configure-safety">Configure</button></div>
          </div>
          <div class="model-row">
            <span class="letter">B</span>
            <div><strong>Spend &amp; Circuit Breaker</strong><small>Set a daily spend cap and auto-pause if consecutive runs fail.</small></div>
            <span class="mono quiet">${esc(limLabel)}</span>
            <span class="mono muted">CAP</span>
            <div class="model-actions"><button type="button" class="small subtle" data-action="configure-budget">Configure</button></div>
          </div>
          <div class="model-row">
            <span class="letter">D</span>
            <div><strong>System Doctor &amp; Backup</strong><small>Check installed tools, clean up disk space, and export or restore settings.</small></div>
            <span class="mono muted">Preflight</span>
            <span class="mono muted">SYS</span>
            <div class="model-actions"><button type="button" class="small subtle" data-action="open-doctor">Run checks</button></div>
          </div>
        </div>
      </details>`;
}

function renderRoutingMap(activeRuns = [], demoMode = false, selectedStage = 'build') {
  const allModels = enabledAgents();
  const models = allModels.length ? allModels : ['antigravity', 'deepseekv4-1-flash', 'codex'];
  const stageDefs = [
    { key: 'kickoff', short: 'Kickoff', desc: 'Blueprint, UI spec & phases', match: ['kickoff', 'blueprint'], fb: 'plan' },
    { key: 'plan', short: 'Plan', desc: 'Scope feature micro-steps', match: ['plan'], fb: null },
    { key: 'ui_build', short: 'UI Build', desc: 'Layouts, CSS & visual polish', match: ['ui_build'], fb: 'build' },
    { key: 'build', short: 'Build', desc: 'Logic, wiring, tests & fixes', match: ['build'], fb: null },
    { key: 'review', short: 'Review', desc: 'Code diff & visual QA checks', match: ['review'], fb: null },
    { key: 'research', short: 'Research', desc: 'Next-wave ideas & Copilot', match: ['research', 'copilot'], fb: 'plan' },
  ];

  const chainFor = (st, fb) => {
    const explicit = Array.isArray(state.routes?.[st]) && state.routes[st].length ? state.routes[st] : null;
    const list = explicit || (fb && Array.isArray(state.routes?.[fb]) && state.routes[fb].length ? state.routes[fb] : [routeModel(fb || st)]);
    const clean = list.map(x => String(x || '').trim()).filter(Boolean);
    const ordered = clean.filter(m => models.includes(m));
    const rest = models.filter(m => !ordered.includes(m));
    return [...ordered, ...rest];
  };

  const stDef = stageDefs.find(s => s.key === selectedStage) || stageDefs[3];
  const stageActiveRuns = activeRuns.filter(r => stDef.match.includes(r.stage));
  const chain = chainFor(stDef.key, stDef.fb);
  const shown = chain.slice(0, 5);
  const primaryModel = shown[0] || models[0];
  const primaryColor = modelColor(primaryModel);

  const activeSet = new Set();
  stageActiveRuns.forEach(r => {
    const m = models.includes(r.agent) ? r.agent : primaryModel;
    activeSet.add(m);
  });
  if (demoMode && activeSet.size === 0) {
    activeSet.add(primaryModel);
    if (shown[1]) activeSet.add(shown[1]);
  }

  const rowSpan = 64;
  const bridgeH = Math.max(196, shown.length * rowSpan);
  const midY = Math.round(bridgeH / 2);
  const rowCenterY = (i) => Math.round(((bridgeH - 12) / Math.max(1, shown.length)) * (i + 0.5) + 6);

  const leftWire = `<path class="rx-wire-track" d="M 0 ${midY} L 98 ${midY}"/>` +
    (activeSet.size ? `<path class="rx-wire-flow active" d="M 0 ${midY} L 98 ${midY}" stroke="${primaryColor}"/>` : '');
  const rightWires = shown.map((m, i) => {
    const y = rowCenterY(i);
    const col = modelColor(m);
    const d = `M 142 ${midY} C 188 ${midY}, 188 ${y}, 240 ${y}`;
    const flowing = activeSet.has(m);
    return `<path class="rx-wire-track" d="${d}"/>` +
      (flowing ? `<path class="rx-wire-flow active" d="${d}" stroke="${col}"/>` : '');
  }).join('');

  const avgDurFor = (agent) => {
    const matched = projectRuns().filter(r => r.agent === agent && stDef.match.includes(r.stage) && r.started && r.ended);
    if (!matched.length) return '—';
    const secs = matched.reduce((sum, r) => sum + Math.max(0, (Date.parse(r.ended) - Date.parse(r.started)) / 1000), 0) / matched.length;
    return secs >= 60 ? `${Math.floor(secs / 60)}m ${Math.round(secs % 60)}s` : `${Math.round(secs)}s`;
  };
  const fpFor = (agent) => {
    const rows = (state.telemetry?.route_stats || []).filter(s => (s.model || s.agent) === agent || s.agent === agent);
    const r = rows.reduce((a, x) => a + Number(x.runs || 0), 0);
    const fp = rows.reduce((a, x) => a + Number(x.first_pass || 0), 0);
    return r ? `${Math.round((fp / r) * 100)}%` : '—';
  };

  return `<div class="rx-flow-grid">
    <div class="rx-stage-card" style="--active-c:${primaryColor}">
      <div class="eyebrow">${esc(stDef.key)} stage</div>
      <div class="rx-stage-name">${esc(stDef.short)}</div>
      <div class="rx-stage-desc">${esc(stDef.desc)}</div>
      ${stageActiveRuns.length
        ? stageActiveRuns.map(r => {
            const rc = modelColor(r.agent || primaryModel);
            return `<button type="button" class="rx-run-item" data-action="open-run" data-id="${r.id}" style="--rc:${rc}">
              <span>#${r.id}${r.item ? ` · ${esc(r.item)}` : ''}</span>
              <span class="quiet" ${r.started ? `data-live-since="${esc(r.started)}"` : ''}>${fmtDur(r.started, null)}</span>
            </button>`;
          }).join('')
        : `<div class="rx-stage-idle">${demoMode ? 'preview flow active' : 'idle · waiting for task'}</div>`}
    </div>

    <div class="rx-bridge" style="height:${bridgeH}px">
      <svg class="rx-bridge-svg" viewBox="0 0 240 ${bridgeH}" preserveAspectRatio="none" aria-hidden="true">
        ${leftWire}
        ${rightWires}
      </svg>
      <div class="rx-hub ${activeSet.size ? 'is-active' : ''}" style="--hub-c:${primaryColor}" title="Holt dispatcher">
        ${mark}
      </div>
    </div>

    <div class="rx-model-stack">
      ${shown.map((m, i) => {
        const col = modelColor(m);
        const flowing = activeSet.has(m);
        const agentBase = String(m || '').split(':')[0];
        const acctName = state.config?.agents?.[agentBase]?.accounts?.[0] || '';
        const acct = (state.telemetry?.accounts || []).find(a => a.name === acctName);
        const isApi = Boolean(state.config?.agents?.[agentBase]?.secret_ref);
        const win = effectiveWindows(acct)[0];
        const pct = win ? Math.min(100, Math.max(0, Number(win.pct || 0))) : null;
        return `<div class="rx-model-row ${i === 0 ? 'is-primary' : ''} ${flowing ? 'is-flowing' : ''}" data-action="promote-route-model" data-stage="${stDef.key}" data-model="${esc(m)}" title="Click to promote ${esc(m)} to #1" style="--mc:${col}">
          <div class="rx-model-top">
            <span class="rx-model-name"><span class="rx-rank">#${i + 1}</span><span>${esc(modelDisplayName(m))}</span></span>
            <span class="mono" style="font-size:10px;color:${col}">${isApi ? 'API' : 'SUB'}</span>
          </div>
          <div class="rx-model-meta">
            <span>${pct !== null ? `${pct}% used` : 'API metered'}</span>
            <span>fp ${fpFor(m)} · ${avgDurFor(m)}</span>
          </div>
          ${pct !== null ? `<div class="rx-bar-track"><div class="rx-bar-fill" style="width:${pct}%;background:${col}"></div></div>` : ''}
        </div>`;
      }).join('')}
    </div>
  </div>`;
}

function renderRouting() {
  const accounts = Object.entries(state.config?.accounts || {});
  const stats = state.telemetry?.route_stats || [];
  const log = (state.telemetry?.routing_log || []).slice(0, 18);
  const runs = projectRuns();
  const activeRuns = runs.filter(r => ['starting', 'running', 'checking', 'merging'].includes(r.status));
  const demoMode = Boolean(state.routingDemo);

  const stageTabs = [
    { key: 'kickoff', label: 'Kickoff', match: ['kickoff', 'blueprint'] },
    { key: 'plan', label: 'Plan', match: ['plan'] },
    { key: 'ui_build', label: 'UI Build', match: ['ui_build'] },
    { key: 'build', label: 'Build', match: ['build'] },
    { key: 'review', label: 'Review', match: ['review'] },
    { key: 'research', label: 'Research', match: ['research', 'copilot'] },
  ];
  if (!state.routingStage) {
    const runningTab = activeRuns.length && stageTabs.find(t => t.match.includes(activeRuns[0].stage));
    state.routingStage = runningTab ? runningTab.key : 'build';
  }
  const selectedStage = state.routingStage;

  const avgDurFor = (agent, stage) => {
    const matched = runs.filter(r => (r.agent === agent || r.model === agent) && r.stage === stage && r.started && r.ended);
    if (!matched.length) return '—';
    const secs = matched.reduce((sum, r) => sum + Math.max(0, (Date.parse(r.ended) - Date.parse(r.started)) / 1000), 0) / matched.length;
    return secs >= 60 ? `${Math.floor(secs / 60)}m ${Math.round(secs % 60)}s` : `${Math.round(secs)}s`;
  };

  const totalRuns = stats.reduce((s, x) => s + Number(x.runs || 0), 0);
  const totalFirstPass = stats.reduce((s, x) => s + Number(x.first_pass || 0), 0);
  const firstPassPct = totalRuns ? Math.round((totalFirstPass / totalRuns) * 100) : 0;
  const totalTok = stats.reduce((s, x) => s + Number(x.input || 0) + Number(x.output || 0), 0);
  const workhorseTok = stats
    .filter(x => {
      const id = String(x.model || x.agent || '').toLowerCase();
      return id.includes('deepseek') || id.includes('flash') || id.includes(':');
    })
    .reduce((s, x) => s + Number(x.input || 0) + Number(x.output || 0), 0);
  const offloadPct = totalTok ? Math.round((workhorseTok / totalTok) * 100) : 0;
  const maxParallel = Number(state.config?.limits?.max_parallel_runs || 8);

  const escalations = (state.telemetry?.events || []).filter(ev => ev.kind === 'escalated').slice(0, 5);
  const roles = [
    ['kickoff', 'Kickoff & Blueprint', 'plan'],
    ['plan', 'Planner', null],
    ['ui_build', 'UI Builder', 'build'],
    ['build', 'Code Builder', null],
    ['review', 'Reviewer', null],
    ['research', 'Next-Wave Critic', 'plan'],
  ];

  return pageHead(
    'Routing',
    '',
    `<button type="button" class="small ${demoMode ? 'primary' : 'subtle'}" data-action="toggle-routing-demo">${demoMode ? 'Stop preview' : `${icon('play')} Preview flow`}</button><button type="button" class="small subtle" data-view="models">Edit chains ↗</button>`
  )
    + `<section class="panel rx-kpi-strip" style="margin-bottom:16px">
        <div class="rx-kpi-cell">
          <div class="eyebrow">Total runs</div>
          <div class="rx-kpi-val">${totalRuns}</div>
          <div class="rx-kpi-sub">${fmtNum(totalTok)} tokens</div>
        </div>
        <div class="rx-kpi-cell">
          <div class="eyebrow">First-pass</div>
          <div class="rx-kpi-val green">${totalRuns ? `${firstPassPct}%` : '—'}</div>
          <div class="rx-kpi-sub">${totalFirstPass} / ${totalRuns} clean</div>
        </div>
        <div class="rx-kpi-cell">
          <div class="eyebrow">Tokens offloaded</div>
          <div class="rx-kpi-val amber">${totalTok ? `${offloadPct}%` : '—'}</div>
          <div class="rx-kpi-sub">${fmtNum(workhorseTok)} workhorse</div>
        </div>
        <div class="rx-kpi-cell">
          <div class="eyebrow">Active workers</div>
          <div class="rx-kpi-val">${activeRuns.length}</div>
          <div class="rx-kpi-sub">limit: ${maxParallel} parallel</div>
        </div>
      </section>
      <section class="panel" style="margin-bottom:16px">
        <div class="rx-tabs-row">
          <div class="rx-stage-tabs" role="tablist" aria-label="Routing stages">
            ${stageTabs.map(t => {
              const count = activeRuns.filter(r => t.match.includes(r.stage)).length;
              const active = selectedStage === t.key;
              return `<button type="button" role="tab" aria-selected="${active}" class="rx-stage-tab ${active ? 'active' : ''}" data-action="select-routing-stage" data-stage="${t.key}">
                <span>${t.label}</span>
                ${count ? `<span class="rx-tab-dot"></span><span class="mono muted" style="font-size:10px">${count}</span>` : ''}
              </button>`;
            }).join('')}
          </div>
          <span class="eyebrow">Click model row to promote #1</span>
        </div>
        ${renderRoutingMap(activeRuns, demoMode, selectedStage)}
      </section>
      <section class="panel" style="margin-bottom:16px">
        <div class="panel-head between"><span class="eyebrow">Model performance scoreboard</span><span class="eyebrow">Exact model IDs</span></div>
        ${stats.length ? `<table class="usage-table">
          <thead><tr><th>Model</th><th>Stage</th><th>Runs</th><th>First-pass</th><th>Avg time</th><th>Tokens</th><th>Share</th></tr></thead>
          <tbody>${stats.map(s => {
            const label = s.model || s.agent || '—';
            const tok = Number(s.input || 0) + Number(s.output || 0);
            const share = totalTok ? Math.round((tok / totalTok) * 100) : 0;
            const pct = s.runs ? Math.round((Number(s.first_pass || 0) / Number(s.runs)) * 100) : 0;
            const cls = pct >= 75 ? 'green' : pct >= 45 ? 'amber' : 'red';
            const col = modelColor(label);
            return `<tr>
              <td><span class="inline" style="gap:8px"><span style="width:3px;height:12px;background:${col};display:inline-block;flex:none"></span><span class="mono">${esc(modelDisplayName(label))}</span></span></td>
              <td class="mono quiet">${esc(s.stage || '')}</td>
              <td class="mono">${Number(s.runs || 0)}</td>
              <td class="mono ${cls}">${pct}%</td>
              <td class="mono quiet">${avgDurFor(label, s.stage)}</td>
              <td class="mono">${fmtNum(tok)}</td>
              <td><span class="inline" style="gap:8px"><span class="rx-share-track"><span class="rx-share-fill" style="width:${share}%;background:${col}"></span></span><span class="mono quiet">${share}%</span></span></td>
            </tr>`;
          }).join('')}</tbody>
        </table>` : '<div class="empty">No completed runs yet — model speed and first-pass merge rates will appear here automatically.</div>'}
      </section>
      <section class="panel" style="margin-bottom:16px">
        <div class="panel-head between"><span class="eyebrow">Live routing decision log</span></div>
        ${escalations.length ? `<div class="pad" style="padding-bottom:10px;border-bottom:1px solid var(--rule)">
          <div class="section-label amber" style="margin-bottom:6px">Recent auto-escalations</div>
          ${escalations.map(ev => `<div class="tool-chip" style="margin-bottom:4px"><span class="tool-kind amber">escalated</span><span class="tool-target">${esc(ev.detail || '')}</span><span class="muted">${fmtTime(ev.at)}</span></div>`).join('')}
        </div>` : ''}
        ${log.length ? `<table class="usage-table">
          <thead><tr><th>Run</th><th>Stage</th><th>Model</th><th>Status</th><th>Decision reason</th></tr></thead>
          <tbody>${log.map(entry => {
            const st = entry.status || '';
            const cls = st === 'merged' ? 'green' : ['running', 'starting', 'checking'].includes(st) ? 'blue' : st === 'failed' || st === 'needs_owner' ? 'red' : 'amber';
            const col = modelColor(entry.agent);
            return `<tr style="cursor:pointer" data-action="open-run" data-id="${entry.id}">
              <td><span class="mono">#${entry.id}</span></td>
              <td class="mono quiet">${esc(entry.stage || '')}</td>
              <td><span class="inline" style="gap:7px"><span style="width:3px;height:11px;background:${col};display:inline-block"></span><span class="mono">${esc(modelDisplayName(entry.agent || '—'))}</span></span></td>
              <td>${tag(st.replace('_', ' '), cls)}</td>
              <td class="muted" style="text-align:right">${esc(entry.reason || 'selected')}</td>
            </tr>`;
          }).join('')}</tbody>
        </table>` : '<div class="empty">Routing decisions will appear here as runs are dispatched.</div>'}
      </section>
      <div class="split">
        <section class="panel pad">
          <div class="between" style="margin-bottom:8px"><h3>Account reserves & caps</h3><button type="button" class="small subtle" data-action="unlock-all-limits" title="Remove artificial token caps and set 0% reserve on all accounts">Unlock all</button></div>
          ${accounts.map(([name, a]) => {
            const firstWin = (a.windows || [])[0] || '5h';
            const curGuess = Number(a.guess?.[firstWin] || 200000000);
            return `<div class="setting-row"><div><strong>${esc(name)}</strong><small>Reserve ${Math.round((a.reserve ?? 0) * 100)}%${a.monthly_cap_usd ? ` · $${a.monthly_cap_usd}/mo cap` : ''}</small></div><div class="flex" style="gap:6px"><select data-account-reserve="${esc(name)}" aria-label="${esc(name)} reserve">${[0, 0.1, 0.2, 0.3, 0.5].map(v => `<option value="${v}" ${Math.abs((a.reserve ?? 0) - v) < 0.05 ? 'selected' : ''}>${v === 0 ? '0% reserve' : `${Math.round(v * 100)}%`}</option>`).join('')}</select><select data-account-budget="${esc(name)}" aria-label="${esc(name)} window budget">${[[10_000_000, '10M'], [50_000_000, '50M'], [200_000_000, '200M'], [1_000_000_000_000, 'Unlimited']].map(([v, l]) => `<option value="${v}" ${(curGuess >= 500_000_000_000 ? v === 1_000_000_000_000 : Math.abs(curGuess - v) < v * 0.5) ? 'selected' : ''}>${l}</option>`).join('')}</select></div></div>`;
          }).join('') || '<p class="muted" style="font-size:11px;margin-top:10px">No pacing accounts configured.</p>'}
        </section>
        <section class="panel pad">
          <div class="between" style="margin-bottom:8px"><h3>Sticky chains</h3><button type="button" class="textbtn small" data-view="models">Edit ↗</button></div>
          ${roles.map(([st, label, fb]) => {
            const explicit = Array.isArray(state.routes?.[st]) && state.routes[st].length ? state.routes[st] : null;
            const chain = (explicit || (fb && Array.isArray(state.routes?.[fb]) && state.routes[fb].length ? state.routes[fb] : [routeModel(fb || st)])).map(x => String(x || '').trim()).filter(Boolean);
            return `<div class="setting-row" style="padding:10px 0"><strong>${label}</strong><span class="flex" style="gap:6px;flex-wrap:wrap;justify-content:flex-end">${chain.map((m, idx) => `${idx > 0 ? '<span class="muted mono">→</span>' : ''}<span class="inline mono" style="gap:5px;font-size:10.5px" title="${esc(m)}"><span style="width:2.5px;height:10px;background:${modelColor(m)};display:inline-block"></span>${esc(modelDisplayName(m))}</span>`).join('')}${!explicit && fb ? '<span class="muted mono" style="font-size:10px">(inherited)</span>' : ''}</span></div>`;
          }).join('')}
        </section>
      </div>`;
}

const designBlobCache = new Map();
function designBlobUrl(html) {
  const src = String(html || '');
  if (!src || typeof Blob === 'undefined' || typeof URL === 'undefined' || !URL.createObjectURL) return '';
  if (designBlobCache.has(src)) return designBlobCache.get(src);
  try {
    const url = URL.createObjectURL(new Blob([src], { type: 'text/html;charset=utf-8' }));
    if (designBlobCache.size > 40) {
      const oldestKey = designBlobCache.keys().next().value;
      const oldestUrl = designBlobCache.get(oldestKey);
      if (oldestUrl) URL.revokeObjectURL?.(oldestUrl);
      designBlobCache.delete(oldestKey);
    }
    designBlobCache.set(src, url);
    return url;
  } catch {
    return '';
  }
}

function renderChatSplitPane(scopedProj) {
  const dp = state.activeDesignPreview;
  const hasDesign = Boolean(dp && Array.isArray(dp.options) && dp.options.length);
  const tab = (state.assistantSplitTab === 'design' && hasDesign) ? 'design' : 'live';
  const vp = state.previewViewport || 'desktop';

  let bodyHtml = '';
  if (tab === 'design' && hasDesign) {
    const idx = Math.min(dp.index || 0, dp.options.length - 1);
    const opt = dp.options[idx];
    const blobUrl = designBlobUrl(opt.html || '');
    const swatches = (opt.palette || []).slice(0, 6).map(c => `<span class="design-swatch" style="background:${esc(c)}" title="${esc(c)}"></span>`).join('');
    bodyHtml = `
      <div class="cx-split-design-bar">
        <div class="between" style="gap:8px;flex-wrap:wrap">
          <div class="cx-split-tabs" role="tablist" aria-label="Design preview options">
            ${dp.options.map((o, i) => `<button type="button" class="${i === idx ? 'active' : ''}" data-action="select-split-design" data-idx="${i}">${esc(o.name || `Option ${i + 1}`)}</button>`).join('')}
          </div>
          <div class="seg-group" role="group" aria-label="Design preview viewport">
            ${[['desktop', 'Desktop'], ['tablet', 'Tablet'], ['mobile', 'Mobile']].map(([k, l]) => `<button type="button" class="seg-btn ${vp === k ? 'active' : ''}" data-action="set-preview-viewport" data-vp="${k}">${l}</button>`).join('')}
          </div>
        </div>
        <div class="between" style="gap:8px;flex-wrap:wrap">
          <span class="quiet" style="font-size:11.5px">${esc(opt.tagline || '')}${opt.fonts ? ` · <span class="mono muted">${esc(opt.fonts)}</span>` : ''}</span>
          <span class="design-swatches">${swatches}</span>
        </div>
      </div>
      <div class="preview-stage ${vp !== 'desktop' ? 'is-framed' : ''}">
        ${blobUrl ? `<iframe class="live-preview-frame vp-${vp}" sandbox="allow-scripts" src="${esc(blobUrl)}" title="${esc(opt.name || 'Design preview')}"></iframe>` : `<div class="preview-empty"><p>Preview HTML unavailable.</p></div>`}
      </div>
      <div class="cx-split-design-foot">
        <button type="button" class="small subtle" data-action="tweak-design-preview" data-idx="${idx}">Tweak this option</button>
        <div class="flex" style="gap:6px;flex-wrap:wrap">
          ${scopedProj ? `<button type="button" class="small primary" data-action="apply-design-preview" data-idx="${idx}" data-mode="direct">${icon('spark')} Apply now (Direct Edit)</button>` : ''}
          ${scopedProj ? `<button type="button" class="small subtle" data-action="apply-design-preview" data-idx="${idx}" data-mode="factory">Send to Factory</button>` : ''}
        </div>
      </div>`;
  } else {
    const url = activeLocalServerUrl();
    const cacheUrl = url ? `${url}${url.includes('?') ? '&' : '?'}_holt_rev=${state.previewRev}` : '';
    bodyHtml = `
      <div class="preview-bar">
        <div class="preview-bar-top">
          <div class="preview-url-box" title="${esc(url || 'No dev server running')}">
            <span class="dot ${url ? 'green live' : 'amber'}"></span>
            <span class="truncate">${esc(url || (state.previewLoading ? 'Starting local server…' : 'Local server stopped'))}</span>
          </div>
          <div class="flex" style="gap:4px;flex-shrink:0">
            ${url ? `<button type="button" class="small subtle" data-action="reload-live-preview" title="Reload preview">${icon('refresh')}</button>` : ''}
            ${url ? `<button type="button" class="small ghost" data-action="open-live-external" title="Open in browser">${icon('external')}</button>` : ''}
          </div>
        </div>
        <div class="preview-bar-vp">
          <div class="seg-group" role="group" aria-label="Preview viewport">
            ${[['desktop', 'Desktop'], ['tablet', 'Tablet'], ['mobile', 'Mobile']].map(([k, l]) => `<button type="button" class="seg-btn ${vp === k ? 'active' : ''}" data-action="set-preview-viewport" data-vp="${k}">${l}</button>`).join('')}
          </div>
          ${url ? `<button type="button" class="small ghost danger" data-action="stop-live-preview">Stop server</button>` : (scopedProj ? `<button type="button" class="small primary" data-action="toggle-live-preview">${icon('play')} Start server</button>` : '')}
        </div>
      </div>
      <div class="preview-stage ${vp !== 'desktop' ? 'is-framed' : ''}">
        ${url
          ? `<iframe class="live-preview-frame vp-${vp}" src="${esc(cacheUrl)}" title="Live app preview"></iframe>`
          : `<div class="preview-empty"><p>${scopedProj ? 'Start the local dev server to preview your running app side-by-side while chatting.' : 'Select a project in Chat to preview its running app.'}</p>${scopedProj ? `<button type="button" class="primary small" data-action="toggle-live-preview">${icon('play')} Start live preview</button>` : ''}</div>`}
      </div>`;
  }

  return `<aside class="cx-split-pane" aria-label="Chat Preview Pane">
    <div class="cx-split-head">
      <div class="cx-split-tabs" role="tablist" aria-label="Preview pane mode">
        <button type="button" class="${tab === 'live' ? 'active' : ''}" data-action="assistant-split-tab" data-tab="live">Live App</button>
        ${hasDesign ? `<button type="button" class="${tab === 'design' ? 'active' : ''}" data-action="assistant-split-tab" data-tab="design">Design Preview (${dp.options.length})</button>` : ''}
      </div>
      <button type="button" class="small ghost" data-action="assistant-close-split" title="Close preview pane">×</button>
    </div>
    ${bodyHtml}
  </aside>`;
}

function renderAssistant() {
  if (!state.assistantLoaded && typeof window !== 'undefined' && window.__TAURI__) {
    state.assistantLoaded = true;
    api('assistant_history', { project: state.project || '', thread_id: state.assistantThreadId || '' }).then(res => {
      state.assistantThreads = Array.isArray(res?.threads) ? res.threads : [];
      state.assistantThreadId = res?.active_thread || state.assistantThreads[0]?.id || '';
      state.assistantMessages = Array.isArray(res?.messages) ? res.messages : [];
      if (state.view === 'assistant') render(true);
    }).catch(() => {});
  }
  const models = enabledAgents();
  if (!state.assistantModel && models.length) {
    try {
      const saved = typeof localStorage !== 'undefined' ? localStorage.getItem('holt.assistant.model') : '';
      state.assistantModel = saved && models.includes(saved) ? saved : models[0];
    } catch {
      state.assistantModel = models[0];
    }
  }
  const projects = Array.from(new Set([
    ...(state.projects || []).map(p => p?.name).filter(Boolean),
    ...Object.keys(state.config?.projects || {}),
  ]));
  if (!state.assistantScope) {
    state.assistantScope = state.project || 'all';
  }
  const scopeVal = state.assistantScope || 'all';
  const scopedProj = scopeVal !== 'all' ? scopeVal : '';
  const chatMode = scopedProj ? (state.assistantMode || 'direct') : 'auto';
  const threads = state.assistantThreads || [];
  const activeThread = threads.find(t => t.id === state.assistantThreadId);
  const activeTitle = activeThread?.title || 'New conversation';
  const msgs = state.assistantMessages || [];
  const activeWorkers = (state.runs || []).filter(r => ['running', 'starting', 'checking'].includes(r.status)).length;
  const scopedActiveRun = scopedProj
    ? (state.runs || []).find(r => r.project === scopedProj && ['queued', 'starting', 'running', 'checking', 'merging'].includes(r.status))
    : null;

  const renderThreadRow = (t) => {
    const active = t.id === state.assistantThreadId;
    return `<div class="cx-chat-row cx-chat-nested ${active ? 'active' : ''}">
      <button type="button" class="cx-chat-btn" data-action="assistant-select-thread" data-thread="${esc(t.id)}" title="${esc(t.title || 'New conversation')}">
        <span>${esc(t.title || 'New conversation')}</span>
      </button>
      <button type="button" class="cx-chat-del" data-action="assistant-delete-thread" data-thread="${esc(t.id)}" title="Delete conversation" aria-label="Delete conversation">×</button>
    </div>`;
  };
  if (!state.assistantExpandedGroups) state.assistantExpandedGroups = new Set(['all', ...(scopedProj ? [scopedProj] : [])]);
  const allThreads = threads.filter(t => !(t.project || ''));
  const allExpanded = state.assistantExpandedGroups.has('all');
  const allGroupHtml = `
    <div class="cx-proj-group ${scopeVal === 'all' ? 'is-active' : ''}">
      <div class="cx-proj-head">
        <button type="button" class="cx-proj-toggle" data-action="assistant-select-project-group" data-project="all">
          <span class="cx-proj-chev">${allExpanded ? '▾' : '▸'}</span>
          <span class="cx-proj-name">All Projects</span>
          <span class="cx-proj-count">${allThreads.length}</span>
        </button>
        <button type="button" class="cx-proj-add" data-action="assistant-new-thread" data-project="" title="New All Projects chat">+</button>
      </div>
      ${allExpanded ? `<div class="cx-proj-chats">${allThreads.length ? allThreads.map(renderThreadRow).join('') : `<div class="muted mono" style="padding:6px 8px 6px 22px;font-size:10px">No general chats yet</div>`}</div>` : ''}
    </div>`;
  const projectGroupsHtml = projects.length
    ? `<div class="cx-rail-label" style="margin-top:10px">Projects (${projects.length})</div>` + projects.map(pName => {
        const pThreads = threads.filter(t => (t.project || '') === pName);
        const isActiveGroup = scopedProj === pName;
        const isExpanded = state.assistantExpandedGroups.has(pName);
        const pLive = (state.runs || []).some(r => r.project === pName && ['starting', 'running', 'checking', 'merging'].includes(r.status));
        return `<div class="cx-proj-group ${isActiveGroup ? 'is-active' : ''}">
          <div class="cx-proj-head">
            <button type="button" class="cx-proj-toggle" data-action="assistant-select-project-group" data-project="${esc(pName)}">
              <span class="cx-proj-chev">${isExpanded ? '▾' : '▸'}</span>
              ${pLive ? '<span class="dot blue live" style="width:6px;height:6px;flex:none"></span>' : ''}
              <span class="cx-proj-name">${esc(pName)}</span>
              <span class="cx-proj-count">${pThreads.length}</span>
            </button>
            <button type="button" class="cx-proj-add" data-action="assistant-new-thread" data-project="${esc(pName)}" title="New chat in ${esc(pName)}">+</button>
          </div>
          ${isExpanded ? `<div class="cx-proj-chats">${pThreads.length ? pThreads.map(renderThreadRow).join('') : `<div class="muted mono" style="padding:6px 8px 6px 22px;font-size:10px">No chats yet — click +</div>`}</div>` : ''}
        </div>`;
      }).join('')
    : `<div class="cx-rail-label" style="margin-top:10px">Projects (0)</div><div class="muted mono" style="padding:6px 8px;font-size:10px;line-height:1.5">No projects yet — describe an idea in All Projects chat to start one.</div>`;
  const threadListHtml = allGroupHtml + projectGroupsHtml;

  const renderChatThinkingBox = (thinkingText, key, isLive = false, liveSteps = []) => {
    const bodyText = String(thinkingText || '').trim();
    const stepsList = Array.isArray(liveSteps) ? liveSteps.filter(Boolean) : [];
    const latestStep = stepsList[stepsList.length - 1] || (chatMode === 'preview' ? 'Generating visual design previews…' : 'Thinking…');
    if (!isLive && !bodyText) return '';
    const isOpen = Boolean(state.openDetails?.get(`${state.view}:${key}`));
    const content = [
      ...(stepsList.length ? [stepsList.map(s => `• ${s}`).join('\n')] : []),
      ...(bodyText ? [bodyText] : []),
    ].join('\n\n') || latestStep;
    return `<details class="thinking-box ${isLive ? 'is-live' : ''}" data-details-key="${esc(key)}" ${isOpen ? 'open' : ''} style="margin-bottom:10px">
      <summary class="thinking-summary">
        <span class="thinking-lead">${isLive ? '<span class="dot blue live"></span>' : '<span class="thinking-check">▸</span>'}<strong>${isLive ? esc(latestStep) : 'Thought process'}</strong></span>
        <span class="mono muted" style="font-size:10px">${isLive ? 'live' : `${Math.max(1, bodyText.split('\n').length)} lines`}</span>
      </summary>
      <pre class="thinking-body" data-scroll-key="think-body-${esc(key)}">${esc(content)}</pre>
    </details>`;
  };

  const bodyHtml = msgs.length
    ? `<div class="cx-col">${msgs.map((m, msgIdx) => {
        if (m.role === 'owner') {
          return `<div class="cx-msg-user">${esc(m.text || '')}</div>`;
        }
        const receipts = Array.isArray(m.actions) ? m.actions : [];
        const createdCards = receipts
          .filter(r => r.ok && r.type === 'create_project' && String(r.summary || '').startsWith('created_project:'))
          .map(r => {
            const pName = String(r.summary).slice('created_project:'.length).trim();
            return `<div class="panel pad between" style="margin-top:10px;border-left:2px solid var(--accent);gap:12px;flex-wrap:wrap">
              <div>
                <div class="eyebrow" style="color:var(--accent)">Project Created</div>
                <strong style="font-size:13.5px">${esc(pName)}</strong>
                <div class="muted" style="font-size:11.5px;margin-top:2px">Kickoff is preparing your proposal — open the project to review &amp; build.</div>
              </div>
              <div class="flex" style="gap:6px">
                <button type="button" class="primary small" data-action="open-created-project" data-project="${esc(pName)}" data-target-view="next">Review Kickoff →</button>
                <button type="button" class="subtle small" data-action="open-created-project" data-project="${esc(pName)}" data-target-view="factory">Open project</button>
              </div>
            </div>`;
          }).join('');
        const regularReceipts = receipts.filter(r => !(r.ok && r.type === 'create_project' && String(r.summary || '').startsWith('created_project:')));
        const recHtml = regularReceipts.length
          ? `<div class="cx-receipts">${regularReceipts.map(r => `<div class="cx-receipt ${r.ok ? 'is-ok' : 'is-err'}"><span>${r.ok ? '✓' : '✗'}</span><strong>${esc(r.type || 'action')}</strong><span>${esc(r.summary || r.detail || '')}</span></div>`).join('')}</div>`
          : '';
        const thinkingHtml = renderChatThinkingBox(m.thinking || '', `chat-think-${msgIdx}`, false, []);
        const previews = Array.isArray(m.design_previews) ? m.design_previews : [];
        const previewsHtml = previews.length
          ? `<div class="design-preview-grid">${previews.map((opt, idx) => {
              const blobUrl = designBlobUrl(opt.html || '');
              const swatches = (opt.palette || []).slice(0, 5).map(c => `<span class="design-swatch" style="background:${esc(c)}" title="${esc(c)}"></span>`).join('');
              return `<div class="design-card">
                <div class="design-iframe-wrap">${blobUrl ? `<iframe class="design-iframe-thumb" sandbox="allow-scripts" src="${esc(blobUrl)}" title="${esc(opt.name || `Option ${idx + 1}`)}"></iframe>` : ''}</div>
                <div class="design-card-body">
                  <div class="design-card-title"><strong>${esc(opt.name || `Direction ${idx + 1}`)}</strong><span class="design-swatches">${swatches}</span></div>
                  <div class="design-card-tag">${esc(opt.tagline || '')}</div>
                  ${opt.fonts ? `<div class="design-card-fonts">${esc(opt.fonts)}</div>` : ''}
                  <div class="design-card-actions">
                    <button type="button" class="small subtle" data-action="inspect-design-preview" data-msg-idx="${msgIdx}" data-idx="${idx}">Inspect ↗</button>
                    <button type="button" class="small ghost" data-action="tweak-design-preview" data-msg-idx="${msgIdx}" data-idx="${idx}">Tweak</button>
                    ${scopedProj ? `<button type="button" class="small primary" data-action="apply-design-preview" data-msg-idx="${msgIdx}" data-idx="${idx}" data-mode="direct">Approve &amp; build</button>` : ''}
                  </div>
                </div>
              </div>`;
            }).join('')}</div>`
          : '';
        const pendingActs = Array.isArray(m.pending_actions) ? m.pending_actions : [];
        const pendingHtml = pendingActs.length
          ? `<div class="panel pad" style="margin-top:10px;border-left:2px solid var(--amber)">
              <div class="eyebrow amber" style="margin-bottom:6px">Confirmation required (${pendingActs.length})</div>
              <div class="stack" style="gap:4px;margin-bottom:10px">${pendingActs.map(pa => `<div class="mono" style="font-size:11px"><strong>${esc(pa.type || 'action')}</strong> ${esc(JSON.stringify(pa).slice(0, 120))}</div>`).join('')}</div>
              <div class="flex" style="gap:8px">
                <button type="button" class="primary small" data-action="assistant-confirm" data-msg="${esc(String(m.id ?? ''))}">Confirm &amp; run</button>
                <button type="button" class="ghost small" data-action="assistant-cancel" data-msg="${esc(String(m.id ?? ''))}">Cancel</button>
              </div>
            </div>`
          : '';
        return `<div class="cx-msg-ai">
          <div class="cx-msg-meta"><span>${esc(modelDisplayName(m.agent || 'holt'))}</span>${m.at ? `<span>${fmtTime(m.at)}</span>` : ''}</div>
          ${thinkingHtml}
          <div class="cx-msg-body md-body">${renderMarkdown(m.text || '')}</div>
          ${createdCards}${previewsHtml}${recHtml}${pendingHtml}
        </div>`;
      }).join('')}${state.assistantSending ? `<div class="cx-msg-ai"><div class="cx-msg-meta"><span>${esc(modelDisplayName(state.assistantLiveThinking?.model || state.assistantModel || 'holt'))}</span></div>${renderChatThinkingBox(state.assistantLiveThinking?.thinking || '', 'chat-live-think', true, state.assistantLiveThinking?.steps || [])}</div>` : ''}${scopedActiveRun ? `<div style="margin-top:6px">${renderThinkingTrace(scopedActiveRun, { key: `chat-run-${scopedActiveRun.id}` })}</div>` : ''}</div>`
    : `<div class="cx-empty">
        <div class="cx-empty-logo">${mark}</div>
        <h2>${scopedProj ? `Holt Chat · ${esc(scopedProj)}` : 'Holt Chat'}</h2>
        <p class="quiet">${scopedProj ? 'Preview visual designs before building, edit your app directly with live preview, or hand off big features to Factory.' : 'Control every project, model, limit, route, and setting — or pick a project to edit code & preview designs.'}</p>
        <div class="cx-quick-grid">
          ${scopedProj ? `
            <button type="button" class="cx-quick-card" data-action="assistant-chip" data-mode="preview" data-prompt="Show me 3 distinct visual design directions for this app before editing anything"><strong>Preview 3 UI designs</strong><small>See clickable HTML/CSS mockups before building</small></button>
            <button type="button" class="cx-quick-card" data-action="assistant-chip" data-prompt="Give me a status overview of all features and what should be improved next"><strong>App overview &amp; next steps</strong><small>Inspect features, bugs &amp; suggested upgrades</small></button>
            <button type="button" class="cx-quick-card" data-action="assistant-toggle-split"><strong>Open Live Preview</strong><small>View your running app side-by-side while editing</small></button>
            <button type="button" class="cx-quick-card" data-action="assistant-chip" data-mode="factory" data-prompt="Propose the next wave of high-impact features for this app"><strong>Plan next wave (Factory)</strong><small>Spin up parallel autonomous feature builds</small></button>
          ` : `
            <button type="button" class="cx-quick-card" data-action="assistant-chip" data-prompt="Give me a status overview across all projects"><strong>Status overview</strong><small>Active runs, shipped features &amp; blockers</small></button>
            <button type="button" class="cx-quick-card" data-action="assistant-chip" data-prompt="Unlock all token limits and raise output cap to 64k"><strong>Limits &amp; output tokens</strong><small>Adjust concurrency, timeouts &amp; model caps</small></button>
            <button type="button" class="cx-quick-card" data-action="assistant-chip" data-prompt="Start the dev server for the active project"><strong>Start dev server</strong><small>Launch preview or deploy any project</small></button>
            <button type="button" class="cx-quick-card" data-action="assistant-chip" data-prompt="Set main area blur to 14px and panel blur to 18px"><strong>Tweak appearance</strong><small>Adjust blur, tint, or switch views live</small></button>
          `}
        </div>
      </div>`;

  const placeholderText = state.assistantRefiningOption
    ? `Describe how to tweak "${state.assistantRefiningOption.name}" (e.g. warmer colors, bigger chart)…`
    : chatMode === 'preview'
      ? `Describe the look, vibe, or screen you want to preview for ${scopedProj}…`
      : chatMode === 'factory'
        ? `Describe features to plan & build autonomously in ${scopedProj}…`
        : scopedProj
          ? `Ask to edit ${scopedProj}, preview UI designs, run commands, or change any setting…`
          : 'Ask about any project, change settings, route models, start dev servers…';

  const sendLabel = state.assistantSending
    ? 'Working…'
    : chatMode === 'preview'
      ? 'Preview designs'
      : chatMode === 'factory'
        ? 'Plan & build'
        : 'Send';

  return `<div class="cx-window ${state.assistantSplitOpen ? 'has-split' : ''}">
    <aside class="cx-rail">
      <div class="cx-rail-top" data-tauri-drag-region>
        <span class="cx-brand" data-tauri-drag-region>${mark}<span data-tauri-drag-region>Chat</span></span>
        <button type="button" class="cx-back" data-view="factory" title="Return to Factory">← Factory</button>
      </div>
      <button type="button" class="cx-new-btn" data-action="assistant-new-thread" data-project="${esc(scopedProj)}">
        <span>+ New chat${scopedProj ? ` · ${esc(scopedProj)}` : ''}</span>
      </button>
      <div class="cx-rail-list" data-scroll-key="cx-rail-list">${threadListHtml}</div>
      <div class="cx-rail-foot">
        <div>${projects.length} project${projects.length === 1 ? '' : 's'} · ${activeWorkers} active</div>
        <div class="truncate">${esc(state.assistantModel ? modelDisplayName(state.assistantModel) : 'auto')}</div>
      </div>
    </aside>
    <div class="cx-canvas">
      <header class="cx-head" data-tauri-drag-region>
        <span class="cx-head-title" data-tauri-drag-region>${esc(activeTitle)}</span>
        <div class="flex" style="gap:8px;align-items:center">
          ${scopedProj ? `<button type="button" class="small ghost" data-action="assistant-set-scope" data-scope="all" title="Switch to All Projects chat">All Projects</button>` : `<span class="mono muted" style="font-size:10.5px;padding:0 6px">All Projects</span>`}
          ${scopedProj || state.activeDesignPreview ? `<button type="button" class="small ${state.assistantSplitOpen ? 'primary' : 'subtle'}" data-action="assistant-toggle-split" title="Toggle Live App &amp; Design Preview split pane">${icon('external')} ${state.assistantSplitOpen ? 'Preview on' : 'Preview'}</button>` : ''}
          ${msgs.length ? `<button type="button" class="small ghost" data-action="assistant-clear">Clear</button>` : ''}
        </div>
      </header>
      <div class="cx-stream" id="cmd-stream" data-scroll-key="cmd-stream">${bodyHtml}</div>
      <div class="cx-composer-zone">
        ${state.assistantRefiningOption ? `<div class="cx-refining-chip"><span>✦ Tweaking mockup: <strong>${esc(state.assistantRefiningOption.name || 'Option')}</strong></span><button type="button" class="small ghost" data-action="clear-refining-design">×</button></div>` : ''}
        <form class="cx-composer-box" id="assistant-form">
          <textarea id="assistant-input" data-no-auto-mic="1" rows="2" placeholder="${esc(placeholderText)}" ${state.assistantSending ? 'disabled' : ''}></textarea>
          <div class="cx-composer-bar">
            <div class="flex" style="gap:6px;align-items:center;flex-wrap:wrap">
              ${scopedProj ? `<div class="cx-mode-seg" role="group" aria-label="Chat mode">
                <button type="button" class="${chatMode === 'direct' ? 'active' : ''}" data-action="assistant-set-mode" data-mode="direct" title="Fast direct edits &amp; live preview">Direct Edit</button>
                <button type="button" class="${chatMode === 'preview' ? 'active' : ''}" data-action="assistant-set-mode" data-mode="preview" title="Generate clickable HTML/CSS design mockups before editing code">Preview Design</button>
                <button type="button" class="${chatMode === 'factory' ? 'active' : ''}" data-action="assistant-set-mode" data-mode="factory" title="Plan &amp; build structured features in Factory">Factory Plan</button>
              </div>` : ''}
              <select id="assistant-scope-select" class="cx-mini-sel" aria-label="Project scope">
                <option value="all" ${scopeVal === 'all' ? 'selected' : ''}>All projects</option>
                ${projects.map(p => `<option value="${esc(p)}" ${scopeVal === p ? 'selected' : ''}>${esc(p)}</option>`).join('')}
              </select>
              <select id="assistant-model-select" class="cx-mini-sel" aria-label="Chat model" ${models.length ? '' : 'disabled'}>
                ${models.length ? models.map(m => `<option value="${esc(m)}" ${m === state.assistantModel ? 'selected' : ''}>${esc(modelDisplayName(m))}</option>`).join('') : '<option value="">No models enabled</option>'}
              </select>
            </div>
            <div class="flex" style="gap:6px;align-items:center">
              <button type="button" class="small subtle cx-mic-inline" data-action="assistant-mic" title="Dictate with Voice API" aria-label="Dictate with Voice API">
                <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"><path d="M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3Z"/><path d="M19 10v2a7 7 0 0 1-14 0v-2"/><line x1="12" y1="19" x2="12" y2="22"/></svg>
              </button>
              <button type="submit" class="primary small" ${state.assistantSending ? 'disabled' : ''}>${sendLabel}</button>
            </div>
          </div>
        </form>
        <div class="cx-hint-line">
          <span>Enter to send · Shift+Enter for newline · ⌘⇧M to dictate</span>
          <span>${scopedProj ? 'Direct edit · Design preview · Factory handoff' : 'Full guarded control · zero key exposure'}</span>
        </div>
      </div>
    </div>
    ${state.assistantSplitOpen ? renderChatSplitPane(scopedProj) : ''}
  </div>`;
}

function applyAssistantUiActions(uiActions = []) {
  for (const ua of uiActions) {
    if (!ua || typeof ua !== 'object') continue;
    if (ua.type === 'switch_view' && ua.view && VIEW_ORDER.includes(ua.view)) {
      state.view = ua.view;
    } else if (ua.type === 'switch_project' && ua.project) {
      state.project = ua.project;
      resetProjectScopedState?.();
    } else if (ua.type === 'set_appearance') {
      const cur = loadAppearance();
      const next = {
        ...cur,
        ...(ua.preset ? { preset: ua.preset } : {}),
        ...(ua.tone === 'warm' || ua.tone === 'cool' ? { tone: ua.tone } : {}),
        ...(typeof ua.panelBlur === 'number' ? { panelBlur: ua.panelBlur } : {}),
        ...(typeof ua.mainBlur === 'number' ? { mainBlur: ua.mainBlur } : {}),
        ...(typeof ua.tint === 'number' ? { tint: ua.tint } : {}),
      };
      saveAppearance(next);
      applyAppearance(next);
      persistAppearanceToBackend(next);
    } else if (ua.type === 'open_modal' && ua.modal) {
      handleAction({ dataset: { action: ua.modal } });
    }
  }
}

async function sendAssistantMessage(rawText, overrideMode = '') {
  const text = String(rawText || '').trim();
  if (!text || state.assistantSending) return;
  const scopeVal = state.assistantScope || state.project || 'all';
  const targetProject = scopeVal !== 'all' ? scopeVal : '';
  const mode = overrideMode || (state.assistantRefiningOption ? 'preview' : (targetProject ? (state.assistantMode || 'direct') : 'auto'));
  const baseOption = state.assistantRefiningOption || null;
  state.assistantRefiningOption = null;
  state.assistantSending = true;
  state.assistantLiveThinking = { active: true, model: state.assistantModel || 'holt', steps: [mode === 'preview' ? 'Generating interactive design previews…' : 'Thinking…'], thinking: '' };
  state.assistantMessages = [...(state.assistantMessages || []), { id: Date.now(), role: 'owner', text, mode, at: new Date().toISOString() }];
  render(true);
  const streamEl = $('#cmd-stream');
  if (streamEl) streamEl.scrollTop = streamEl.scrollHeight;
  let thinkTimer = null;
  if (typeof setInterval !== 'undefined') {
    thinkTimer = setInterval(() => {
      if (!state.assistantSending) return;
      api('assistant_thinking', { thread_id: state.assistantThreadId || '' }).then(res => {
        if (!state.assistantSending || !res?.active) return;
        state.assistantLiveThinking = res;
        if (state.view !== 'assistant') return;
        const liveBox = document.querySelector?.('details[data-details-key="chat-live-think"]');
        if (liveBox) {
          const stepsList = Array.isArray(res.steps) ? res.steps.filter(Boolean) : [];
          const bodyText = String(res.thinking || '').trim();
          const latestStep = stepsList[stepsList.length - 1] || (mode === 'preview' ? 'Generating visual design previews…' : 'Thinking…');
          const content = [
            ...(stepsList.length ? [stepsList.map(s => `• ${s}`).join('\n')] : []),
            ...(bodyText ? [bodyText] : []),
          ].join('\n\n') || latestStep;
          const leadEl = liveBox.querySelector('.thinking-lead strong');
          if (leadEl && leadEl.textContent !== latestStep) leadEl.textContent = latestStep;
          const preEl = liveBox.querySelector('.thinking-body');
          if (preEl && preEl.textContent !== content) {
            const preNearBottom = (preEl.scrollHeight - preEl.scrollTop - preEl.clientHeight) < 36;
            preEl.textContent = content;
            if (preNearBottom) preEl.scrollTop = preEl.scrollHeight;
          }
          return;
        }
        render(true);
      }).catch(() => {});
    }, 650);
  }
  try {
    const payload = {
      thread_id: state.assistantThreadId || '',
      question: text,
      project: targetProject,
      agent: state.assistantModel || '',
      mode,
    };
    if (baseOption) payload.base_option = baseOption;
    const res = await api('assistant_ask', payload);
    if (Array.isArray(res?.threads)) state.assistantThreads = res.threads;
    if (res?.active_thread) state.assistantThreadId = res.active_thread;
    if (Array.isArray(res?.messages)) {
      state.assistantMessages = res.messages;
    } else if (res?.message) {
      state.assistantMessages = [...state.assistantMessages, res.message];
    }
    const newPreviews = Array.isArray(res?.design_previews) ? res.design_previews : (Array.isArray(res?.message?.design_previews) ? res.message.design_previews : []);
    if (newPreviews.length) {
      state.activeDesignPreview = { options: newPreviews, index: 0, project: targetProject };
      state.assistantSplitOpen = true;
      state.assistantSplitTab = 'design';
    }
    if (Array.isArray(res?.ui_actions) && res.ui_actions.length) {
      applyAssistantUiActions(res.ui_actions);
    }
    await refresh(true, true);
  } catch (err) {
    state.assistantMessages = [...state.assistantMessages, {
      id: Date.now() + 1,
      role: 'assistant',
      agent: state.assistantModel || 'holt',
      text: `Error: ${err?.message || err}`,
      actions: [],
      at: new Date().toISOString(),
    }];
  } finally {
    if (thinkTimer) clearInterval(thinkTimer);
    state.assistantSending = false;
    state.assistantLiveThinking = null;
    render(true);
    const s2 = $('#cmd-stream');
    if (s2) s2.scrollTop = s2.scrollHeight;
  }
}

function renderPopoverView() {
  const activeWorkers = (state.runs || []).filter(r => ['running', 'starting', 'checking'].includes(r.status)).length;
  const openNeeds = (state.needs || []).length;
  const pausedAll = (state.projects || []).length > 0 && state.projects.every(p => p.paused);
  document.body.innerHTML = `<div class="panel pad" style="margin:10px;display:flex;flex-direction:column;gap:12px;height:calc(100vh - 20px)">
    <div class="between">
      <strong style="font-size:14px">Holt Quick View</strong>
      <span class="mono ${state.online ? 'green' : 'red'}" style="font-size:11px">${state.online ? 'ONLINE' : 'OFFLINE'}</span>
    </div>
    <div class="split" style="gap:8px">
      <div class="panel pad"><div class="eyebrow">Active workers</div><div class="mono" style="font-size:18px;margin-top:4px">${activeWorkers}</div></div>
      <div class="panel pad"><div class="eyebrow">Needs you</div><div class="mono amber" style="font-size:18px;margin-top:4px">${openNeeds}</div></div>
    </div>
    <div class="stack" style="gap:6px;overflow:auto;flex:1">
      ${(state.projects || []).map(p => `<div class="between" style="padding:8px 10px;border:1px solid var(--rule);border-radius:4px">
        <span style="font-size:12px;font-weight:500">${esc(p.name)}</span>
        <span class="mono muted" style="font-size:10.5px">${p.paused ? 'Paused' : 'Running'}</span>
      </div>`).join('') || '<p class="muted" style="font-size:12px">No projects registered yet.</p>'}
    </div>
    <div class="flex" style="gap:8px;flex-wrap:wrap">
      <button type="button" class="primary small" id="pop-open">Open Holt</button>
      <button type="button" class="small subtle" id="pop-toggle">${pausedAll ? 'Resume all' : 'Pause all'}</button>
    </div>
  </div>`;
  $('#pop-open')?.addEventListener('click', () => window.__TAURI__?.core?.invoke?.('show_main_now'));
  $('#pop-toggle')?.addEventListener('click', async () => {
    await api(pausedAll ? 'resume' : 'pause', {}).catch(() => {});
    await refresh(true, true);
  });
}

function render(force = false) {
  if (IS_POPOVER && typeof document !== 'undefined' && document.body) {
    renderPopoverView();
    return;
  }
  if (typeof document !== 'undefined' && document.body?.classList) {
    document.body.classList.toggle('mode-assistant', state.view === 'assistant');
  }
  renderNav();
  const main = $('#main');
  if (!main) return;
  // Never wipe out #main during background polls while typing, recording Voice Dictation, or holding a custom dropdown open.
  const active = document.activeElement;
  if (!force && ((active && main.contains(active) && ['TEXTAREA', 'INPUT', 'SELECT'].includes(active.tagName)) || activeVoiceSession || activeHsClose)) {
    return;
  }
  const pages = {
    assistant: renderAssistant,
    factory: renderFactory,
    next: renderNext,
    runs: renderRuns,
    usage: renderUsage,
    direction: renderDirection,
    workflow: renderWorkflow,
    models: renderModels,
    routing: renderRouting,
    settings: renderSettings,
  };
  const sameView = state._lastMainView === state.view;
  const nextHtml = (pages[state.view] || renderFactory)();
  // Strip live elapsed-duration text inside [data-live-since] so 1s timer ticks don't defeat memoization.
  const stableSig = nextHtml.replace(/(data-live-since="[^"]*">)[^<]*(<\/span>)/g, '$1$2');
  if (!force && sameView && stableSig === state._lastMainSig) {
    return;
  }
  const detailsKey = (el) => el.dataset?.detailsKey || el.querySelector?.('summary')?.textContent?.trim().slice(0, 60) || '';
  if (!state.openDetails) state.openDetails = new Map();
  main.querySelectorAll?.('details')?.forEach((el) => {
    const k = detailsKey(el);
    if (k) state.openDetails.set(`${state.view}:${k}`, Boolean(el.open));
  });
  const scrollSelector = '[data-scroll-key], textarea, pre, .rail, .tool-feed, .code, .md-body';
  const prevScrolls = new Map();
  const prevWinY = sameView && typeof window !== 'undefined' ? window.scrollY : 0;
  const prevMainY = sameView ? main.scrollTop : 0;
  if (sameView) {
    main.querySelectorAll?.(scrollSelector)?.forEach((el, idx) => {
      if (el.scrollTop > 0) {
        const k = el.dataset?.scrollKey || (el.id ? `#${el.id}` : `${el.tagName}:${idx}`);
        prevScrolls.set(k, el.scrollTop);
      }
    });
  }
  const prevThread = sameView ? (main.querySelector?.('.workspace .thread') || null) : null;
  const prevScrollTop = prevThread ? prevThread.scrollTop : null;
  const wasNearBottom = prevThread
    ? (prevThread.scrollHeight - prevThread.scrollTop - prevThread.clientHeight) < 40
    : true;
  const prevCmdStream = sameView ? (main.querySelector?.('#cmd-stream') || null) : null;
  const prevCmdScrollTop = prevCmdStream ? prevCmdStream.scrollTop : null;
  const cmdWasNearBottom = prevCmdStream
    ? (prevCmdStream.scrollHeight - prevCmdStream.scrollTop - prevCmdStream.clientHeight) < 48
    : false;
  const prevIframe = sameView ? (main.querySelector?.('#live-preview-iframe') || null) : null;
  const prevIframeSrc = prevIframe?.dataset?.previewSrc || '';
  state._lastMainHtml = nextHtml;
  state._lastMainSig = stableSig;
  state._lastMainView = state.view;
  main.innerHTML = nextHtml;
  if (!sameView && main.classList) {
    main.classList.remove('view-entering');
    void main.offsetWidth;
    main.classList.add('view-entering');
    setTimeout(() => main.classList?.remove('view-entering'), 240);
  }
  if (prevIframe && prevIframeSrc) {
    const nextIframe = main.querySelector?.('#live-preview-iframe');
    if (nextIframe && nextIframe.dataset?.previewSrc === prevIframeSrc && nextIframe.replaceWith) {
      prevIframe.className = nextIframe.className;
      nextIframe.replaceWith(prevIframe);
    }
  }
  scheduleTraceTypewriter();
  main.querySelectorAll?.('details')?.forEach((el) => {
    const k = detailsKey(el);
    if (k && state.openDetails.has(`${state.view}:${k}`)) {
      el.open = state.openDetails.get(`${state.view}:${k}`);
    }
  });
  if (sameView) {
    main.querySelectorAll?.(scrollSelector)?.forEach((el, idx) => {
      const k = el.dataset?.scrollKey || (el.id ? `#${el.id}` : `${el.tagName}:${idx}`);
      if (prevScrolls.has(k)) {
        el.scrollTop = prevScrolls.get(k);
      }
    });
    main.scrollTop = prevMainY;
    if (typeof window !== 'undefined' && typeof window.scrollTo === 'function') {
      window.scrollTo(0, prevWinY);
    }
  }
  const nextThread = main.querySelector?.('.workspace .thread') || null;
  if (nextThread) {
    if (wasNearBottom || prevScrollTop === null) {
      nextThread.scrollTop = nextThread.scrollHeight;
    } else {
      nextThread.scrollTop = prevScrollTop;
    }
  }
  const nextCmdStream = main.querySelector?.('#cmd-stream') || null;
  if (nextCmdStream && prevCmdScrollTop !== null) {
    if (cmdWasNearBottom && prevCmdScrollTop > 0) {
      nextCmdStream.scrollTop = nextCmdStream.scrollHeight;
    } else {
      nextCmdStream.scrollTop = prevCmdScrollTop;
    }
  }
  hydrate(main);
}

function stopLiveFeed() {
  if (liveFeedTimer) { clearInterval(liveFeedTimer); liveFeedTimer = null; }
  state.liveModal = null;
}

function showModal(title, body, foot = '', keepLive = false) {
  if (!keepLive) stopLiveFeed();
  const m = $('#modal');
  if (!m) return;
  m.classList?.remove('modal-wide');
  if (m.dataset) delete m.dataset.lockBackdrop;
  m.setAttribute?.('closedby', 'any');
  m.returnValue = '';
  m.innerHTML = `<div class="modal-head"><h1 id="modal-title">${esc(title)}</h1><button type="button" class="iconbtn ghost" data-action="close-modal" aria-label="Close dialog">${icon('close')}</button></div><div id="modal-error" class="error-strip" role="alert" hidden></div><div class="modal-body">${body}</div>${foot ? `<div class="modal-foot">${foot}</div>` : ''}`;
  if (!m.open) m.showModal();
  hydrate(m);
}

function renderDiffHtml(diff, itemId = '') {
  let curFile = '';
  let newLine = 0;
  return `<table class="diff-table"><tbody>${String(diff || '').split('\n').map((line, idx) => {
    if (line.startsWith('+++ b/')) curFile = line.slice(6).trim();
    const hunk = line.match(/^@@ -\d+(?:,\d+)? \+(\d+)/);
    if (hunk) newLine = Number(hunk[1]) - 1;
    const isAdd = line.startsWith('+') && !line.startsWith('+++');
    const isDel = line.startsWith('-') && !line.startsWith('---');
    if (!isDel && !line.startsWith('@@') && !line.startsWith('diff ') && !line.startsWith('index ') && !line.startsWith('---') && !line.startsWith('+++')) {
      newLine += 1;
    }
    const cls = isAdd ? 'add' : isDel ? 'del' : '';
    const canCmt = itemId && curFile && (isAdd || isDel || (!line.startsWith('@@') && !line.startsWith('diff ') && !line.startsWith('index ') && !line.startsWith('---') && !line.startsWith('+++')));
    const lnDisplay = newLine > 0 ? newLine : idx + 1;
    return `<tr class="${cls}"><td class="ln">${lnDisplay}</td><td>${canCmt ? `<button type="button" class="diff-cmt-btn" data-action="comment-line" data-id="${esc(itemId)}" data-file="${esc(curFile)}" data-line="${lnDisplay}" title="Comment on ${esc(curFile)}:${lnDisplay}">+</button>` : ''}${esc(line)}</td></tr>`;
  }).join('')}</tbody></table>`;
}

async function openFeatureModal(id, initialTab = 'overview', focusRunId = null) {
  if (!id) return;
  stopLiveFeed();
  state.liveModal = { id, tab: initialTab, runId: focusRunId };
  await renderFeatureModal();
  liveFeedTimer = setInterval(async () => {
    const m = $('#modal');
    if (!m?.open || !state.liveModal) { stopLiveFeed(); return; }
    if (state.liveModal.tab === 'live') {
      await renderFeatureModal();
    }
  }, 2000);
}

async function renderFeatureModal() {
  const ctx = state.liveModal;
  if (!ctx) return;
  const { id, tab, runId } = ctx;
  await ensureItemDetail(id);
  const f = state.items.find(i => i.id === id);
  const itemRuns = projectRuns().filter(r => r.item === id);
  const activeRun = (runId && itemRuns.find(r => r.id === Number(runId)))
    || itemRuns.find(r => ['running', 'starting', 'checking'].includes(r.status))
    || itemRuns[0]
    || null;
  let liveData = null;
  if (activeRun) {
    try { liveData = await api('run_log', { id: activeRun.id }); } catch (_) {}
  }
  const title = f ? `${f.id} · ${f.title}` : `${id} · Live feed`;
  const detail = state.itemDetails[id] || {};
  const rawBody = (detail.text || '').split('---').slice(2).join('---').trim();
  const stage = f ? itemStage(f) : (activeRun?.status || 'running');
  const isLive = activeRun && ['running', 'starting', 'checking'].includes(activeRun.status);
  const isPlanning = itemRuns.some(r => r.stage === 'plan' && r.status !== 'cancelled' && r.status !== 'merged');
  const hasPlan = Boolean(f && ((f.steps || []).length > 0 || (f.done_when || []).length > 0));
  const wf = state.telemetry?.workflow || {};
  const checks = state.telemetry?.default_checks || [];
  const latestEv = (detail.evidence || [])[0] || {};

  const modalTabs = `<div class="tabs" role="tablist" style="margin:-6px 0 18px">${[
    ['overview', 'Overview & Plan'],
    ['live', `Live feed${isLive ? ' ●' : ''}`],
    ['changes', 'Changes & Checks'],
  ].map(([k, l]) => `<button type="button" role="tab" aria-selected="${tab === k}" data-modal-tab="${k}">${l}</button>`).join('')}</div>`;

  let pane = '';
  if (tab === 'overview') {
    pane = `
      <div class="between" style="margin-bottom:16px">
        ${tag(isPlanning ? 'Planning…' : stageLabel(stage), stage === 'ready' || stage === 'shipped' ? 'green' : stage === 'idea' && !isPlanning ? 'amber' : 'blue')}
        <span class="mono muted">${esc(id)} · Impact ${esc(f?.impact || 'M')} · Effort ${esc(f?.effort || 'S')} · ${esc(f?.pillar || 'core')}</span>
      </div>
      <div class="section-label">What this feature does (Idea & Planner Design)</div>
      <div class="panel pad" style="background:#1e1d1b;margin-bottom:18px">
        <p style="font-size:13px;line-height:1.75;white-space:pre-wrap;color:var(--ink)">${esc(rawBody || f?.title || 'Project-level stage run.')}</p>
      </div>
      <div class="section-label">Implementation & execution plan</div>
      ${hasPlan ? `
        <div class="panel pad" style="background:#1e1d1b;margin-bottom:14px">
          <div class="mini-grid" style="margin-top:0;margin-bottom:14px">
            <div><small>WORKFLOW PROFILE</small><span>${esc(wf.profile === 'auto' ? (state.telemetry?.detected_profile || 'web') : (wf.profile || 'web'))}</span></div>
            <div><small>DELEGATION</small><span>${esc(modelDisplayName(routeModel('plan')))} → ${esc(modelDisplayName(routeModel('build')))}</span></div>
          </div>
          ${(f.done_when || []).length ? `<div class="section-label" style="margin-top:6px">Outcomes (done when)</div>${f.done_when.map(o => `<div class="step">${icon('check')}<div>${esc(o)}</div></div>`).join('')}` : ''}
          ${(f.steps || []).length ? `<div class="section-label" style="margin-top:14px">Execution steps</div>${f.steps.map(s => {
            const sr = itemRuns.find(r => r.step === s.n && r.stage === 'build');
            return `<div class="step"><span class="mono muted">${String(s.n).padStart(2, '0')}</span><div><strong>${esc(s.title)}</strong><small>Effort ${esc(s.effort || 'S')} · ${esc(sr?.status || s.status || 'planned')} · ${esc(sr?.agent || routeModel('build'))}</small></div></div>`;
          }).join('')}` : ''}
          ${checks.length ? `<div class="section-label" style="margin-top:14px">Verification checks</div><div class="mono quiet">${checks.map(c => `${esc(c.name)}: ${esc(c.run)}`).join(' · ')}</div>` : ''}
        </div>
      ` : `
        <div class="panel pad" style="background:#1e1d1b;margin-bottom:14px">
          <p class="muted" style="font-size:12px">${isPlanning ? 'Planner is currently scoping this feature into micro-steps and acceptance criteria…' : 'Hasn’t been planned yet. Click Approve & build to generate the implementation plan.'}</p>
        </div>
      `}`;
  } else if (tab === 'live') {
    const r = liveData?.run || activeRun;
    const events = liveData?.events || [];
    pane = r ? `
      <div class="between" style="margin-bottom:14px">
        <span class="inline">${tag(r.status.replace('_', ' '), isLive ? 'blue' : r.status === 'merged' ? 'green' : ['failed', 'needs_owner'].includes(r.status) ? 'red' : 'amber')}${isLive ? '<span class="mono blue">LIVE FEED · AUTO-UPDATING</span>' : ''}</span>
        <span class="mono muted">Run #${r.id} · ${esc(r.stage)}${r.step ? ` step ${r.step}` : ''} · ${esc(r.agent || 'foreman')} · ${fmtDur(r.started, r.ended)}</span>
      </div>
      ${r.summary ? `<div class="panel pad" style="background:#1e1d1b;margin-bottom:14px"><span class="eyebrow">Current status</span><p style="margin-top:6px;font-size:12px;color:var(--ink)">${esc(r.summary)}</p></div>` : ''}
      <div class="section-label">Live work log</div>
      <pre class="code panel pad" style="background:#1e1d1b;max-height:240px;overflow:auto;margin-bottom:14px">${esc(liveData?.work_log || 'Waiting for worker to write progress to its work log…')}</pre>
      <div class="section-label">Recent events (${events.length})</div>
      <div class="panel pad code" style="background:#1e1d1b;max-height:160px;overflow:auto">${events.map(e => esc(`${fmtTime(e.at)} · ${e.kind}: ${e.detail || e.to_status || ''}`)).join('\n') || 'No events recorded yet.'}</div>
    ` : '<div class="empty">No runs have started for this feature yet.</div>';
  } else {
    pane = `
      <div class="section-label">Changed files & diff summary</div>
      <pre class="code panel pad" style="background:#1e1d1b;margin-bottom:14px">${esc(liveData?.diff_stat || latestEv.diff || 'No changes committed on a branch yet.')}</pre>
      <div class="section-label">Latest verification check output</div>
      <pre class="code panel pad" style="background:#1e1d1b;max-height:220px;overflow:auto">${esc(latestEv.checks || 'No check run recorded yet.')}</pre>
    `;
  }

  const foot = `
    <button type="button" class="small" data-action="close-modal">Close</button>
    ${f ? `<button type="button" class="small danger" data-action="confirm-delete-item" data-id="${esc(f.id)}" data-title="${esc(f.title)}">Delete</button>` : ''}
    ${f ? `<button type="button" class="small subtle" data-feature="${esc(f.id)}" data-action="close-modal">Open in Factory</button>` : ''}
    ${activeRun?.status === 'queued' ? `<button type="button" class="primary small" data-action="start-run" data-id="${activeRun.id}">Start now</button>` : ''}
    ${isLive && activeRun ? `<button type="button" class="small danger" data-action="stop-run" data-id="${activeRun.id}">Stop run</button>` : ''}
    ${f && stage === 'idea' && !isPlanning ? `<button type="button" class="primary small" data-action="approve-idea" data-id="${esc(f.id)}">Approve & build ${icon('arrow')}</button>` : f ? `<button type="button" class="primary small" data-action="preview-item" data-id="${esc(f.id)}">Try the feature</button>` : ''}
  `;
  showModal(title, modalTabs + pane, foot, true);
}

async function ensureAndOpenDevServer() {
  let liveServer = (state.telemetry?.processes || []).find(
    p => p.running && p.project === state.project && p.url && /^https?:\/\/(127\.0\.0\.1|localhost)(:\d+)?(\/|$)/.test(p.url)
  );
  if (!liveServer) {
    liveServer = await api('start_dev_server', { project: state.project });
    if (liveServer?.id) {
      state.termProcId = liveServer.id;
    }
    if (!liveServer?.url && liveServer?.id) {
      for (let i = 0; i < 8; i++) {
        await new Promise(r => setTimeout(r, 250));
        const listed = await api('terminal_list', { project: state.project }).catch(() => null);
        const found = (listed?.processes || []).find(p => p.id === liveServer.id);
        if (found?.url) {
          liveServer = found;
          break;
        }
        if (found && !found.running) break;
      }
    }
  }
  const liveUrl = liveServer?.url || '';
  if (liveUrl && /^https?:\/\/(127\.0\.0\.1|localhost)(:\d+)?(\/|$)/.test(liveUrl)) {
    try { if (typeof localStorage !== 'undefined') localStorage.setItem('holt.previewed', '1'); } catch {}
    await api('open_url', { url: liveUrl }).catch(() =>
      api('terminal_run', { project: state.project, command: `open '${liveUrl.replace(/'/g, "'\\''")}'`, background: false, label: 'Open browser' })
    );
    toast(`Opened ${state.project} dev server at ${liveUrl}.`);
    await refresh(true, true);
    return;
  }
  state.termOpen = true;
  state.drawerTab = 'terminal';
  toast('Dev server started — waiting for its localhost URL (check Terminal drawer).');
  await refresh(true, true);
}

async function openPreviewModal(_id) {
  try {
    await ensureAndOpenDevServer();
  } catch (e) {
    toast(e.message || e);
  }
}

async function openReviewModal(runId) {
  try {
    const data = await api('run_diff', { id: Number(runId) });
    state.reviewDiff = data;
    const refRun = projectRuns().find(r => r.id === Number(runId));
    const canApprove = refRun?.status === 'waiting_review';
    showModal(`${canApprove ? 'Review' : 'Diff'} · Run #${runId}`, `
      <p class="muted" style="font-size:11px;margin-bottom:12px">${canApprove ? 'Approve binds your sign-off to this exact verified diff, or request changes to send a targeted fix back to the workhorse.' : `This run is currently "${esc(refRun?.status || 'not waiting for review')}" — inspect its diff below, or click Retry on Next to re-run and verify it.`}</p>
      <div class="panel" style="max-height:360px;overflow:auto;padding:8px">${renderDiffHtml(data.diff, data.run?.item || '')}</div>
      ${canApprove ? `<label class="field" style="margin-top:16px"><span>Review note or requested changes</span><textarea id="review-note-input" rows="3" placeholder="Looks good — or describe what to adjust…">${esc(state.reviewNote)}</textarea></label>` : ''}
    `, `<button type="button" class="small" data-action="close-modal">Close</button>
        ${canApprove ? `<button type="button" class="small danger" data-action="submit-request-changes" data-id="${runId}">Request changes</button>
        <button type="button" class="primary small" data-action="submit-approve-review" data-id="${runId}">Approve & merge</button>` : ''}`);
  } catch (e) {
    toast(e.message || e);
  }
}

async function openRunModal(runId) {
  try {
    const data = await api('run_log', { id: Number(runId) });
    const r = data.run || {};
    const need = projectNeeds().find(n => n.kind === 'failed' && (n.payload?.run === r.id || n.item === r.item));
    const diag = need?.payload?.diagnosis;
    const runShot = (state.telemetry?.events || []).find(ev => ev.kind === 'screenshot' && ev.run === r.id)?.detail || '';
    showModal(`Run #${r.id} · ${r.item} (${r.stage})`, `
      <div class="between">${tag(r.status || 'unknown', ['running', 'starting', 'checking'].includes(r.status) ? 'blue' : r.status === 'merged' ? 'green' : 'amber')}<span class="mono muted">${esc(r.branch || 'no branch')}</span></div>
      ${runShot ? `<div class="panel" style="padding:10px 12px;margin-top:8px;background:#1d1c1a">
        <div class="between"><span class="mono green" style="font-size:10px">HEADLESS CHROME CHECK ✓</span><button type="button" class="copy-btn" data-action="open-file-path" data-path="${esc(runShot)}">Open PNG ↗</button></div>
        <small class="muted" style="display:block;margin-top:4px;word-break:break-all;font-size:10px">${esc(runShot.split('/').pop())}</small>
      </div>` : ''}
      <div class="mini-grid">
        <div><small>AGENT / MODEL</small><span>${esc(r.agent || 'foreman')}${r.model ? ` (${esc(r.model)})` : ''}</span></div>
        <div><small>ACCOUNT / DURATION</small><span>${esc(r.account || '—')} · ${fmtDur(r.started, r.ended)}</span></div>
      </div>
      ${diag ? `<div class="rule"></div><div class="section-label blue">Diagnosis · cause: ${esc(diag.cause || 'unknown')}</div><p style="font-size:12px;line-height:1.7;margin-bottom:8px"><strong>What happened:</strong> ${esc(diag.explanation || '')}</p><p class="quiet" style="font-size:12px;line-height:1.7"><strong>Recommended next step:</strong> ${esc(diag.action || '')}</p>` : ''}
      <div class="rule"></div>
      <h3>Live events & work log</h3>
      <pre class="code" style="margin-top:10px;max-height:240px;overflow:auto">${esc(data.work_log || (data.events || []).map(e => `${fmtTime(e.at)} · ${e.kind}: ${e.detail || e.to_status || ''}`).join('\n') || 'No log lines yet.')}</pre>
      ${data.diff_stat ? `<details style="margin-top:14px"><summary class="mono muted" style="cursor:pointer">Diff summary</summary><pre class="code" style="margin-top:8px">${esc(data.diff_stat)}</pre></details>` : ''}
    `, `<button type="button" class="small" data-action="close-modal">Close</button>
        <button type="button" class="small danger" data-action="delete-run" data-id="${r.id}">Delete run</button>
        ${r.status === 'queued' ? `<button type="button" class="primary small" data-action="start-run" data-id="${r.id}">Start now</button>` : ''}
        ${['running', 'starting'].includes(r.status) ? `<button type="button" class="small danger" data-action="stop-run" data-id="${r.id}">Stop run</button>` : ''}
        ${r.status === 'waiting_review' ? `<button type="button" class="primary small" data-action="review-run" data-id="${r.id}">Review yourself</button>` : ''}
        ${r.status === 'merged' && r.stage === 'build' ? `<button type="button" class="small" data-action="undo-run" data-id="${r.id}">Undo merge</button>` : ''}`);
  } catch (e) {
    toast(e.message || e);
  }
}

function openProjectModal(mode = 'new') {
  const switchList = state.projects.length ? `
    <div class="section-label">Your projects</div>
    <div class="stack" style="margin-bottom:18px">${state.projects.map(p => {
      const pRuns = (state.runs || []).filter(r => r.project === p.name && ['starting', 'running', 'checking', 'merging'].includes(r.status)).length;
      const pNeeds = (state.needs || []).filter(n => n.project === p.name).length;
      return `<div class="panel pad between" style="width:100%;padding:10px 14px;gap:10px">
      <button type="button" class="textbtn flex" style="flex:1;min-width:0;text-align:left" data-select-project="${esc(p.name)}">
        <span class="project-icon">${esc(p.name.slice(0, 1).toLowerCase())}.</span>
        <div style="min-width:0"><strong>${esc(p.name)}</strong><small class="muted" style="display:block">${p.paused ? 'Paused' : 'Active'}${pRuns ? ` · ${pRuns} running` : ''}${pNeeds ? ` · ${pNeeds} needs you` : ''}</small></div>
      </button>
      <div class="flex" style="gap:6px;flex-shrink:0">
        ${pRuns ? tag(`${pRuns} live`, 'blue') : ''}
        ${pNeeds ? tag(`${pNeeds} needs you`, 'amber') : ''}
        ${p.name === state.project ? tag('Active', 'blue') : `<button type="button" class="small subtle" data-select-project="${esc(p.name)}">Switch</button>`}
        <button type="button" class="small danger" data-action="confirm-remove-project" data-project="${esc(p.name)}" data-path="${esc(p.path || '')}">Delete</button>
      </div>
    </div>`;
    }).join('')}</div>
  ` : '';
  const tabs = `<div class="tabs" role="tablist" style="margin-bottom:16px">
    <button type="button" role="tab" aria-selected="${mode === 'new'}" data-project-tab="new" class="inline"><span class="mark-sm">${mark}</span> Build a new app</button>
    <button type="button" role="tab" aria-selected="${mode === 'existing'}" data-project-tab="existing" class="inline">${icon('branch')} Add existing repo</button>
  </div>`;
  const enabledModels = enabledAgents();
  const defaultKickoff = enabledModels.find(m => /antigravity|codex|claude|opus|sonnet|gpt|muse|glimmer/i.test(m)) || enabledModels[0] || '';
  const defaultUi = enabledModels.find(m => /antigravity|claude|codex|opus|sonnet|muse|glimmer/i.test(m)) || defaultKickoff;
  const defaultBuilder = enabledModels.find(m => /deepseek|flash|mini|fast|haiku|muse|glimmer/i.test(m)) || enabledModels[0] || '';
  const formBody = mode === 'new' ? `
    <form id="new-app-form" class="new-app-flow">
      <div class="new-app-hero">
        <label class="field-lg">
          <span>App name</span>
          <input name="name" required placeholder="e.g. orbit-drift, snipvault, pocket-habits" autofocus>
        </label>
        <label class="field-lg">
          <span>What are we building?</span>
          <textarea name="pitch" rows="4" required placeholder="Describe your app idea in plain English — Holt will propose features, design a bespoke visual identity, and build it step by step…"></textarea>
        </label>
      </div>
      ${enabledModels.length ? `<div class="model-trio">
        <label class="trio-card">
          <span class="trio-label"><i style="background:${modelColor(defaultKickoff)}"></i>Kickoff &amp; Blueprint</span>
          <select name="kickoff_model">${enabledModels.map(m => `<option value="${esc(m)}" ${m === defaultKickoff ? 'selected' : ''}>${esc(modelDisplayName(m))}</option>`).join('')}</select>
          <small>Plans features, architecture &amp; specs</small>
        </label>
        <label class="trio-card">
          <span class="trio-label"><i style="background:${modelColor(defaultUi)}"></i>UI Builder</span>
          <select name="ui_build_model">${enabledModels.map(m => `<option value="${esc(m)}" ${m === defaultUi ? 'selected' : ''}>${esc(modelDisplayName(m))}</option>`).join('')}</select>
          <small>Builds Phase 1 UI shell &amp; Visual QA</small>
        </label>
        <label class="trio-card">
          <span class="trio-label"><i style="background:${modelColor(defaultBuilder)}"></i>Code Builder</span>
          <select name="build_model">${enabledModels.map(m => `<option value="${esc(m)}" ${m === defaultBuilder ? 'selected' : ''}>${esc(modelDisplayName(m))}</option>`).join('')}</select>
          <small>Workhorse for logic, APIs &amp; tests</small>
        </label>
      </div>` : ''}
      <details class="new-app-opts">
        <summary>Optional details <span class="muted" style="font-size:11px;margin-left:6px">Stack, visual style, folder path &amp; constraints</span></summary>
        <div class="new-app-opts-body">
          <div class="split">
            <label class="field-lg"><span>Platform / Stack</span><select name="stack"><option>Let Holt choose</option><option>Web app (HTML/CSS/JS, zero dependencies)</option><option>Web app (Vite + React + TypeScript)</option><option>Chrome Extension (Manifest V3)</option><option>Backend API (Node / Python / Rust)</option><option>CLI tool (Rust / Node)</option></select></label>
            <label class="field-lg"><span>Folder path</span><div class="flex" style="gap:6px"><input name="path" id="new-app-path-input" style="flex:1;min-width:0" placeholder="Auto: ~/Documents/<app-name>"><button type="button" class="small subtle" data-action="pick-folder" data-target="new-app-path-input">Browse…</button></div></label>
          </div>
          <label class="field-lg"><span>Visual vibe / aesthetic</span><input name="ui_style" placeholder="e.g. Warm Japanese stationery, dark Linear studio, retro neon arcade"></label>
          <label class="field-lg"><span>Must-have features</span><textarea name="must_haves" rows="2" placeholder="Optional specific features you already want included…"></textarea></label>
          <label class="field-lg"><span>Constraints / never-do</span><input name="constraints" placeholder="e.g. Zero external deps, works 100% offline"></label>
        </div>
      </details>
      <div class="between" style="margin-top:16px;flex-wrap:wrap;gap:12px">
        <label class="flex" style="font-size:12px;cursor:pointer;color:var(--quiet)"><input type="checkbox" name="interactive" checked style="width:auto"> Propose features &amp; phases before building</label>
        <button type="submit" class="primary inline" style="padding:9px 18px;font-size:13px"><span class="mark-sm">${mark}</span> Create app &amp; start kickoff</button>
      </div>
    </form>
  ` : `
    <form id="add-project-form" class="new-app-flow">
      <div class="new-app-hero">
        <label class="field-lg">
          <span>Existing folder or Git repository</span>
          <div class="flex" style="gap:6px">
            <input name="path" id="existing-repo-path-input" required style="flex:1;min-width:0" placeholder="/Users/you/projects/my-app" autofocus>
            <button type="button" class="small subtle" data-action="pick-folder" data-target="existing-repo-path-input" data-name-target="existing-repo-name-input">Browse…</button>
          </div>
          <small class="muted" style="font-size:11px;margin-top:4px;display:block">Any local folder works — Holt automatically initializes Git if it isn’t a repo yet.</small>
        </label>
        <label class="field-lg"><span>Project name (optional)</span><input name="name" id="existing-repo-name-input" placeholder="Defaults to folder name"></label>
      </div>
      ${enabledModels.length ? `<div class="model-trio" style="grid-template-columns:1fr 1fr">
        <label class="trio-card">
          <span class="trio-label"><i style="background:${modelColor(defaultKickoff)}"></i>Architect &amp; Planner</span>
          <select name="kickoff_model">${enabledModels.map(m => `<option value="${esc(m)}" ${m === defaultKickoff ? 'selected' : ''}>${esc(modelDisplayName(m))}</option>`).join('')}</select>
          <small>Analyzes repo &amp; scopes features</small>
        </label>
        <label class="trio-card">
          <span class="trio-label"><i style="background:${modelColor(defaultBuilder)}"></i>Code Builder</span>
          <select name="build_model">${enabledModels.map(m => `<option value="${esc(m)}" ${m === defaultBuilder ? 'selected' : ''}>${esc(modelDisplayName(m))}</option>`).join('')}</select>
          <small>Implements features &amp; runs tests</small>
        </label>
      </div>` : ''}
      <div class="between" style="margin-top:16px;flex-wrap:wrap;gap:12px">
        <label class="flex" style="font-size:12px;cursor:pointer;color:var(--quiet)"><input type="checkbox" name="analyze" checked style="width:auto"> Analyze codebase &amp; propose next features</label>
        <button type="submit" class="primary" style="padding:9px 18px;font-size:13px">${icon('plus')} Add repository</button>
      </div>
    </form>
  `;
  showModal('Project workspaces', switchList + tabs + formBody, `<button type="button" class="small" data-action="close-modal">Close</button>`);
  $('#modal')?.classList?.add('modal-wide');
}

let endpointDiscoveryState = null;

function renderEndpointModelsUI(container, allowPick = false) {
  if (!container || !endpointDiscoveryState) return;
  const prevScroll = container.querySelector('.endpoint-models-list')?.scrollTop || 0;
  const { endpoint_key, models, hidden, filter = '', showHidden = true } = endpointDiscoveryState;
  const hiddenSet = new Set(hidden || []);
  const q = filter.trim().toLowerCase();
  const visibleRows = models.filter(m => {
    if (!showHidden && hiddenSet.has(m)) return false;
    if (q && !m.toLowerCase().includes(q)) return false;
    return true;
  });
  const hiddenCount = hiddenSet.size;
  const shownCount = models.length - hiddenCount;
  container.innerHTML = `<div class="endpoint-models-box" data-endpoint-key="${esc(endpoint_key)}">
    <div class="endpoint-models-toolbar">
      <input type="search" data-ep-filter placeholder="Filter ${models.length} detected model(s)…" value="${esc(filter)}">
      <button type="button" class="small ghost" data-ep-toggle-hidden>${showHidden ? `Hide unchecked (${hiddenCount})` : `Show hidden (${hiddenCount})`}</button>
      <button type="button" class="small ghost" data-ep-show-all>Show all</button>
      <button type="button" class="small ghost" data-ep-hide-all>Hide all</button>
    </div>
    <div class="muted" data-ep-summary style="font-size:11px;margin-bottom:6px">${shownCount} shown · ${hiddenCount} hidden — uncheck any model to hide it from this endpoint's list.</div>
    <div class="endpoint-models-list">
      ${visibleRows.length ? visibleRows.map(m => {
        const isHidden = hiddenSet.has(m);
        return `<div class="endpoint-model-item ${isHidden ? 'is-hidden' : ''}">
          <label><input type="checkbox" data-ep-model="${esc(m)}" ${isHidden ? '' : 'checked'}><code>${esc(m)}</code></label>
          ${allowPick ? `<button type="button" class="small subtle" data-ep-use="${esc(m)}">Use</button>` : ''}
        </div>`;
      }).join('') : `<div class="muted" style="font-size:12px;padding:8px">No matching models.</div>`}
    </div>
  </div>`;

  const listEl = container.querySelector('.endpoint-models-list');
  if (listEl && prevScroll > 0) listEl.scrollTop = prevScroll;

  const updateCounts = () => {
    const hc = hiddenSet.size;
    const sc = models.length - hc;
    const summaryEl = container.querySelector('[data-ep-summary]');
    if (summaryEl) {
      summaryEl.textContent = `${sc} shown · ${hc} hidden — uncheck any model to hide it from this endpoint's list.`;
    }
    const toggleBtn = container.querySelector('[data-ep-toggle-hidden]');
    if (toggleBtn) {
      toggleBtn.textContent = showHidden ? `Hide unchecked (${hc})` : `Show hidden (${hc})`;
    }
  };

  const persistHidden = async () => {
    const nextHidden = Array.from(hiddenSet).sort();
    endpointDiscoveryState.hidden = nextHidden;
    const res = await api('set_endpoint_hidden_models', {
      endpoint_key,
      hidden: nextHidden,
      all_models: models,
    }).catch(e => {
      toast(`Could not save hidden models: ${e.message || e}`);
      return null;
    });
    if (res && !allowPick && state.config?.agents) {
      // Refresh background state silently without disturbing modal scroll position.
      api('machine_config').then(cfg => {
        if (cfg) {
          state.config = cfg;
          render(true);
        }
      }).catch(() => {});
    }
  };

  const saveHiddenAndRerender = async () => {
    await persistHidden();
    renderEndpointModelsUI(container, allowPick);
  };

  container.querySelector('[data-ep-filter]')?.addEventListener('input', e => {
    endpointDiscoveryState.filter = e.target.value;
    renderEndpointModelsUI(container, allowPick);
    const next = container.querySelector('[data-ep-filter]');
    if (next) { next.focus(); next.setSelectionRange(next.value.length, next.value.length); }
  });
  container.querySelector('[data-ep-toggle-hidden]')?.addEventListener('click', () => {
    endpointDiscoveryState.showHidden = !showHidden;
    renderEndpointModelsUI(container, allowPick);
  });
  container.querySelector('[data-ep-show-all]')?.addEventListener('click', async () => {
    hiddenSet.clear();
    await saveHiddenAndRerender();
  });
  container.querySelector('[data-ep-hide-all]')?.addEventListener('click', async () => {
    models.forEach(m => hiddenSet.add(m));
    await saveHiddenAndRerender();
  });
  container.querySelectorAll('[data-ep-model]').forEach(cb => {
    cb.addEventListener('change', async e => {
      const id = e.target.dataset.epModel;
      const row = e.target.closest('.endpoint-model-item');
      if (e.target.checked) {
        hiddenSet.delete(id);
        row?.classList.remove('is-hidden');
      } else {
        hiddenSet.add(id);
        if (!showHidden) {
          row?.remove();
        } else {
          row?.classList.add('is-hidden');
        }
      }
      updateCounts();
      await persistHidden();
    });
  });
  if (allowPick) {
    container.querySelectorAll('[data-ep-use]').forEach(btn => {
      btn.addEventListener('click', () => {
        const picked = btn.dataset.epUse;
        const form = $('#provider-form') || $('#onboard-api-form');
        if (!form) return;
        const modelInput = form.querySelector('input[name="model"]');
        const nameInput = form.querySelector('input[name="name"]');
        if (modelInput) modelInput.value = picked;
        if (nameInput && !nameInput.value.trim()) {
          nameInput.value = picked.split('/').pop().slice(0, 48);
        }
        toast(`Selected ${picked}.`);
      });
    });
  }
}

function formatEndpointError(err) {
  const msg = String(err?.message || err || 'Connection failed');
  const lower = msg.toLowerCase();
  if (lower.includes('401') || lower.includes('403') || lower.includes('unauthorized') || lower.includes('invalid api key')) {
    return 'Authentication failed (401/403) — double-check your API key and make sure it has active credit.';
  }
  if (lower.includes('connection refused') || lower.includes('failed to connect') || lower.includes('could not resolve')) {
    return 'Could not reach this endpoint — check the Base URL (or start Ollama / LM Studio if connecting locally).';
  }
  if (lower.includes('404')) {
    return 'Endpoint responded with 404 on /models — verify the /v1 path, or enter the exact model ID manually below.';
  }
  return msg;
}

async function detectEndpointModels(opts, container, allowPick, triggerBtn) {
  if (triggerBtn) {
    triggerBtn.disabled = true;
    triggerBtn.textContent = 'Testing…';
  }
  try {
    const res = await api('list_endpoint_models', opts);
    const models = Array.isArray(res?.models) ? res.models : [];
    if (!models.length) {
      container.innerHTML = `<div class="ep-status-banner is-warn">Connected, but /models returned 0 entries. Enter an exact model ID below to continue.</div>`;
      return { ok: true, count: 0 };
    }
    endpointDiscoveryState = {
      endpoint_key: res.endpoint_key,
      models,
      hidden: Array.isArray(res.hidden) ? res.hidden : [],
      filter: '',
      showHidden: true,
    };
    renderEndpointModelsUI(container, allowPick);
    const banner = document.createElement?.('div');
    if (banner) {
      banner.className = 'ep-status-banner is-ok';
      banner.textContent = `✓ Connected — ${models.length} model(s) ready. Checked models work across Builder, Reviewer & Copilot.`;
      container.prepend?.(banner);
    }
    if (opts.name) {
      api('machine_config').then(cfg => {
        if (cfg) { state.config = cfg; render(true); }
      }).catch(() => {});
    }
    toast(`Connected! Detected ${models.length} model(s).`);
    return { ok: true, count: models.length };
  } catch (e) {
    const friendly = formatEndpointError(e);
    container.innerHTML = `<div class="ep-status-banner is-err">✗ ${esc(friendly)}</div>`;
    return { ok: false, error: friendly };
  } finally {
    if (triggerBtn) {
      triggerBtn.disabled = false;
      triggerBtn.textContent = 'Test & detect';
    }
  }
}

function openProviderModal() {
  endpointDiscoveryState = null;
  showModal('Connect an OpenAI-compatible API', `
    <p class="quiet" style="font-size:12px;margin-bottom:12px">Pick a provider preset or enter any OpenAI-compatible URL. Keys stay in macOS Keychain — never in config files or Git.</p>
    <div class="provider-preset-grid" id="provider-preset-grid">
      ${API_PRESETS.map(pr => `<button type="button" class="provider-preset-btn" data-api-preset="${esc(pr.id)}"><strong>${esc(pr.label)}</strong><small>${esc(pr.hint)}</small></button>`).join('')}
    </div>
    <form id="provider-form">
      <label class="field"><span>Connection name</span><input name="name" required maxlength="64" placeholder="e.g. openrouter, deepseek, ollama" autofocus></label>
      <label class="field"><span>Base URL</span><div class="flex" style="gap:8px"><input name="base_url" type="url" required style="flex:1" placeholder="https://api.deepseek.com/v1 or http://localhost:11434/v1"><button type="button" class="small subtle" id="detect-provider-models">Test &amp; detect</button></div></label>
      <label class="field"><span>API key <span class="muted">(optional for localhost)</span></span><input name="api_key" type="password" autocomplete="new-password" placeholder="sk-..."></label>
      <div id="provider-models-results"></div>
      <label class="field" style="margin-top:8px"><span>Default / exact model ID <span class="muted">(optional if you checked detected models above)</span></span><input name="model" placeholder="leave blank to use checked models, or enter e.g. deepseek-chat"></label>
      <details style="margin:10px 0 12px">
        <summary class="mono muted" style="cursor:pointer;font-size:11px">Advanced capabilities &amp; pricing (optional)</summary>
        <div style="margin-top:10px">
          <div class="split">
            <label class="field"><span>Vision / Visual QA</span><select name="vision"><option value="auto" selected>Auto-detect (with text fallback)</option><option value="true">Enabled (receives screenshots &amp; frames)</option><option value="false">Disabled (text only)</option></select></label>
            <label class="field"><span>Reasoning effort</span><select name="reasoning_effort"><option value="auto" selected>Auto</option><option value="none">None / off</option><option value="low">Low</option><option value="medium">Medium</option><option value="high">High</option><option value="xhigh">X-High</option></select></label>
          </div>
          <div class="split">
            <label class="field"><span>Context window (tokens)</span><input name="context_window" type="number" min="0" placeholder="auto (e.g. 1000000)"></label>
            <label class="field"><span>Max output tokens</span><input name="max_output_tokens" type="number" min="0" placeholder="auto (32768 build / 16384 review)"></label>
          </div>
          <div class="split">
            <label class="field"><span>Input price ($ / 1M tokens)</span><input name="price_input" placeholder="optional"></label>
            <label class="field"><span>Cached input ($ / 1M)</span><input name="price_cached_input" placeholder="optional"></label>
            <label class="field"><span>Output price ($ / 1M tokens)</span><input name="price_output" placeholder="optional"></label>
          </div>
        </div>
      </details>
      ${state.project
        ? `<label class="field"><span>Assign to project route</span><select name="route"><option value="build" selected>Build (workhorse)</option><option value="build_review">Build and review</option><option value="plan">Planning only</option><option value="review">Review only</option><option value="0">Save connection only</option></select></label>`
        : `<p class="muted" style="font-size:11.5px;margin:4px 0 12px">No project yet — this endpoint will be saved globally and ready for any project you create.</p><input type="hidden" name="route" value="0">`}
      <button type="submit" class="primary small">Save to Keychain &amp; connect</button>
    </form>
  `);
  $('#modal')?.classList?.add('modal-wide');
  const detectBtn = $('#detect-provider-models');
  detectBtn?.addEventListener('click', () => {
    const form = $('#provider-form');
    const base_url = form?.querySelector('input[name="base_url"]')?.value?.trim() || '';
    const api_key = form?.querySelector('input[name="api_key"]')?.value?.trim() || '';
    const box = $('#provider-models-results');
    if (!base_url) { toast('Enter a Base URL first.'); return; }
    detectEndpointModels({ base_url, api_key }, box, true, detectBtn);
  });
  $('#provider-preset-grid')?.querySelectorAll?.('[data-api-preset]')?.forEach(btn => {
    btn.addEventListener('click', () => {
      const pr = API_PRESETS.find(x => x.id === btn.dataset.apiPreset);
      if (!pr) return;
      $('#provider-preset-grid')?.querySelectorAll?.('[data-api-preset]')?.forEach(b => b.classList.toggle('active', b === btn));
      const form = $('#provider-form');
      if (!form) return;
      const nameEl = form.querySelector('input[name="name"]');
      const urlEl = form.querySelector('input[name="base_url"]');
      const keyEl = form.querySelector('input[name="api_key"]');
      if (nameEl) nameEl.value = pr.id;
      if (urlEl) urlEl.value = pr.url;
      if (pr.local) {
        detectEndpointModels({ base_url: pr.url, api_key: '' }, $('#provider-models-results'), true, detectBtn);
      } else {
        keyEl?.focus?.();
      }
    });
  });
}

async function openModelSettingsModal(name) {
  const a = state.config?.agents?.[name];
  if (!a) return;
  endpointDiscoveryState = null;
  const visionVal = a.vision === true ? 'true' : a.vision === false ? 'false' : 'auto';
  const effortVal = a.reasoning_effort || 'auto';
  const isCustom = Boolean(a.secret_ref);
  let info = null;
  if (isCustom) {
    info = await api('endpoint_info', { name }).catch(() => null);
  }
  const gatewayModels = Array.isArray(a.models) ? a.models : [];
  const overrides = a.model_overrides || {};
  const renderOvrSummary = (m) => {
    const o = overrides[m];
    if (!o) return '';
    const bits = [];
    if (o.vision === true) bits.push('vision');
    else if (o.vision === false) bits.push('text');
    if (o.reasoning_effort) bits.push(o.reasoning_effort);
    if (o.context_window) bits.push(`${Math.round(o.context_window / 1000)}k`);
    if (o.max_output_tokens) bits.push(`${o.max_output_tokens} out`);
    if (o.max_turns) bits.push(`${o.max_turns}t`);
    if (o.hide_from_stages) bits.push('media-only');
    return bits.length ? ` (${bits.join(', ')})` : '';
  };
  showModal(`Configure ${name}`, `
    <p class="quiet" style="font-size:12px;margin-bottom:14px">Customise ${isCustom ? 'endpoint credentials, name, ' : ''}capabilities &amp; limits for <strong>${esc(name)}</strong> (<code>${esc(a.adapter)}</code>). Leave blank/Auto for smart defaults.</p>
    <form id="model-settings-form" data-model-name="${esc(name)}" data-is-custom="${isCustom ? '1' : '0'}" data-override-model="">
      ${isCustom ? `<div style="border-bottom:1px solid var(--rule);padding-bottom:12px;margin-bottom:14px">
        <div class="split">
          <label class="field"><span>Connection name</span><input name="new_name" required maxlength="64" value="${esc(name)}"></label>
          <label class="field"><span>Default model ID</span><input name="model" value="${esc(info?.model || '')}" placeholder="e.g. muse-glimmer-1.5"></label>
        </div>
        <label class="field"><span>Base URL</span><input name="base_url" type="url" value="${esc(info?.base_url || '')}" placeholder="https://api.example.com/v1 or http://localhost:11434/v1"></label>
        <label class="field"><span>API key <span class="muted">(${info?.has_key ? 'leave blank to keep saved Keychain key' : 'optional for localhost'})</span></span><input name="api_key" type="password" autocomplete="new-password" placeholder="${info?.has_key ? '•••••••• (saved in Keychain)' : 'Enter API key'}"></label>
        <div class="split">
          <label class="field"><span>Input price ($ / 1M tokens)</span><input name="price_input" type="number" step="any" min="0" value="${a.price?.input ?? ''}" placeholder="optional"></label>
          <label class="field"><span>Cached input ($ / 1M)</span><input name="price_cached_input" type="number" step="any" min="0" value="${a.price?.cached_input ?? ''}" placeholder="optional"></label>
          <label class="field"><span>Output price ($ / 1M tokens)</span><input name="price_output" type="number" step="any" min="0" value="${a.price?.output ?? ''}" placeholder="optional"></label>
        </div>
        <div class="flex" style="gap:8px;align-items:center">
          <button type="button" class="small subtle" id="test-settings-endpoint">Test connection</button>
          <span id="test-settings-status" class="muted" style="font-size:11px"></span>
        </div>
      </div>` : ''}
      ${gatewayModels.length ? `<div style="margin-bottom:10px">
        <div class="between" style="margin-bottom:6px"><span style="font-size:11px;color:var(--quiet)">Settings scope — click a model to customise it independently</span><button type="button" class="small ghost" id="clear-model-override" style="display:none">Reset to gateway default</button></div>
        <div class="model-ovr-chips">
          <button type="button" class="model-ovr-chip is-active" data-ovr-target="">Gateway defaults</button>
          ${gatewayModels.map(m => `<button type="button" class="model-ovr-chip${overrides[m] ? ' has-ovr' : ''}" data-ovr-target="${esc(m)}" title="Customise ${esc(m)} independently">${esc(m)}${esc(renderOvrSummary(m))}</button>`).join('')}
        </div>
      </div>` : ''}
      <div class="split">
        <label class="field"><span>Vision / Visual QA</span><select name="vision"><option value="auto" ${visionVal === 'auto' ? 'selected' : ''}>Auto-detect</option><option value="true" ${visionVal === 'true' ? 'selected' : ''}>Enabled (keeps Visual QA on this model)</option><option value="false" ${visionVal === 'false' ? 'selected' : ''}>Disabled (text only)</option></select></label>
        <label class="field"><span>Reasoning effort</span><select name="reasoning_effort">${[['auto', 'Auto'], ['none', 'None / off'], ['low', 'Low'], ['medium', 'Medium'], ['high', 'High'], ['xhigh', 'X-High']].map(([v, l]) => `<option value="${v}" ${effortVal === v ? 'selected' : ''}>${l}</option>`).join('')}</select></label>
      </div>
      <div class="split">
        <label class="field"><span>Context window (tokens)</span><input name="context_window" type="number" min="0" value="${a.context_window || ''}" placeholder="auto (e.g. 1000000)"></label>
        <label class="field"><span>Max output tokens</span><input name="max_output_tokens" type="number" min="0" value="${a.max_output_tokens || ''}" placeholder="auto (32768)"></label>
      </div>
      <label class="field"><span>Max tool turns per run</span><input name="max_turns" type="number" min="0" max="200" value="${a.max_turns || ''}" placeholder="auto (64 default, up to 200)"></label>
      <label class="flex" style="gap:8px;margin-top:8px;font-size:12px;cursor:pointer;color:var(--quiet)"><input type="checkbox" name="hide_from_stages" style="width:auto" ${a.hide_from_stages ? 'checked' : ''}> Hide from coding stages (Kickoff, Planner, Builders, Reviewer, Critic — keep available for Image/Voice APIs)</label>
      ${isCustom ? `<div style="margin-top:14px;border-top:1px solid var(--rule);padding-top:12px">
        <div class="between" style="margin-bottom:4px"><span style="font-size:11px;color:var(--quiet)">Detected endpoint models (hide / unhide)</span><button type="button" class="small subtle" id="detect-settings-models">Detect models</button></div>
        <div id="settings-models-results"><p class="muted" style="font-size:11px">Click Detect models to query this endpoint's <code>/models</code> list and hide or unhide models.</p></div>
      </div>` : `<div style="margin-top:14px;border-top:1px solid var(--rule);padding-top:12px">
        <div class="between" style="margin-bottom:6px">
          <span style="font-size:11px;color:var(--quiet)">CLI models (select one or more, or leave empty to use CLI default)</span>
          <button type="button" class="small subtle" id="detect-cli-models">Detect models</button>
        </div>
        <label class="field" style="margin-bottom:8px">
          <span>Active model IDs (comma-separated)</span>
          <input name="cli_models" id="cli-models-input" value="${esc(gatewayModels.join(', '))}" placeholder="Leave empty for CLI default (or click Detect models)">
        </label>
        <div id="cli-models-results"><p class="muted" style="font-size:11px">${gatewayModels.length ? `Active: ${esc(gatewayModels.join(', '))}` : 'Using CLI default model. Click Detect models to pick specific models for Holt Chat &amp; Routing.'}</p></div>
      </div>`}
      <div class="flex" style="margin-top:14px;justify-content:flex-end">
        <button type="button" class="small ghost" data-action="close-modal">Cancel</button>
        <button type="submit" class="primary small" id="model-settings-submit">Save settings</button>
      </div>
    </form>
  `);
  if (gatewayModels.length) {
    const form = $('#model-settings-form');
    const clearBtn = $('#clear-model-override');
    const submitBtn = $('#model-settings-submit');
    const setSelect = (selName, val) => {
      const sel = form?.querySelector(`select[name="${selName}"]`);
      if (sel) {
        sel.value = val;
        sel.dispatchEvent(new Event('change', { bubbles: true }));
      }
    };
    form?.querySelectorAll('[data-ovr-target]').forEach(chip => {
      chip.addEventListener('click', () => {
        const target = chip.dataset.ovrTarget || '';
        form.dataset.overrideModel = target;
        form.querySelectorAll('[data-ovr-target]').forEach(c => c.classList.toggle('is-active', c === chip));
        const src = target ? (overrides[target] || {}) : a;
        const vVal = src.vision === true ? 'true' : src.vision === false ? 'false' : 'auto';
        const eVal = src.reasoning_effort || 'auto';
        setSelect('vision', vVal);
        setSelect('reasoning_effort', eVal);
        const ctxIn = form.querySelector('input[name="context_window"]');
        const outIn = form.querySelector('input[name="max_output_tokens"]');
        const trnIn = form.querySelector('input[name="max_turns"]');
        const hideIn = form.querySelector('input[name="hide_from_stages"]');
        if (ctxIn) ctxIn.value = src.context_window || '';
        if (outIn) outIn.value = src.max_output_tokens || '';
        if (trnIn) trnIn.value = src.max_turns || '';
        if (hideIn) hideIn.checked = target ? isModelHiddenFromCodingStages(name, target) : Boolean(a.hide_from_stages);
        if (clearBtn) clearBtn.style.display = target && overrides[target] ? '' : 'none';
        if (submitBtn) submitBtn.textContent = target ? `Save override for ${target}` : 'Save settings';
      });
    });
    clearBtn?.addEventListener('click', async () => {
      const target = form?.dataset.overrideModel || '';
      if (!target) return;
      await api('update_connection', { name, model_id: target, clear_override: true });
      toast(`Reset ${target} to gateway defaults.`);
      await refresh();
      openModelSettingsModal(name);
    });
  }
  if (isCustom) {
    const detectBtn = $('#detect-settings-models');
    detectBtn?.addEventListener('click', () => {
      const box = $('#settings-models-results');
      const form = $('#model-settings-form');
      const base_url = form?.querySelector('input[name="base_url"]')?.value?.trim() || '';
      const api_key = form?.querySelector('input[name="api_key"]')?.value?.trim() || '';
      if (api_key && base_url) {
        detectEndpointModels({ base_url, api_key }, box, false, detectBtn);
      } else {
        detectEndpointModels({ name }, box, false, detectBtn);
      }
    });
    const testBtn = $('#test-settings-endpoint');
    testBtn?.addEventListener('click', async () => {
      const statusEl = $('#test-settings-status');
      testBtn.disabled = true;
      testBtn.textContent = 'Testing…';
      if (statusEl) statusEl.textContent = '';
      try {
        await api('test_custom_model', { name });
        if (statusEl) statusEl.textContent = '✓ Connection verified';
        toast(`${name} responded OK.`);
      } catch (e) {
        if (statusEl) statusEl.textContent = `✗ ${e.message || e}`;
      } finally {
        testBtn.disabled = false;
        testBtn.textContent = 'Test connection';
      }
    });
  } else {
    const detectCliBtn = $('#detect-cli-models');
    detectCliBtn?.addEventListener('click', async () => {
      const box = $('#cli-models-results');
      const input = $('#cli-models-input');
      detectCliBtn.disabled = true;
      detectCliBtn.textContent = 'Detecting…';
      try {
        const res = await api('discover_cli_models', { name });
        const found = Array.isArray(res?.models) ? res.models : [];
        const curSet = new Set(String(input?.value || '').split(',').map(s => s.trim()).filter(Boolean));
        if (!found.length) {
          if (box) box.innerHTML = '<p class="muted" style="font-size:11px">No models returned by CLI. You can type a model ID manually above.</p>';
        } else if (box) {
          const defNote = res?.default_model ? `<div class="muted" style="font-size:10.5px;margin-bottom:6px">CLI default: <code>${esc(res.default_model)}</code></div>` : '';
          box.innerHTML = `${defNote}<div class="flex" style="flex-wrap:wrap;gap:6px;max-height:160px;overflow-y:auto;padding:4px 0">${found.map(m => `<label class="flex" style="gap:5px;align-items:center;padding:3px 7px;border:1px solid var(--rule);border-radius:3px;font-size:11px;cursor:pointer;background:rgba(255,255,255,0.02)"><input type="checkbox" class="cli-model-chk" value="${esc(m)}" style="width:auto" ${curSet.has(m) ? 'checked' : ''}><span class="mono">${esc(m)}</span></label>`).join('')}</div>`;
          box.querySelectorAll('.cli-model-chk').forEach(chk => {
            chk.addEventListener('change', () => {
              const picked = Array.from(box.querySelectorAll('.cli-model-chk:checked')).map(c => c.value);
              if (input) input.value = picked.join(', ');
            });
          });
        }
      } catch (e) {
        if (box) box.innerHTML = `<p class="red" style="font-size:11px">${esc(e?.message || e)}</p>`;
      } finally {
        detectCliBtn.disabled = false;
        detectCliBtn.textContent = 'Detect models';
      }
    });
  }
}

async function handleAction(el) {
  const d = el.dataset;
  const a = d.action;
  if (d.view) {
    state.view = d.view;
    document.querySelector('.sidebar')?.classList.remove('open');
    if (d.action === 'close-modal') $('#modal')?.close();
    render(true);
    return;
  }
  if (d.projectTab) {
    openProjectModal(d.projectTab);
    return;
  }
  if (d.modalTab && state.liveModal) {
    state.liveModal.tab = d.modalTab;
    await renderFeatureModal();
    return;
  }
  if (d.tab) {
    state.tab = d.tab;
    render(true);
    if (d.tab === 'ready') {
      const readyItems = state.items.filter(i => itemStage(i) === 'ready' && !state.itemDetails[i.id]);
      if (readyItems.length) {
        Promise.all(readyItems.map(i => ensureItemDetail(i.id))).then(() => render(true)).catch(() => {});
      }
    }
    return;
  }
  if (d.inspect) {
    state.inspect = d.inspect;
    render(true);
    if (d.inspect === 'preview') {
      const cur = selectedItem();
      if (cur && state.project) {
        api('preview_branch', { project: state.project, id: cur.id, open: false })
          .then(pv => { state.sidePreview[cur.id] = pv; render(true); })
          .catch(() => {});
      }
    }
    return;
  }
  if (d.composerMode) {
    state.composerMode = d.composerMode;
    render(true);
    $('#composer-text')?.focus();
    return;
  }
  if (d.feature) {
    state.selected = d.feature;
    state.view = 'factory';
    state.tab = 'live';
    state.inspect = 'overview';
    $('#modal')?.close();
    if (d.feature !== '__copilot__') {
      await ensureItemDetail(d.feature);
    }
    render(true);
    return;
  }
  if (d.selectProject) {
    state.project = d.selectProject;
    resetProjectScopedState();
    $('#modal')?.close();
    await refresh(true, true);
    return;
  }
  if (d.period) { state.period = Number(d.period); render(true); return; }
  if (d.allowance !== undefined) { state.left = d.allowance === 'true'; render(true); return; }
  if (d.routingStage) { state.routingStage = d.routingStage; render(true); return; }
  if (d.wfRecipe) {
    await api('set_project_workflow', { project: state.project, default_recipe: d.wfRecipe });
    toast(`Workflow mode set to ${d.wfRecipe}.`);
    await refresh();
    return;
  }
  if (d.wfTimeout !== undefined) {
    await api('set_project_workflow', { project: state.project, review_timeout_seconds: Number(d.wfTimeout) });
    toast(Number(d.wfTimeout) ? `Review budget set to ${Math.round(Number(d.wfTimeout) / 60)}m.` : 'Review timeout disabled.');
    await refresh();
    return;
  }
  if (d.wfReviewMode) {
    await api('set_project_workflow', { project: state.project, review_mode: d.wfReviewMode });
    toast(`Review depth set to ${d.wfReviewMode.replace(/_/g, ' ')}.`);
    await refresh();
    return;
  }
  if (d.wfMaxRounds !== undefined) {
    await api('set_project_workflow', { project: state.project, review_max_fix_rounds: Number(d.wfMaxRounds) });
    toast(`Max review fix rounds set to ${d.wfMaxRounds}.`);
    await refresh();
    return;
  }
  if (d.overnightHeal !== undefined) {
    const cfg = structuredClone(state.config);
    cfg.limits = cfg.limits || {};
    cfg.limits.overnight_auto_heal = d.overnightHeal === 'true';
    await api('write_machine_config', cfg);
    toast(cfg.limits.overnight_auto_heal ? 'Overnight Auto-Heal enabled (unattended retries + auto-diagnose).' : 'Overnight Auto-Heal disabled.');
    await refresh();
    return;
  }
  if (d.overnightWaves !== undefined) {
    const cfg = structuredClone(state.config);
    cfg.limits = cfg.limits || {};
    cfg.limits.overnight_max_waves = Number(d.overnightWaves);
    if (cfg.limits.overnight_max_waves > 0) cfg.limits.overnight_auto_heal = true;
    await api('write_machine_config', cfg);
    toast(cfg.limits.overnight_max_waves ? `Overnight auto-continue set to +${cfg.limits.overnight_max_waves} wave(s) per day.` : 'Overnight auto-continue waves disabled.');
    await refresh();
    return;
  }
  if (d.autonomySet) {
    const cfg = structuredClone(state.config);
    cfg.autonomy = d.autonomySet;
    await api('write_machine_config', cfg);
    toast(`Autonomy mode set to ${d.autonomySet}.`);
    await refresh();
    return;
  }
  if (d.workersSet) {
    const cfg = structuredClone(state.config);
    cfg.limits = cfg.limits || {};
    cfg.limits.max_parallel_runs = Number(d.workersSet);
    await api('write_machine_config', cfg);
    toast(`Max parallel workers set to ${d.workersSet}.`);
    await refresh();
    return;
  }
  if (d.wfToggle) {
    const next = el.getAttribute('aria-checked') !== 'true';
    await api('set_project_workflow', { project: state.project, [d.wfToggle]: next });
    toast('Workflow setting saved.');
    await refresh();
    return;
  }
  if (d.pickStage && d.pickModel) {
    if (!state.project) {
      toast('Endpoint saved! Create or open a project to assign stage routes.');
      return;
    }
    const curChain = (Array.isArray(state.routes?.[d.pickStage]) && state.routes[d.pickStage].length
      ? state.routes[d.pickStage]
      : [routeModel(d.pickStage)]).map(x => String(x || '').trim()).filter(Boolean);
    const validWorkers = new Set(enabledAgents());
    // Drop stale deleted models AND bare gateway names (when expanded into `gateway:model`)
    // so picking a new model places it cleanly at #1 instead of behind an old gateway entry.
    const cleanChain = curChain.filter(m => validWorkers.has(m));
    let nextChain;
    if (cleanChain.includes(d.pickModel)) {
      nextChain = cleanChain.length > 1 ? cleanChain.filter(m => m !== d.pickModel) : cleanChain;
    } else {
      nextChain = [...cleanChain, d.pickModel];
    }
    await api('set_project_route', { project: state.project, stage: d.pickStage, workers: nextChain });
    toast(`${d.pickStage} chain: ${nextChain.map(modelDisplayName).join(' → ')}.`);
    await refresh(true, true);
    return;
  }
  if (d.modelToggle) {
    const cur = state.config.agents[d.modelToggle]?.enabled !== false;
    await api('set_agent_enabled', { name: d.modelToggle, enabled: !cur });
    toast(`${d.modelToggle} ${!cur ? 'enabled' : 'disabled'}.`);
    await refresh();
    return;
  }

  if (a === 'menu') { document.querySelector('.sidebar')?.classList.toggle('open'); }
  else if (a === 'close-modal') { stopLiveFeed(); $('#modal')?.close(); }
  else if (a === 'refresh') { await refresh(); toast('Refreshed.'); }
  else if (a === 'project' || a === 'add-project-modal') { openProjectModal('new'); }
  else if (a === 'open-existing-project') { openProjectModal('existing'); }
  else if (a === 'open-onboarding') { showOnboardingModal(1); }
  else if (a === 'onboard-step') { showOnboardingModal(Number(d.step || 1)); }
  else if (a === 'onboard-finish') {
    const mode = d.mode === 'simple' ? 'simple' : 'factory';
    state.uiMode = mode;
    try {
      if (typeof localStorage !== 'undefined') {
        localStorage.setItem('holt.uiMode', mode);
        localStorage.setItem('holt.onboarded', '1');
      }
    } catch {}
    $('#modal')?.close();
    state.view = 'factory';
    toast(`Holt ready in ${mode === 'simple' ? 'Simple' : 'Factory'} mode.`);
    render(true);
  }
  else if (a === 'pick-folder') {
    try {
      const picked = await window.__TAURI__?.core?.invoke?.('pick_folder');
      if (picked) {
        const input = d.target ? $(`#${d.target}`) : null;
        if (input) input.value = picked;
        if (d.nameTarget) {
          const nameInput = $(`#${d.nameTarget}`);
          if (nameInput && !nameInput.value.trim()) {
            const base = picked.split('/').filter(Boolean).pop() || '';
            nameInput.value = base.replace(/[^A-Za-z0-9_-]+/g, '-').replace(/^-+|-+$/g, '');
          }
        }
      }
    } catch (e) {
      toast(e?.message || String(e) || 'Could not open folder picker');
    }
  }
  else if (a === 'provider-modal') { openProviderModal(); }
  else if (a === 'toggle-project' || a === 'pause-all') {
    if (!state.project) return;
    const starting = isPaused();
    await api(starting ? 'resume' : 'pause', starting ? { project: state.project, immediate: true } : { project: state.project });
    toast(starting ? `Started ${state.project}.` : `Paused ${state.project}.`);
    await refresh(true, true);
  } else if (a === 'evolve-blueprint') {
    await api('evolve_blueprint', { project: state.project });
    toast('Evolving living blueprint, UI spec & direction from the shipped codebase…');
    await refresh();
  } else if (a === 'analyze-blueprint') {
    await api('analyze_project_blueprint', { project: state.project });
    toast('Smart planner is analyzing your codebase to build the blueprint and propose features…');
    await refresh();
  } else if (a === 'analyze-workflow') {
    await api('analyze_workflow', { project: state.project });
    state.workflowDraft = null;
    toast('Smart planner is analyzing your direction and codebase to generate .factory/workflow.md…');
    await refresh();
  } else if (a === 'approve-direction') {
    const dirNeed = projectNeeds().find(n => n.kind === 'direction');
    if (dirNeed) {
      await api('answer', { id: dirNeed.id, answer: 'approve' });
    } else {
      await api('approve_direction', { project: state.project });
    }
    toast('Direction approved.');
    await refresh();
  } else if (a === 'draft-direction') {
    await api('draft_direction', { project: state.project });
    toast('Holt is drafting an updated direction.');
    await refresh();
  } else if (a === 'idea') {
    showModal('What would you like to build?', `<p class="quiet" style="font-size:12px;margin-bottom:16px">Describe the outcome. Holt relates it to your direction and breaks it into small, fast steps.</p><form id="idea-form"><label class="field"><span>Your idea</span><input name="title" required maxlength="160" placeholder="Add keyboard shortcuts to the editor…" autofocus></label><label class="field"><span>Context (optional)</span><textarea name="body" rows="4" placeholder="Who is it for? Any constraints?"></textarea></label><button type="submit" class="primary small">Create idea ${icon('arrow')}</button></form>`);
  } else if (a === 'open-checkpoints') {
    await openCheckpointsModal();
  } else if (a === 'open-deploy') {
    await openDeployModal();
  } else if (a === 'set-ui-mode') {
    const mode = d.mode === 'simple' ? 'simple' : 'factory';
    state.uiMode = mode;
    try { if (typeof localStorage !== 'undefined') localStorage.setItem('holt.uiMode', mode); } catch {}
    if (mode === 'simple' && !['factory', 'assistant', 'next', 'models', 'settings'].includes(state.view)) {
      state.view = 'factory';
    }
    render(true);
  } else if (a === 'set-copilot-mode') {
    state.copilotMode = d.mode === 'quick' ? 'quick' : 'copilot';
    render(true);
    $('#copilot-text')?.focus?.();
  } else if (a === 'open-in-command') {
    const nextScope = state.project || 'all';
    const scopeChanged = state.assistantScope !== nextScope;
    state.assistantScope = nextScope;
    state.view = 'assistant';
    if (scopeChanged || !state.assistantLoaded) {
      state.assistantLoaded = true;
      const projParam = nextScope !== 'all' ? nextScope : '';
      const res = await api('assistant_history', { project: projParam, thread_id: '' }).catch(() => null);
      if (res) {
        state.assistantThreads = Array.isArray(res.threads) ? res.threads : state.assistantThreads;
        state.assistantThreadId = res.active_thread || '';
        state.assistantMessages = Array.isArray(res.messages) ? res.messages : [];
      }
    }
    render(true);
    $('#assistant-input')?.focus?.();
  } else if (a === 'assistant-set-scope') {
    state.assistantScope = d.scope || 'all';
    const projParam = state.assistantScope !== 'all' ? state.assistantScope : '';
    if (projParam && state.project !== projParam) {
      state.project = projParam;
    }
    const res = await api('assistant_history', { project: projParam, thread_id: '' }).catch(() => null);
    if (res) {
      state.assistantThreads = Array.isArray(res.threads) ? res.threads : state.assistantThreads;
      state.assistantThreadId = res.active_thread || '';
      state.assistantMessages = Array.isArray(res.messages) ? res.messages : [];
    }
    if (projParam) {
      await refresh(true, true);
    } else {
      render(true);
    }
  } else if (a === 'assistant-set-mode') {
    state.assistantMode = ['direct', 'preview', 'factory'].includes(d.mode) ? d.mode : 'direct';
    render(true);
    $('#assistant-input')?.focus?.();
  } else if (a === 'assistant-toggle-split') {
    state.assistantSplitOpen = !state.assistantSplitOpen;
    if (state.assistantSplitOpen && state.assistantSplitTab !== 'design') {
      state.assistantSplitTab = 'live';
      if (state.project && !activeLocalServerUrl()) {
        // Start local dev server lazily when opening Live App split pane in Chat.
        api('start_dev_server', { project: state.project }).then(srv => {
          if (srv?.url) state.previewUrl = srv.url;
          refresh(true, true);
        }).catch(() => {});
      }
    }
    render(true);
  } else if (a === 'assistant-close-split') {
    state.assistantSplitOpen = false;
    render(true);
  } else if (a === 'assistant-split-tab') {
    state.assistantSplitTab = d.tab === 'design' ? 'design' : 'live';
    render(true);
  } else if (a === 'inspect-design-preview') {
    const msgIdx = Number(d.msgIdx);
    const idx = Number(d.idx || 0);
    const msg = state.assistantMessages?.[msgIdx];
    const opts = Array.isArray(msg?.design_previews) ? msg.design_previews : [];
    if (opts.length) {
      state.activeDesignPreview = {
        options: opts,
        index: Math.max(0, Math.min(idx, opts.length - 1)),
        project: state.assistantScope !== 'all' ? state.assistantScope : (state.project || ''),
      };
      state.assistantSplitOpen = true;
      state.assistantSplitTab = 'design';
      render(true);
    }
  } else if (a === 'select-split-design') {
    if (state.activeDesignPreview) {
      state.activeDesignPreview.index = Number(d.idx || 0);
      render(true);
    }
  } else if (a === 'tweak-design-preview') {
    const idx = Number(d.idx || 0);
    let opt = null;
    if (d.msgIdx !== undefined) {
      opt = state.assistantMessages?.[Number(d.msgIdx)]?.design_previews?.[idx] || null;
    } else {
      opt = state.activeDesignPreview?.options?.[idx] || null;
    }
    if (opt) {
      state.assistantRefiningOption = opt;
      state.assistantMode = 'preview';
      render(true);
      $('#assistant-input')?.focus?.();
    }
  } else if (a === 'clear-refining-design') {
    state.assistantRefiningOption = null;
    render(true);
  } else if (a === 'apply-design-preview') {
    const idx = Number(d.idx || 0);
    const mode = d.mode === 'factory' ? 'factory' : 'direct';
    const targetProject = state.assistantScope !== 'all' ? state.assistantScope : (state.project || '');
    let opt = null;
    if (d.msgIdx !== undefined) {
      opt = state.assistantMessages?.[Number(d.msgIdx)]?.design_previews?.[idx] || null;
    } else {
      opt = state.activeDesignPreview?.options?.[idx] || null;
    }
    if (!targetProject || !opt) {
      toast('Select a project first to apply this design.');
      return;
    }
    toast(`Applying "${opt.name || 'design'}" to ${targetProject}…`);
    const res = await api('apply_design_preview', {
      project: targetProject,
      option: opt,
      mode,
    });
    state.assistantSplitOpen = true;
    state.assistantSplitTab = 'live';
    toast(`Locked "${opt.name || 'design'}" & started ${mode === 'factory' ? 'Factory build' : 'Direct Edit'} (run #${res?.run || ''})!`);
    await refresh(true, true);
  } else if (a === 'kickoff-preview-designs') {
    const needId = Number(d.need);
    const need = state.needs.find(x => x.id === needId);
    const kd = state.kickoffDrafts[needId] || {};
    const uiInput = $(`textarea[name="ui_note"][data-kickoff-need="${needId}"]`);
    const uiText = (uiInput?.value || kd.ui_note || need?.payload?.ui_direction || '').trim();
    const prompt = `${need?.payload?.summary || state.project || 'Web app'}\nPreferred UI direction: ${uiText}`;
    state.kickoffPreviews[needId] = { loading: true, options: [], selectedIdx: null, error: '' };
    render(true);
    try {
      const res = await api('generate_design_previews', {
        project: state.project || '',
        prompt,
        count: 3,
      });
      state.kickoffPreviews[needId] = {
        loading: false,
        options: Array.isArray(res?.options) ? res.options : [],
        selectedIdx: null,
        error: '',
      };
      toast(`Generated ${(res?.options || []).length} interactive design previews!`);
    } catch (err) {
      state.kickoffPreviews[needId] = {
        loading: false,
        options: [],
        selectedIdx: null,
        error: String(err?.message || err),
      };
    }
    render(true);
  } else if (a === 'kickoff-select-design') {
    const needId = Number(d.need);
    const idx = Number(d.idx || 0);
    const kp = state.kickoffPreviews[needId];
    const opt = kp?.options?.[idx];
    if (!opt) return;
    kp.selectedIdx = idx;
    const summaryNote = `${opt.name}: ${opt.tagline || ''}${opt.palette?.length ? ` Palette: ${opt.palette.join(', ')}.` : ''}${opt.fonts ? ` Fonts: ${opt.fonts}.` : ''}`;
    if (state.kickoffDrafts[needId]) {
      state.kickoffDrafts[needId].ui_note = summaryNote;
    }
    if ($('#modal')?.open) $('#modal').close();
    toast(`Selected "${opt.name}" — it will be locked into .factory/ui-spec.md when you approve kickoff.`);
    render(true);
  } else if (a === 'kickoff-inspect-design') {
    const needId = Number(d.need);
    const idx = Number(d.idx || 0);
    const opt = state.kickoffPreviews[needId]?.options?.[idx];
    if (!opt) return;
    const blobUrl = designBlobUrl(opt.html || '');
    showModal(
      `Design Preview · ${opt.name || `Option ${idx + 1}`}`,
      `<p class="quiet" style="font-size:12px;margin-bottom:10px">${esc(opt.tagline || '')}${opt.fonts ? ` · <span class="mono muted">${esc(opt.fonts)}</span>` : ''}</p>
       <div style="height:520px;border:1px solid var(--rule);border-radius:4px;overflow:hidden;background:#111">
         ${blobUrl ? `<iframe style="width:100%;height:100%;border:0" sandbox="allow-scripts" src="${esc(blobUrl)}" title="${esc(opt.name || 'Design preview')}"></iframe>` : ''}
       </div>`,
      `<button type="button" class="primary small" data-action="kickoff-select-design" data-need="${needId}" data-idx="${idx}">Use this design</button><button type="button" class="small ghost" data-action="close-modal">Close</button>`
    );
    $('#modal')?.classList?.add('modal-wide');
  } else if (a === 'toggle-live-preview') {
    if (!state.project) return;
    if (state.previewOpen && activeLocalServerUrl()) {
      state.previewOpen = false;
      render(true);
      return;
    }
    state.previewOpen = true;
    state.previewLoading = true;
    render(true);
    try {
      let srv = (state.telemetry?.processes || []).find(
        p => p.running && p.project === state.project && p.url && /^https?:\/\/(127\.0\.0\.1|localhost)(:\d+)?(\/|$)/.test(p.url)
      );
      if (!srv) {
        srv = await api('start_dev_server', { project: state.project });
        if (srv?.id) state.termProcId = srv.id;
        if (!srv?.url && srv?.id) {
          for (let i = 0; i < 8; i++) {
            await new Promise(r => setTimeout(r, 250));
            const listed = await api('terminal_list', { project: state.project }).catch(() => null);
            const found = (listed?.processes || []).find(p => p.id === srv.id);
            if (found?.url) { srv = found; break; }
            if (found && !found.running) break;
          }
        }
      }
      if (srv?.url) {
        state.previewUrl = srv.url;
        try { if (typeof localStorage !== 'undefined') localStorage.setItem('holt.previewed', '1'); } catch {}
      } else {
        toast('Dev server started — waiting for localhost URL (check Terminal drawer).');
      }
    } finally {
      state.previewLoading = false;
      await refresh(true, true);
    }
  } else if (a === 'close-live-preview') {
    state.previewOpen = false;
    render(true);
  } else if (a === 'reload-live-preview') {
    state.previewRev += 1;
    render(true);
  } else if (a === 'set-preview-viewport') {
    state.previewViewport = ['desktop', 'tablet', 'mobile'].includes(d.vp) ? d.vp : 'desktop';
    render(true);
  } else if (a === 'stop-live-preview') {
    await api('stop_dev_server', { project: state.project });
    state.previewUrl = '';
    toast('Stopped dev server.');
    await refresh(true, true);
  } else if (a === 'toggle-routing-demo') {
    state.routingDemo = !state.routingDemo;
    render(true);
  } else if (a === 'assistant-chip') {
    await sendAssistantMessage(d.prompt || '', d.mode || '');
  } else if (a === 'assistant-new-thread') {
    const projParam = d.project !== undefined ? String(d.project || '') : (state.assistantScope && state.assistantScope !== 'all' ? state.assistantScope : '');
    state.assistantScope = projParam || 'all';
    if (projParam && state.project !== projParam) state.project = projParam;
    if (!state.assistantExpandedGroups) state.assistantExpandedGroups = new Set();
    state.assistantExpandedGroups.add(projParam || 'all');
    const res = await api('assistant_new_thread', { project: projParam });
    state.assistantThreads = Array.isArray(res?.threads) ? res.threads : state.assistantThreads;
    state.assistantThreadId = res?.active_thread || '';
    state.assistantMessages = [];
    render(true);
    $('#assistant-input')?.focus();
  } else if (a === 'assistant-select-project-group') {
    const target = String(d.project || 'all');
    if (!state.assistantExpandedGroups) state.assistantExpandedGroups = new Set();
    const alreadyActive = (state.assistantScope || 'all') === target;
    if (alreadyActive && state.assistantExpandedGroups.has(target)) {
      state.assistantExpandedGroups.delete(target);
      render(true);
      return;
    }
    state.assistantExpandedGroups.add(target);
    state.assistantScope = target;
    const projParam = target !== 'all' ? target : '';
    if (projParam && state.project !== projParam) state.project = projParam;
    const matching = (state.assistantThreads || []).filter(t => (t.project || '') === projParam);
    if (matching.length) {
      const res = await api('assistant_history', { project: projParam, thread_id: matching[0].id }).catch(() => null);
      if (Array.isArray(res?.threads)) state.assistantThreads = res.threads;
      state.assistantThreadId = res?.active_thread || matching[0].id;
      state.assistantMessages = Array.isArray(res?.messages) ? res.messages : [];
    } else {
      state.assistantThreadId = '';
      state.assistantMessages = [];
    }
    render(true);
  } else if (a === 'open-created-project') {
    const pName = String(d.project || '').trim();
    const targetView = String(d.targetView || 'next');
    if (pName) {
      state.project = pName;
      state.assistantScope = pName;
      resetProjectScopedState();
      state.view = VIEW_ORDER.includes(targetView) ? targetView : 'next';
      await refresh(true, true);
    }
  } else if (a === 'assistant-select-thread') {
    const picked = (state.assistantThreads || []).find(t => t.id === (d.thread || ''));
    if (picked && typeof picked.project === 'string') {
      state.assistantScope = picked.project || 'all';
      if (picked.project && state.project !== picked.project) state.project = picked.project;
    }
    const projParam = state.assistantScope && state.assistantScope !== 'all' ? state.assistantScope : '';
    const res = await api('assistant_history', { thread_id: d.thread || '', project: projParam });
    state.assistantThreads = Array.isArray(res?.threads) ? res.threads : state.assistantThreads;
    state.assistantThreadId = res?.active_thread || d.thread || '';
    state.assistantMessages = Array.isArray(res?.messages) ? res.messages : [];
    render(true);
    const s = $('#cmd-stream');
    if (s) s.scrollTop = s.scrollHeight;
  } else if (a === 'assistant-delete-thread') {
    const projParam = state.assistantScope && state.assistantScope !== 'all' ? state.assistantScope : '';
    const res = await api('assistant_delete_thread', { thread_id: d.thread || '', project: projParam });
    state.assistantThreads = Array.isArray(res?.threads) ? res.threads : [];
    state.assistantThreadId = res?.active_thread || '';
    state.assistantMessages = Array.isArray(res?.messages) ? res.messages : [];
    toast('Deleted conversation.');
    render(true);
  } else if (a === 'assistant-mic') {
    if (!state.config?.voice?.enabled) {
      toast('Connect a Voice API in Settings → Voice & Image APIs first.');
      state.view = 'settings';
      render(true);
      return;
    }
    const ta = $('#assistant-input');
    const btn = $('.cx-mic-inline');
    if (!ta || !navigator.mediaDevices?.getUserMedia || typeof MediaRecorder === 'undefined') {
      toast('Microphone recording is not available in this WebView.', true);
      return;
    }
    if (window.__cxVoiceRec) {
      try { window.__cxVoiceRec.stop(); } catch {}
      return;
    }
    try {
      const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
      const mimePref = ['audio/webm;codecs=opus', 'audio/webm', 'audio/mp4', 'audio/ogg'].find(m => MediaRecorder.isTypeSupported?.(m)) || '';
      const rec = mimePref ? new MediaRecorder(stream, { mimeType: mimePref }) : new MediaRecorder(stream);
      const chunks = [];
      window.__cxVoiceRec = rec;
      btn?.classList.add('is-recording');
      rec.ondataavailable = (e) => { if (e.data?.size) chunks.push(e.data); };
      rec.onstop = async () => {
        window.__cxVoiceRec = null;
        stream.getTracks().forEach(t => t.stop());
        btn?.classList.remove('is-recording');
        try {
          const actualMime = rec.mimeType || mimePref || 'audio/webm';
          const ext = actualMime.includes('mp4') ? 'm4a' : actualMime.includes('ogg') ? 'ogg' : 'webm';
          const buf = new Uint8Array(await new Blob(chunks, { type: actualMime }).arrayBuffer());
          let bin = '';
          for (let i = 0; i < buf.length; i += 0x8000) bin += String.fromCharCode(...buf.subarray(i, i + 0x8000));
          const res = await api('transcribe_audio', { audio_b64: btoa(bin), filename: `recording.${ext}`, mime: actualMime });
          const txt = String(res?.text || '').trim();
          if (txt) {
            ta.value = ta.value ? `${ta.value.trimEnd()} ${txt}` : txt;
            ta.focus();
          }
        } catch (err) {
          toast(String(err?.message || err), true);
        }
      };
      rec.start();
    } catch (err) {
      toast(`Microphone error: ${err?.message || err}`, true);
    }
  } else if (a === 'assistant-clear') {
    const res = await api('assistant_clear', { thread_id: state.assistantThreadId || '' });
    if (Array.isArray(res?.threads)) state.assistantThreads = res.threads;
    state.assistantMessages = [];
    toast('Cleared conversation.');
    render(true);
  } else if (a === 'select-routing-stage') {
    state.routingStage = d.stage || 'build';
    render(true);
  } else if (a === 'promote-route-model') {
    const st = d.stage || state.routingStage || 'build';
    const target = d.model;
    if (st && target) {
      const existing = Array.isArray(state.routes?.[st]) ? state.routes[st] : enabledAgents();
      const next = [target, ...existing.filter(m => m !== target)];
      state.routes = { ...(state.routes || {}), [st]: next };
      if (state.project) {
        await api('set_project_route', { project: state.project, stage: st, chain: next }).catch(() => {});
      }
      toast(`Set ${modelDisplayName(target)} as #1 for ${st}.`);
      render(true);
    }
  } else if (a === 'cloud-install-cli') {
    const provider = d.provider;
    toast(`Installing ${provider} CLI…`);
    try {
      const res = await api('install_cloud_cli', { provider });
      toast(res.message || `Installed ${provider} CLI`);
      await openDeployModal();
    } catch (e) {
      toast(e.message || e);
    }
  } else if (a === 'cloud-deploy') {
    const provider = d.provider;
    const prod = Boolean($('#deploy-prod-toggle')?.checked);
    const outEl = $('#deploy-status-out');
    if (outEl) { outEl.hidden = false; outEl.innerHTML = `<span class="mono muted">Deploying to ${esc(provider)}…</span>`; }
    try {
      const res = await api('deploy_project', { project: state.project, provider, prod });
      if (res.url) {
        if (outEl) outEl.innerHTML = `<div class="between" style="gap:8px"><span class="green">Live on ${esc(provider)}: <strong>${esc(res.url)}</strong></span><button type="button" class="small primary" data-action="open-external-url" data-url="${esc(res.url)}">Open ↗</button></div>`;
        toast(`Deployed live: ${res.url}`);
      } else {
        if (outEl) outEl.innerHTML = `<span class="green">${esc(res.output || 'Deployed!')}</span>`;
        toast(`Deployed to ${provider}`);
      }
    } catch (e) {
      const msg = String(e.message || e);
      if (outEl) outEl.innerHTML = `<span class="red">${esc(msg)}</span>`;
      toast(msg);
    }
  } else if (a === 'cloud-provision-db') {
    const provider = d.provider;
    const outEl = $('#deploy-status-out');
    if (outEl) { outEl.hidden = false; outEl.innerHTML = `<span class="mono muted">Connecting ${esc(provider)}…</span>`; }
    try {
      const res = await api('provision_db', { project: state.project, provider });
      if (outEl) outEl.innerHTML = `<span class="${res.ok ? 'green' : 'amber'}">${esc(res.message || 'Done')}</span>`;
      toast(res.message || `${provider} ready`);
      if (res.ok) await openDeployModal();
    } catch (e) {
      const msg = String(e.message || e);
      if (outEl) outEl.innerHTML = `<span class="red">${esc(msg)}</span>`;
      toast(msg);
    }
  } else if (a === 'restore-checkpoint') {
    const sha = d.commit;
    await api('restore_checkpoint', { project: state.project, commit: sha });
    $('#modal')?.close();
    toast('Restored app to selected checkpoint.');
    await refresh(true, true);
  } else if (a === 'open-palette') {
    openCommandPalette();
  } else if (a === 'focus-iterate') {
    state.composerMode = 'tweak';
    render(true);
    $('#composer-text')?.focus();
  } else if (a === 'pick-attachment') {
    const target = d.target || 'copilot';
    const inp = document.createElement('input');
    inp.type = 'file';
    inp.accept = 'image/*';
    inp.onchange = async () => {
      const file = inp.files?.[0];
      if (file) await uploadImageAttachment(file, target);
    };
    inp.click();
  } else if (a === 'remove-attachment') {
    const idx = Number(d.idx);
    if (d.target === 'composer') state.composerAttachments.splice(idx, 1);
    else state.copilotAttachments.splice(idx, 1);
    render(true);
  } else if (a === 'clear-copilot') {
    await api('clear_copilot', { project: state.project });
    toast('Cleared Project Copilot chat.');
    await refresh(true, true);
  } else if (a === 'clear-term-finished') {
    const res = await api('terminal_clear_finished', { project: state.project });
    toast(`Cleared ${res?.cleared || 0} finished command(s).`);
    await refresh(true, true);
  } else if (a === 'confirm-remove-project') {
    const proj = d.project || state.project;
    const ppath = d.path || '';
    showModal(`Delete project "${proj}"?`, `
      <p class="quiet" style="font-size:12px;line-height:1.7;margin-bottom:14px">Choose whether to simply remove <strong>${esc(proj)}</strong> from Holt (keeping your repository safe on disk), or permanently delete the entire folder too.</p>
      ${ppath ? `<div class="panel pad mono" style="font-size:11px;margin-bottom:14px;word-break:break-all">${esc(ppath)}</div>` : ''}
      <p class="muted" style="font-size:11px">Any running workers or dev servers for this project will be stopped automatically.</p>
    `, `<button type="button" class="small" data-action="close-modal">Cancel</button>
        <button type="button" class="small subtle" data-action="remove-project" data-project="${esc(proj)}" data-delete-files="0">Remove from Holt (keep files)</button>
        <button type="button" class="small danger" data-action="remove-project" data-project="${esc(proj)}" data-delete-files="1">Delete project &amp; files from disk</button>`);
  } else if (a === 'remove-project') {
    const proj = d.project;
    const deleteFiles = d.deleteFiles === '1';
    await api('remove_project', { project: proj, delete_files: deleteFiles });
    $('#modal')?.close();
    if (state.project === proj) {
      state.project = '';
      resetProjectScopedState();
    }
    toast(deleteFiles ? `Deleted "${proj}" and its files from disk.` : `Removed "${proj}" from Holt (files kept on disk).`);
    await refresh(true, true);
  } else if (a === 'confirm-delete-item') {
    const id = d.id;
    const title = d.title || id;
    showModal(`Delete feature ${id}?`, `
      <p class="quiet" style="font-size:12px;line-height:1.7">This permanently removes <strong>${esc(id)} · ${esc(title)}</strong> from the board, cancels any queued/active runs for it, and commits the update to <code>.factory</code>.</p>
    `, `<button type="button" class="small" data-action="close-modal">Cancel</button>
        <button type="button" class="small danger" data-action="delete-item" data-id="${esc(id)}">Delete ${esc(id)}</button>`);
  } else if (a === 'delete-item') {
    const targetId = d.id;
    await api('delete_item', { project: state.project, id: targetId });
    $('#modal')?.close();
    state.items = (state.items || []).filter(i => i.id !== targetId);
    if (state.selected === targetId) state.selected = '__copilot__';
    state._lastMainHtml = '';
    render(true);
    toast(`Deleted feature ${targetId}.`);
    await refresh(true, true);
  } else if (a === 'delete-run') {
    await api('delete_run', { id: Number(d.id) });
    $('#modal')?.close();
    toast(`Deleted run #${d.id}.`);
    await refresh(true, true);
  } else if (a === 'toggle-copilot-speed') {
    state.copilotFast = !state.copilotFast;
    render(true);
  } else if (a === 'copy-text') {
    const txt = d.copy || '';
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(txt).catch(() => {});
    }
    toast('Copied to clipboard ✓');
  } else if (a === 'copilot-prompt') {
    const q = d.prompt || '';
    if (q) {
      await api('copilot_ask', { project: state.project, question: q, agent: state.copilotModel });
      toast('Sent to Project Copilot.');
      await refresh(true, true);
    }
  } else if (a === 'complete-step') {
    await api('complete_step', { project: state.project, id: d.id, step: Number(d.step) });
    toast(`Marked ${d.id} step ${d.step} done — continuing next features.`);
    await refresh(true, true);
  } else if (a === 'approve-idea') {
    state.approvedIds.add(d.id);
    await api('approve_idea', { project: state.project, id: d.id });
    $('#modal')?.close();
    toast(`Approved ${d.id}. Planner is scoping micro-steps.`);
    state.selected = d.id;
    await refresh();
  } else if (a === 'drop-idea') {
    const targetId = d.id;
    const res = await api('drop_item', { project: state.project, id: targetId });
    const renames = res?.renames || {};
    state.approvedIds.delete(targetId);
    state.items = (state.items || []).filter(i => i.id !== targetId);
    if (state.selected === targetId) state.selected = '__copilot__';
    else if (renames[state.selected]) state.selected = renames[state.selected];
    for (const [oldId, newId] of Object.entries(renames)) {
      if (state.approvedIds.delete(oldId)) state.approvedIds.add(newId);
    }
    const shiftCount = Object.keys(renames).length;
    state._lastMainHtml = '';
    render(true);
    toast(shiftCount ? `Dropped ${targetId}. Renumbered ${shiftCount} idea${shiftCount === 1 ? '' : 's'}.` : `Dropped ${targetId}.`);
    await refresh(true, true);
  } else if (a === 'propose-wave') {
    await api('propose_wave', { project: state.project });
    toast('Holt is proposing the next wave of 3–5 small features.');
    await refresh();
  } else if (a === 'open-drawer-tab') {
    const tab = d.drawerTab || 'live';
    if (d.id) state.drawerRunId = Number(d.id);
    if (state.termOpen && state.drawerTab === tab) {
      state.termOpen = false;
    } else {
      state.drawerTab = tab;
      state.termOpen = true;
    }
    renderTerminalDrawer();
  } else if (a === 'switch-drawer-tab') {
    state.drawerTab = d.drawerTab || 'live';
    renderTerminalDrawer();
  } else if (a === 'select-drawer-run') {
    state.drawerRunId = Number(d.id);
    renderTerminalDrawer();
  } else if (a === 'toggle-term') {
    state.termOpen = !state.termOpen;
    renderTerminalDrawer();
  } else if (a === 'select-term-proc') {
    state.termProcId = Number(d.id);
    renderTerminalDrawer();
  } else if (a === 'stop-term-proc') {
    await api('terminal_stop', { id: Number(d.id) });
    toast(`Stopped process #${d.id}.`);
    await refresh(true, true);
  } else if (a === 'start-dev-server') {
    await ensureAndOpenDevServer();
  } else if (a === 'open-external-url') {
    if (d.url && /^https?:\/\//i.test(d.url)) {
      await api('open_url', { url: d.url }).catch(() => {
        if (typeof window !== 'undefined') window.open(d.url, '_blank');
      });
      toast(`Opened ${d.url} in your browser.`);
    }
  } else if (a === 'dismiss-launchpad') {
    try { if (typeof localStorage !== 'undefined') localStorage.setItem('holt.launchpad.dismissed', '1'); } catch {}
    render(true);
  } else if (a === 'show-launchpad') {
    try { if (typeof localStorage !== 'undefined') localStorage.removeItem('holt.launchpad.dismissed'); } catch {}
    $('#modal')?.close();
    state.view = 'factory';
    state.tab = 'live';
    render(true);
  } else if (a === 'open-file-path') {
    if (d.path) {
      await api('terminal_run', { project: state.project, command: `open '${String(d.path).replace(/'/g, "'\\''")}'`, background: false, label: 'Open screenshot' });
      toast('Opened screenshot in Preview.');
    }
  } else if (a === 'edit-skill') {
    const existing = (state.telemetry?.skills || []).find(s => s.name === d.name);
    showModal(existing ? `Edit skill · ${existing.name}.md` : 'Create a new craft skill', `
      <form id="skill-form">
        <label class="field"><span>Skill name</span><input name="name" required value="${esc(existing?.name || '')}" placeholder="e.g. react-craft or mobile-ios" ${existing ? 'readonly' : 'autofocus'}></label>
        <label class="field"><span>Instructions (Markdown)</span><textarea name="content" rows="10" required placeholder="# My Craft Skill&#10;- Prefer ...">${esc(existing?.content || '')}</textarea></label>
        <button type="submit" class="primary small">Save skill</button>
      </form>
    `, `<button type="button" class="small" data-action="close-modal">Cancel</button>`);
  } else if (a === 'open-redo-kickoff') {
    const needId = Number(d.need);
    const enabled = enabledAgents();
    const curKickoff = routeModel('kickoff');
    showModal('Redo Kickoff proposal', `
      <p class="quiet" style="font-size:12px;margin-bottom:14px">Tell the Architect what to change (style, scope, or features) and optionally switch models. Holt will replace the current proposal with a fresh one.</p>
      <form id="redo-kickoff-form" data-need="${needId}">
        ${enabled.length ? `<label class="field"><span>Kickoff model</span><select name="model">${enabled.map(m => `<option value="${esc(m)}" ${m === curKickoff ? 'selected' : ''}>${esc(modelDisplayName(m))}</option>`).join('')}</select></label>` : ''}
        <label class="field"><span>What would you like changed? (optional)</span><textarea name="feedback" rows="3" placeholder="e.g. Make it more minimal, focus on offline export, drop social features…" autofocus></textarea></label>
        <button type="submit" class="primary small">${icon('spark')} Redo kickoff ${icon('arrow')}</button>
      </form>
    `, `<button type="button" class="small" data-action="close-modal">Cancel</button>`);
  } else if (a === 'open-live-server') {
    await ensureAndOpenDevServer();
  } else if (a === 'git-pull') {
    const res = await api('git_pull', { project: state.project });
    toast(res?.output || 'Pulled latest changes.');
    await refresh(true, true);
  } else if (a === 'set-target-branch') {
    const inp = document.getElementById('target-branch-input');
    const branch = inp?.value?.trim();
    if (!branch) return toast('Enter a branch name');
    const res = await api('set_target_branch', { project: state.project, branch });
    toast(`Target branch set to ${res.branch}`);
    await refresh(true, true);
    await openCheckpointsModal();
  } else if (a === 'git-push') {
    const res = await api('git_push', { project: state.project });
    toast(res?.output || 'Pushed to origin.');
    await refresh(true, true);
  } else if (a === 'create-pr') {
    const f = selectedItem();
    const res = await api('create_pr', { project: state.project, title: f ? `${f.id}: ${f.title}` : `${state.project}: Holt updates` });
    toast(res?.url ? `PR created: ${res.url}` : 'Pull request created.');
    await refresh(true, true);
  } else if (a === 'comment-line') {
    showModal(`Comment on ${d.file}:${d.line}`, `
      <p class="quiet" style="font-size:12px;margin-bottom:12px">Holt will send this line-specific instruction straight to the worker.</p>
      <form id="line-comment-form" data-id="${esc(d.id)}" data-file="${esc(d.file)}" data-line="${esc(d.line)}">
        <label class="field"><span>Instruction</span><textarea name="note" rows="3" required placeholder="Describe what should change at this line…" autofocus></textarea></label>
        <button type="submit" class="primary small">Send to worker ${icon('arrow')}</button>
      </form>
    `, `<button type="button" class="small" data-action="close-modal">Cancel</button>`);
  } else if (a === 'toggle-rail') {
    state.railOpen = !state.railOpen;
    render(true);
  } else if (a === 'toggle-inspector') {
    state.inspectorOpen = !state.inspectorOpen;
    render(true);
  } else if (a === 'reload-side-preview') {
    const pv = await api('preview_branch', { project: state.project, id: d.id, open: false });
    state.sidePreview[d.id] = pv;
    render(true);
    toast('Preview reloaded.');
  } else if (a === 'preview-item') {
    await openPreviewModal(d.id);
  } else if (a === 'open-feature-modal') {
    await openFeatureModal(d.id, 'overview');
  } else if (a === 'open-live-feature') {
    await openFeatureModal(d.id, 'live', d.run ? Number(d.run) : null);
  } else if (a === 'jump-ideas') {
    state.view = 'factory'; state.tab = 'ideas'; render(true);
  } else if (a === 'jump-runs') {
    state.view = 'runs'; render(true);
  } else if (a === 'jump-next') {
    state.view = 'next'; render(true);
  } else if (a === 'jump-model-usage') {
    if (d.account) state.usageAccount = d.account;
    state.view = 'usage'; render(true);
  } else if (a === 'launch-external-preview') {
    await api('preview_branch', { project: state.project, id: d.id, open: true });
    toast('Opened preview.');
  } else if (a === 'review-run') {
    await openReviewModal(d.id);
  } else if (a === 'submit-approve-review') {
    const note = $('#review-note-input')?.value || 'Approved in Holt';
    await api('approve_review', { id: Number(d.id), diff: state.reviewDiff?.diff || '', note });
    $('#modal')?.close();
    toast('Review approved and queued for merge.');
    await refresh();
  } else if (a === 'submit-request-changes') {
    const note = ($('#review-note-input')?.value || '').trim();
    if (!note) { toast('Enter a note describing what to change.'); return; }
    await api('request_changes', { id: Number(d.id), diff: state.reviewDiff?.diff || '', note });
    $('#modal')?.close();
    toast('Changes requested. Workhorse will update this branch.');
    await refresh();
  } else if (a === 'open-run') {
    await openRunModal(d.id);
  } else if (a === 'start-run') {
    await api('start_run', { id: Number(d.id) });
    $('#modal')?.close();
    toast(`Started run #${d.id}.`);
    await refresh();
  } else if (a === 'stop-run') {
    await api('stop_run', { id: Number(d.id) });
    $('#modal')?.close();
    toast(`Stopped run #${d.id}.`);
    await refresh();
  } else if (a === 'retry-review') {
    await api('retry_review', { id: Number(d.id) });
    toast('Retrying focused review.');
    await refresh();
  } else if (a === 'undo-run') {
    await api('undo_run', { id: Number(d.id) });
    $('#modal')?.close();
    toast(`Undid merge for run #${d.id}.`);
    await refresh();
  } else if (a === 'diagnose') {
    const res = await api('diagnose', { need: Number(d.need), auto_fix: true });
    if (res?.auto_fixed) {
      toast(`Auto-fixed & restarted run #${res.run}: ${res.fix}`);
    } else {
      toast('Smart planner is diagnosing and will auto-fix & retry when ready.');
    }
    await refresh(true, true);
  } else if (a === 'answer-need') {
    await api('answer', { id: Number(d.need), answer: d.answer });
    toast('Decision recorded.');
    await refresh();
  } else if (a === 'approve-ideas-batch') {
    await api('answer', { id: Number(d.need), answer: 'approve' });
    toast('Approved all ideas in this wave for planning.');
    await refresh();
  } else if (a === 'dismiss-ideas-batch') {
    await api('answer', { id: Number(d.need), answer: 'dismiss' });
    toast('Dismissed idea batch.');
    await refresh(true, true);
  } else if (a === 'configure-appearance') {
    const remoteAp = await api('get_appearance', {}).catch(() => null);
    const ap = { ...loadAppearance(), ...fromBackendAppearance(remoteAp) };
    saveAppearance(ap);
    applyAppearance(ap);
    const presets = [
      ['temple', 'Greek Temple', 'url(assets/temple-bg.jpg)'],
      ['stone', 'Aged Stone', 'linear-gradient(160deg,#1b1713 0%,#2b241d 55%,#16120e 100%)'],
      ['umber', 'Dark Umber', 'linear-gradient(160deg,#18100b 0%,#2f1f14 55%,#130d09 100%)'],
      ['solid', 'Solid Dark', 'linear-gradient(160deg,#1c1b1a,#242322)'],
    ];
    const renderSavedWallpapers = (curAp) => {
      const list = Array.isArray(curAp.wallpapers) ? curAp.wallpapers : [];
      if (!list.length) return '';
      return `<div style="margin-bottom:14px">
        <div class="between" style="margin-bottom:6px"><span style="font-size:11px;color:var(--quiet)">Saved wallpapers (${list.length})</span><span class="mono muted" style="font-size:10px">~/.holt/wallpapers</span></div>
        <div class="stack" style="gap:4px">
          ${list.map(wp => {
            const active = curAp.preset === 'custom' && curAp.activeWallpaper === wp;
            return `<div class="between" style="padding:6px 10px;border:1px solid ${active ? 'var(--ink)' : 'var(--rule)'};border-radius:4px;background:var(--panel)">
              <button type="button" class="textbtn mono" style="font-size:11px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;max-width:280px" data-ap-select-wp="${esc(wp)}">${active ? '✓ ' : ''}${esc(wp)}</button>
              <button type="button" class="small ghost" data-ap-del-wp="${esc(wp)}">Delete</button>
            </div>`;
          }).join('')}
        </div>
      </div>`;
    };
    showModal('Appearance', `
      <p class="quiet" style="font-size:12px;margin-bottom:14px">Customize the smoked-stone translucent background, warm/cool tone, and saved wallpapers while keeping Holt's sharp rectangular layout. Changes save automatically.</p>
      <div class="app-swatch-grid" style="margin-bottom:14px">
        ${presets.map(([id, label, bg]) => `<button type="button" class="app-swatch ${ap.preset === id ? 'active' : ''}" data-ap-preset="${id}"><span class="app-swatch-thumb" style="background-image:${bg}"></span><span>${esc(label)}</span></button>`).join('')}
      </div>
      <div class="between" style="margin-bottom:12px;padding:8px 12px;border:1px solid var(--rule);border-radius:4px">
        <span style="font-size:12px" class="quiet">Glass tone</span>
        <div class="flex" style="gap:6px">
          <button type="button" class="small ${ap.tone !== 'cool' ? 'primary' : 'subtle'}" data-ap-tone="warm">Warm bronze</button>
          <button type="button" class="small ${ap.tone === 'cool' ? 'primary' : 'subtle'}" data-ap-tone="cool">Cool stone</button>
        </div>
      </div>
      <div class="between" style="margin-bottom:12px;padding:10px 12px;border:1px solid var(--rule);border-radius:4px">
        <span style="font-size:12px" class="quiet">${ap.preset === 'custom' ? `Active: ${esc(ap.activeWallpaper || 'Custom image')}` : 'Upload your own background image'}</span>
        <label class="small subtle" style="display:inline-flex;align-items:center;padding:4px 10px;border:1px solid var(--line);border-radius:4px;cursor:pointer;font-size:11px">
          Upload image
          <input type="file" id="ap-upload" accept="image/*" style="display:none">
        </label>
      </div>
      <div id="ap-wp-library">${renderSavedWallpapers(ap)}</div>
      <div class="stack" style="gap:12px">
        <label class="field"><span class="between"><span>Panel &amp; sidebar blur</span><strong class="mono" id="ap-pblur-val">${ap.panelBlur}px</strong></span><input id="ap-pblur" type="range" min="0" max="28" value="${ap.panelBlur}"></label>
        <label class="field"><span class="between"><span>Right main area blur</span><strong class="mono" id="ap-mblur-val">${ap.mainBlur}px</strong></span><input id="ap-mblur" type="range" min="0" max="28" value="${ap.mainBlur}"></label>
        <label class="field"><span class="between"><span>Glass tint opacity</span><strong class="mono" id="ap-tint-val">${ap.tint}%</strong></span><input id="ap-tint" type="range" min="20" max="92" value="${ap.tint}"></label>
      </div>
    `, `<button type="button" class="small ghost" data-action="reset-appearance">Reset</button><button type="button" class="primary small" data-action="close-modal">Done</button>`);
    const m = $('#modal');
    let saveTimer = null;
    const wireWpEvents = () => {
      m.querySelectorAll('[data-ap-select-wp]').forEach(btn => {
        btn.addEventListener('click', async () => {
          const wp = btn.dataset.apSelectWp;
          const res = await api('save_appearance', { preset: 'custom', active_wallpaper: wp }).catch(() => null);
          const next = res ? { ...loadAppearance(), ...fromBackendAppearance(res) } : { ...loadAppearance(), preset: 'custom', activeWallpaper: wp };
          syncUi(next, false);
        });
      });
      m.querySelectorAll('[data-ap-del-wp]').forEach(btn => {
        btn.addEventListener('click', async () => {
          const wp = btn.dataset.apDelWp;
          const res = await api('delete_wallpaper', { name: wp }).catch(() => null);
          if (res) {
            const next = { ...loadAppearance(), ...fromBackendAppearance(res) };
            syncUi(next, false);
            toast(`Deleted ${wp}.`);
          }
        });
      });
    };
    const syncUi = (next, pushBackend = true) => {
      saveAppearance(next);
      applyAppearance(next);
      m.querySelectorAll('[data-ap-preset]').forEach(el => el.classList.toggle('active', el.dataset.apPreset === next.preset));
      m.querySelectorAll('[data-ap-tone]').forEach(el => {
        const isOn = el.dataset.apTone === (next.tone || 'warm');
        el.classList.toggle('primary', isOn);
        el.classList.toggle('subtle', !isOn);
      });
      const pv = m.querySelector('#ap-pblur-val'); if (pv) pv.textContent = `${next.panelBlur}px`;
      const mv = m.querySelector('#ap-mblur-val'); if (mv) mv.textContent = `${next.mainBlur}px`;
      const tv = m.querySelector('#ap-tint-val'); if (tv) tv.textContent = `${next.tint}%`;
      const lib = m.querySelector('#ap-wp-library');
      if (lib) {
        lib.innerHTML = renderSavedWallpapers(next);
        wireWpEvents();
      }
      if (pushBackend) {
        clearTimeout(saveTimer);
        saveTimer = setTimeout(() => { persistAppearanceToBackend(next); }, 120);
      }
    };
    wireWpEvents();
    m.querySelectorAll('[data-ap-preset]').forEach(el => {
      el.addEventListener('click', () => syncUi({ ...loadAppearance(), preset: el.dataset.apPreset }));
    });
    m.querySelectorAll('[data-ap-tone]').forEach(el => {
      el.addEventListener('click', () => syncUi({ ...loadAppearance(), tone: el.dataset.apTone }));
    });
    m.querySelector('#ap-pblur')?.addEventListener('input', e => syncUi({ ...loadAppearance(), panelBlur: Number(e.target.value) }));
    m.querySelector('#ap-mblur')?.addEventListener('input', e => syncUi({ ...loadAppearance(), mainBlur: Number(e.target.value) }));
    m.querySelector('#ap-tint')?.addEventListener('input', e => syncUi({ ...loadAppearance(), tint: Number(e.target.value) }));
    m.querySelector('#ap-upload')?.addEventListener('change', e => {
      const file = e.target.files?.[0];
      if (!file) return;
      const reader = new FileReader();
      reader.onload = () => {
        const img = new Image();
        img.onload = async () => {
          const max = 1600;
          const scale = Math.min(1, max / Math.max(img.width, img.height));
          const c = document.createElement('canvas');
          c.width = Math.max(1, Math.round(img.width * scale));
          c.height = Math.max(1, Math.round(img.height * scale));
          c.getContext('2d').drawImage(img, 0, 0, c.width, c.height);
          const dataUrl = c.toDataURL('image/jpeg', 0.85);
          const b64 = dataUrl.includes(',') ? dataUrl.split(',')[1] : dataUrl;
          try {
            const up = await api('upload_wallpaper', { filename: file.name || 'wallpaper.jpg', data_b64: b64 });
            const next = { ...loadAppearance(), ...fromBackendAppearance(up) };
            syncUi(next, false);
            toast('Wallpaper saved to ~/.holt/wallpapers.');
          } catch {
            try {
              syncUi({ ...loadAppearance(), preset: 'custom', customUrl: dataUrl }, false);
              toast('Custom background applied locally.');
            } catch {
              toast('Image too large — try a smaller wallpaper.', true);
            }
          }
        };
        img.src = String(reader.result || '');
      };
      reader.readAsDataURL(file);
    });
  } else if (a === 'check-update') {
    toast('Checking GitHub Releases…');
    const res = await api('check_update', {}).catch(err => ({ ok: false, note: String(err?.message || err) }));
    state.updateInfo = res;
    if (res?.update_available) {
      toast(`Update available: ${res.latest}`);
    } else {
      toast(res?.note || `Holt v${res?.current || '0.2.0'} is up to date.`);
    }
    render(true);
  } else if (a === 'apply-update') {
    state.updatingApp = true;
    state.updateProgressText = `Starting update to ${state.updateInfo?.latest || 'latest'}…`;
    render(true);
    try {
      const res = await api('apply_update', {});
      state.updateProgressText = `Downloading ${res?.latest || state.updateInfo?.latest || 'update'}… app will relaunch automatically.`;
      toast(state.updateProgressText);
      render(true);
      let ticks = 0;
      const pollUpd = setInterval(async () => {
        ticks += 1;
        try {
          const st = await api('update_status', {});
          if (st?.last_line) {
            state.updateProgressText = st.last_line.replace(/^\[update\]\s*/, '');
          }
          if (st?.failed) {
            clearInterval(pollUpd);
            state.updatingApp = false;
            toast(`Update failed: ${state.updateProgressText} — use Release ↗ to download manually.`);
            render(true);
            return;
          }
          if (st?.done || ticks >= 45) {
            clearInterval(pollUpd);
            state.updatingApp = false;
            render(true);
            return;
          }
          if (state.view === 'settings') render(true);
        } catch {
          // Daemon may be restarting after installing the new app bundle.
          if (ticks >= 45) {
            clearInterval(pollUpd);
            state.updatingApp = false;
          }
        }
      }, 1200);
    } catch (err) {
      state.updatingApp = false;
      state.updateProgressText = '';
      toast(`Update failed: ${err?.message || err} — try downloading from GitHub Releases.`);
      render(true);
    }
  } else if (a === 'dismiss-phase-banner') {
    if (d.key) state.dismissedPhaseBanner[d.key] = true;
    render(true);
  } else if (a === 'auto-assign-models') {
    const coding = enabledAgents();
    if (!coding.length) {
      toast('Connect at least one coding model first.');
      return;
    }
    const scoreFrontier = (id) => {
      const s = id.toLowerCase();
      if (s === 'antigravity' || s.includes('opus') || s.includes('gpt-5') || s.includes('o3')) return 100;
      if (s === 'codex' || s === 'claude' || s.includes('sonnet') || s.includes('gemini-2.5-pro') || s.includes('gemini-3') || s.includes('muse') || s.includes('glm-5')) return 85;
      if (s.includes('flash') || s.includes('mini') || s.includes('haiku') || s.includes('nano')) return 40;
      return 65;
    };
    const scoreWorkhorse = (id) => {
      const s = id.toLowerCase();
      if (s.includes('deepseek') || s.includes('flash') || s.includes('coder') || s.includes('qwen')) return 95;
      if (s === 'codex' || s.includes('mini') || s.includes('sonnet')) return 80;
      return 60;
    };
    const byFrontier = [...coding].sort((a, b) => scoreFrontier(b) - scoreFrontier(a));
    const byWorkhorse = [...coding].sort((a, b) => scoreWorkhorse(b) - scoreWorkhorse(a));
    const frontierChain = byFrontier.slice(0, 3);
    const workhorseChain = byWorkhorse.slice(0, 3);
    if (!state.project) {
      toast(`Recommended pairing: ${modelDisplayName(frontierChain[0])} (Plan/UI) + ${modelDisplayName(workhorseChain[0])} (Build). Add a project to apply.`);
      return;
    }
    const assignments = [
      ['kickoff', frontierChain],
      ['plan', frontierChain],
      ['ui_build', frontierChain],
      ['build', workhorseChain],
      ['review', frontierChain],
      ['research', frontierChain],
    ];
    for (const [stage, models] of assignments) {
      await api('set_project_route', { project: state.project, stage, models });
    }
    await refresh(true, true);
    toast(`Auto-assigned: ${modelDisplayName(frontierChain[0])} for Plan/UI/Review · ${modelDisplayName(workhorseChain[0])} for Code Builder.`);
  } else if (a === 'filter-stage-models') {
    const entries = allConnectedModelEntries();
    const ig = state.config?.image_gen || {};
    const vc = state.config?.voice || {};
    showModal('Coding Stage Model Visibility', `
      <p class="quiet" style="font-size:12px;margin-bottom:14px">Uncheck any image, audio, or utility model to hide it from Kickoff, Planner, UI Builder, Code Builder, Reviewer, and Critic. Hidden models stay available for Image Generation and Voice Dictation.</p>
      <div class="endpoint-models-list" style="max-height:340px">
        ${entries.length ? entries.map(e => {
          const badges = [];
          if (ig.provider === 'api' && ig.agent === e.agent && ig.model === e.model) badges.push('Image API');
          if (vc.enabled && vc.agent === e.agent && vc.model === e.model) badges.push('Voice API');
          return `<div class="endpoint-model-item">
            <label style="cursor:pointer">
              <input type="checkbox" data-stage-vis-agent="${esc(e.agent)}" data-stage-vis-model="${esc(e.model)}" ${e.hidden ? '' : 'checked'}>
              <code>${esc(e.model || e.agent)}</code>
              <span class="muted" style="font-size:10.5px;margin-left:6px">${esc(e.agent)}${badges.length ? ` · ${badges.join(', ')}` : ''}</span>
            </label>
          </div>`;
        }).join('') : '<div class="muted" style="padding:12px;font-size:12px">No connected models yet.</div>'}
      </div>
    `, `<button type="button" class="primary small" data-action="close-modal">Done</button>`);
    $('#modal')?.querySelectorAll('[data-stage-vis-agent]').forEach(cb => {
      cb.addEventListener('change', async () => {
        const agent = cb.dataset.stageVisAgent;
        const model = cb.dataset.stageVisModel || '';
        const hide = !cb.checked;
        try {
          const payload = { name: agent, hide_from_stages: hide };
          if (model) payload.model_id = model;
          await api('update_connection', payload);
          await refresh(true, true);
          toast(hide ? `Hidden ${model || agent} from coding stages.` : `Showing ${model || agent} in coding stages.`);
        } catch (err) {
          cb.checked = !cb.checked;
          toast(`Could not update visibility: ${err?.message || err}`);
        }
      });
    });
  } else if (a === 'open-update-url') {
    const url = state.updateInfo?.download_url || state.updateInfo?.release_url || 'https://github.com/eiffelcsy/holt-software-factory/releases';
    await api('open_url', { url }).catch(() => {
      if (typeof window !== 'undefined') window.open(url, '_blank');
    });
  } else if (a === 'open-doctor') {
    const micCheckPromise = (async () => {
      try {
        if (typeof navigator !== 'undefined' && navigator?.permissions?.query) {
          const p = await navigator.permissions.query({ name: 'microphone' });
          if (p?.state === 'granted') return { label: 'Microphone (Voice API)', status: 'ok', detail: 'Permission granted' };
          if (p?.state === 'denied') return { label: 'Microphone (Voice API)', status: 'warn', detail: 'Blocked in WebView/macOS Privacy — enable under System Settings -> Microphone' };
          return { label: 'Microphone (Voice API)', status: 'ok', detail: 'Will prompt when dictation mic is clicked' };
        }
      } catch {}
      return null;
    })();
    const [res, hscan, micRow] = await Promise.all([
      api('doctor', {}),
      api('health_scan', {}).catch(() => null),
      micCheckPromise,
    ]);
    const checks = [...(Array.isArray(res?.checks) ? res.checks : [])];
    if (micRow) checks.push(micRow);
    const sum = res?.summary || { ok: 0, warn: 0, err: 0 };
    const wtCount = Array.isArray(hscan?.stale_worktrees) ? hscan.stale_worktrees.length : 0;
    const diagCount = Number(hscan?.stale_diagnostics || 0);
    const reclaimMb = Number(hscan?.reclaimable_mb || 0);
    const cleanupBlock = hscan ? `<div class="between" style="margin-bottom:14px;padding:10px 12px;border:1px solid var(--rule);border-radius:4px;gap:12px">
      <div>
        <strong style="font-size:12px">Disk &amp; Worktree Cleanup</strong>
        <div class="mono muted" style="font-size:10.5px;margin-top:2px">${wtCount} stale worktree(s) · ${diagCount} old diagnostics/logs · ${reclaimMb} MB reclaimable</div>
      </div>
      <button type="button" class="small ${(wtCount + diagCount) > 0 ? 'primary' : 'subtle'}" data-action="cleanup-health" ${(wtCount + diagCount) === 0 ? 'disabled' : ''}>${(wtCount + diagCount) > 0 ? `Clean up ${reclaimMb} MB` : 'Clean'}</button>
    </div>` : '';
    showModal('System Doctor & Backup', `
      <div class="between" style="margin-bottom:14px;padding:10px 12px;border:1px solid var(--rule);border-radius:4px">
        <span class="mono" style="font-size:11px"><span class="green">${sum.ok} ok</span> · <span class="amber">${sum.warn} warn</span> · <span class="red">${sum.err} err</span></span>
        <span class="mono muted" style="font-size:10.5px">State size: ${esc(String(hscan?.home_mb ?? res?.home_mb ?? 0))} MB</span>
      </div>
      <div class="panel" style="margin-bottom:14px">
        ${checks.map(c => {
          const sym = c.status === 'ok' ? '✓' : c.status === 'warn' ? '!' : '✗';
          const cls = c.status === 'ok' ? 'green' : c.status === 'warn' ? 'amber' : 'red';
          return `<div class="model-row" style="padding:10px 14px">
            <span class="mono ${cls}" style="width:18px;text-align:center;font-weight:700">${sym}</span>
            <div><strong>${esc(c.label)}</strong><small>${esc(c.detail || '')}${c.hint ? ` — <code>${esc(c.hint)}</code>` : ''}</small></div>
            <span></span><span></span><span></span>
          </div>`;
        }).join('')}
      </div>
      ${cleanupBlock}
      <div class="flex" style="gap:8px;flex-wrap:wrap">
        <button type="button" class="small subtle" data-action="export-diagnostics">Export diagnostics JSON</button>
        <button type="button" class="small subtle" data-action="export-settings">Export settings (no keys)</button>
        <label class="small subtle" style="display:inline-flex;align-items:center;padding:4px 10px;border:1px solid var(--line);border-radius:4px;cursor:pointer;font-size:11px">
          Import settings
          <input type="file" id="import-settings-file" accept=".json,application/json" style="display:none">
        </label>
      </div>
    `, `<button type="button" class="small ghost" data-action="open-doctor">Re-run</button><button type="button" class="primary small" data-action="close-modal">Done</button>`);
    $('#import-settings-file')?.addEventListener('change', async (ev) => {
      const file = ev.target.files?.[0];
      if (!file) return;
      try {
        const parsed = JSON.parse(await file.text());
        const r = await api('import_settings', { settings: parsed });
        toast(`Imported settings: ${(r?.applied || []).join(', ') || 'none'}`);
        $('#modal')?.close();
        await refresh(true, true);
      } catch (err) {
        toast(`Import failed: ${err?.message || err}`, true);
      }
    });
  } else if (a === 'cleanup-health') {
    const r = await api('cleanup_health', {});
    toast(`Freed ${r?.freed_mb ?? 0} MB (${r?.removed_worktrees ?? 0} worktrees, ${r?.removed_files ?? 0} files, ${r?.pruned_events ?? 0} old events).`);
    await handleAction({ dataset: { action: 'open-doctor' } });
  } else if (a === 'configure-safety') {
    const sf = state.config?.safety || { block_destructive_commands: true, sandbox_workers: false, extra_blocked_patterns: [] };
    showModal('Safety & Guardrails', `
      <p class="quiet" style="font-size:12px;margin-bottom:14px">Protect your Mac from destructive or credential-reading shell commands run by autonomous workers.</p>
      <form id="safety-form">
        <label class="flex" style="gap:8px;margin-bottom:10px;font-size:12.5px;cursor:pointer"><input type="checkbox" name="block_destructive_commands" style="width:auto" ${sf.block_destructive_commands !== false ? 'checked' : ''}> Block destructive commands (<code>rm -rf ~</code>, force-push, SSH/AWS reads, <code>curl | sh</code>)</label>
        <label class="flex" style="gap:8px;margin-bottom:14px;font-size:12.5px;cursor:pointer"><input type="checkbox" name="sandbox_workers" style="width:auto" ${sf.sandbox_workers ? 'checked' : ''}> Confine worker writes with macOS <code>sandbox-exec</code></label>
        <label class="field"><span>Extra blocked patterns (one per line)</span><textarea name="extra_blocked_patterns" rows="4" placeholder="npm publish&#10;docker push">${esc((sf.extra_blocked_patterns || []).join('\n'))}</textarea></label>
        <button type="submit" class="primary small">Save safety settings</button>
      </form>
    `);
  } else if (a === 'configure-budget') {
    const lim = state.config?.limits || {};
    showModal('Spend & Circuit Breaker', `
      <p class="quiet" style="font-size:12px;margin-bottom:14px">Cap daily API spend and auto-pause a project if consecutive runs keep failing.</p>
      <form id="budget-form">
        <div class="split">
          <label class="field"><span>Daily spend cap (USD, blank = none)</span><input name="daily_spend_cap_usd" type="number" step="0.5" min="0" value="${lim.daily_spend_cap_usd ?? ''}" placeholder="e.g. 20"></label>
          <label class="field"><span>Auto-pause after failed runs (0 = off)</span><input name="circuit_breaker_failures" type="number" min="0" max="20" value="${lim.circuit_breaker_failures ?? 3}"></label>
        </div>
        <button type="submit" class="primary small">Save limits</button>
      </form>
    `);
  } else if (a === 'configure-notifications') {
    const nf = state.config?.notifications || { enabled: true, on_needs_you: true, on_stalled: true, on_failed: true, on_merged: false, on_phase_complete: true };
    showModal('Notifications', `
      <p class="quiet" style="font-size:12px;margin-bottom:14px">Control which events trigger macOS notifications and when Quiet Hours silence alerts.</p>
      <form id="notifications-form">
        <label class="flex" style="gap:8px;margin-bottom:10px;font-size:12.5px;cursor:pointer"><input type="checkbox" name="enabled" style="width:auto" ${nf.enabled !== false ? 'checked' : ''}> Enable desktop notifications</label>
        <div class="stack" style="gap:6px;margin:0 0 14px 20px;font-size:12px">
          <label class="flex" style="gap:8px;cursor:pointer"><input type="checkbox" name="on_phase_complete" style="width:auto" ${nf.on_phase_complete !== false ? 'checked' : ''}> Phase &amp; plan complete (🎉 all features shipped)</label>
          <label class="flex" style="gap:8px;cursor:pointer"><input type="checkbox" name="on_needs_you" style="width:auto" ${nf.on_needs_you !== false ? 'checked' : ''}> Decisions &amp; approvals (Needs you)</label>
          <label class="flex" style="gap:8px;cursor:pointer"><input type="checkbox" name="on_stalled" style="width:auto" ${nf.on_stalled !== false ? 'checked' : ''}> Stalled-run watchdog</label>
          <label class="flex" style="gap:8px;cursor:pointer"><input type="checkbox" name="on_failed" style="width:auto" ${nf.on_failed !== false ? 'checked' : ''}> Failed runs, merge conflicts &amp; circuit breaker</label>
          <label class="flex" style="gap:8px;cursor:pointer"><input type="checkbox" name="on_merged" style="width:auto" ${nf.on_merged ? 'checked' : ''}> Individual shipped / merged steps</label>
        </div>
        <div class="split">
          <label class="field"><span>Quiet Hours start (0–23)</span><input name="quiet_start_hour" type="number" min="0" max="23" value="${nf.quiet_start_hour ?? ''}" placeholder="e.g. 22"></label>
          <label class="field"><span>Quiet Hours end (0–23)</span><input name="quiet_end_hour" type="number" min="0" max="23" value="${nf.quiet_end_hour ?? ''}" placeholder="e.g. 8"></label>
        </div>
        <button type="submit" class="primary small">Save notification settings</button>
      </form>
    `);
  } else if (a === 'assistant-confirm' || a === 'assistant-cancel') {
    const res = await api('assistant_confirm_actions', {
      thread_id: state.assistantThreadId,
      message_id: Number(d.msg),
      approve: a === 'assistant-confirm',
    });
    if (Array.isArray(res?.messages)) state.assistantMessages = res.messages;
    if (Array.isArray(res?.threads)) state.assistantThreads = res.threads;
    toast(a === 'assistant-confirm' ? 'Confirmed actions executed.' : 'Cancelled destructive actions.');
    render(true);
  } else if (a === 'onboard-models') {
    $('#modal')?.close();
    state.view = 'models';
    render(true);
  } else if (a === 'export-diagnostics') {
    const res = await api('diagnostics_export', {});
    toast(`Saved diagnostics to ${res?.path || '~/.holt/'}`);
  } else if (a === 'export-settings') {
    const data = await api('export_settings', {});
    const blob = new Blob([JSON.stringify(data, null, 2)], { type: 'application/json' });
    const url = URL.createObjectURL(blob);
    const link = document.createElement('a');
    link.href = url;
    link.download = 'holt-settings.json';
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    toast('Downloaded holt-settings.json (no API keys included).');
  } else if (a === 'reset-appearance') {
    const def = { ...DEFAULT_APPEARANCE };
    saveAppearance(def);
    applyAppearance(def);
    persistAppearanceToBackend(def);
    $('#modal')?.close();
    toast('Appearance reset to Greek Temple Dusk.');
    render(true);
  } else if (a === 'configure-image-gen') {
    const info = await api('image_gen_status').catch(() => ({ provider: 'agy' }));
    const gateways = Object.entries(state.config?.agents || {}).filter(([, v]) => v?.secret_ref).map(([k]) => k);
    showModal('Image Generation', `
      <p class="quiet" style="font-size:12px;margin-bottom:14px">Choose which backend Holt uses when workers call <code>generate_image</code>.</p>
      <label class="field"><span>Provider</span>
        <select name="provider">
          <option value="agy" ${info.provider !== 'api' ? 'selected' : ''}>Antigravity (agy) — built-in default</option>
          <option value="api" ${info.provider === 'api' ? 'selected' : ''}>OpenAI-compatible API (/images/generations)</option>
        </select>
      </label>
      <div class="grid2" style="gap:10px">
        <label class="field"><span>Reuse connected gateway (optional)</span>
          <select name="agent">
            <option value="">Standalone endpoint below</option>
            ${gateways.map(g => `<option value="${esc(g)}" ${info.agent === g ? 'selected' : ''}>${esc(g)}</option>`).join('')}
          </select>
        </label>
        <label class="field"><span>Model</span><input name="model" value="${esc(info.model || '')}" placeholder="gpt-image-1"></label>
      </div>
      <div class="grid2" style="gap:10px">
        <label class="field"><span>Base URL (optional if reusing gateway)</span><input name="base_url" value="${esc(info.base_url || '')}" placeholder="https://api.openai.com/v1"></label>
        <label class="field"><span>Size</span>
          <select name="size">
            ${['1024x1024', '1536x1024', '1024x1536', '1792x1024'].map(sz => `<option value="${sz}" ${(info.size || '1024x1024') === sz ? 'selected' : ''}>${sz}</option>`).join('')}
          </select>
        </label>
      </div>
      <label class="field"><span>API Key ${info.has_key ? '<small class="muted">(saved in Keychain — leave blank to keep)</small>' : '<small class="muted">(optional if reusing gateway)</small>'}</span><input name="api_key" type="password" placeholder="${info.has_key ? '••••••••' : 'sk-…'}"></label>
    `, `<button type="button" class="small" data-action="close-modal">Cancel</button><button type="button" class="primary small" data-action="save-image-gen">Save</button>`);
  } else if (a === 'save-image-gen') {
    const f = $('#modal');
    await api('save_image_gen_config', {
      provider: f.querySelector('[name="provider"]')?.value || 'agy',
      agent: f.querySelector('[name="agent"]')?.value || '',
      base_url: f.querySelector('[name="base_url"]')?.value || '',
      model: f.querySelector('[name="model"]')?.value || '',
      size: f.querySelector('[name="size"]')?.value || '1024x1024',
      api_key: f.querySelector('[name="api_key"]')?.value || '',
    });
    f.close();
    toast('Saved image generation settings.');
    await refresh(true, true);
  } else if (a === 'configure-voice') {
    const info = await api('voice_status').catch(() => ({ enabled: false }));
    const gateways = Object.entries(state.config?.agents || {}).filter(([, v]) => v?.secret_ref).map(([k]) => k);
    showModal('Voice Dictation API', `
      <p class="quiet" style="font-size:12px;margin-bottom:14px">Connect any Whisper-compatible <code>/audio/transcriptions</code> API (OpenAI, Groq, Together, or local Whisper) to enable the mic button in every chatbox.</p>
      <label class="field" style="display:flex;align-items:center;gap:8px;cursor:pointer;margin-bottom:12px">
        <input type="checkbox" name="enabled" style="width:auto" ${info.enabled ? 'checked' : ''}>
        <span>Enable Voice Dictation mic button in all chatboxes</span>
      </label>
      <div class="grid2" style="gap:10px">
        <label class="field"><span>Reuse connected gateway (optional)</span>
          <select name="agent">
            <option value="">Standalone endpoint below</option>
            ${gateways.map(g => `<option value="${esc(g)}" ${info.agent === g ? 'selected' : ''}>${esc(g)}</option>`).join('')}
          </select>
        </label>
        <label class="field"><span>Model</span><input name="model" value="${esc(info.model || '')}" placeholder="whisper-1 or whisper-large-v3-turbo"></label>
      </div>
      <div class="grid2" style="gap:10px">
        <label class="field"><span>Base URL (optional if reusing gateway)</span><input name="base_url" value="${esc(info.base_url || '')}" placeholder="https://api.openai.com/v1"></label>
        <label class="field"><span>Language (optional)</span><input name="language" value="${esc(info.language || '')}" placeholder="auto (or e.g. en)"></label>
      </div>
      <label class="field"><span>API Key ${info.has_key ? '<small class="muted">(saved in Keychain — leave blank to keep)</small>' : '<small class="muted">(optional for localhost or gateway)</small>'}</span><input name="api_key" type="password" placeholder="${info.has_key ? '••••••••' : 'sk-…'}"></label>
    `, `<button type="button" class="small" data-action="close-modal">Cancel</button><button type="button" class="primary small" data-action="save-voice">Save</button>`);
  } else if (a === 'save-voice') {
    const f = $('#modal');
    await api('save_voice_config', {
      enabled: Boolean(f.querySelector('[name="enabled"]')?.checked),
      agent: f.querySelector('[name="agent"]')?.value || '',
      base_url: f.querySelector('[name="base_url"]')?.value || '',
      model: f.querySelector('[name="model"]')?.value || '',
      language: f.querySelector('[name="language"]')?.value || '',
      api_key: f.querySelector('[name="api_key"]')?.value || '',
    });
    f.close();
    toast('Saved Voice Dictation API settings.');
    await refresh(true, true);
  } else if (a === 'probe-models') {
    state.agentStatuses = await api('agents_status');
    toast('Model status updated.');
    render(true);
  } else if (a === 'connect-preset') {
    const p = PRESETS.find(x => x.name === d.preset);
    if (!p) return;
    const fromOnboard = d.fromOnboard === '1';
    const cfg = structuredClone(state.config);
    cfg.accounts = cfg.accounts || {};
    cfg.agents = cfg.agents || {};
    if (!cfg.accounts[p.account]) cfg.accounts[p.account] = { windows: ['5h', '7d'], reserve: 0, guess: { '5h': 200000000, '7d': 2000000000 } };
    cfg.agents[p.name] = { adapter: p.adapter, accounts: [p.account], enabled: true };
    await api('write_machine_config', cfg);
    state.config = cfg;
    await refresh(true, true);
    state.agentStatuses = await api('agents_status').catch(() => state.agentStatuses || {});
    const st = state.agentStatuses?.[p.name];
    const installCmds = {
      claude: 'npm install -g @anthropic-ai/claude-code',
      codex: 'npm install -g @openai/codex',
      gemini: 'npm install -g @google/gemini-cli',
      antigravity: 'Install Antigravity or symlink agy into ~/.local/bin/agy',
    };
    const loginCmds = {
      claude: 'claude',
      codex: 'codex login',
      gemini: 'gemini',
      antigravity: 'agy login',
    };
    if (fromOnboard) {
      let noticeHtml = '';
      if (st && !st.installed) {
        const cmd = installCmds[p.name] || '';
        noticeHtml = `<div class="ep-status-banner is-warn">Added <strong>${esc(p.label)}</strong>, but the CLI binary wasn’t found on PATH.${cmd ? ` Install: <code>${esc(cmd)}</code>` : ''}</div>`;
      } else if (st && !st.signed_in) {
        const cmd = loginCmds[p.name] || p.name;
        noticeHtml = `<div class="ep-status-banner is-warn">Added <strong>${esc(p.label)}</strong>, but sign-in is required. Run <code>${esc(cmd)}</code> in Terminal.</div>`;
      } else {
        toast(`Connected ${p.label}.`);
      }
      showOnboardingModal(1);
      if (noticeHtml && $('#onboard-cli-status')) {
        $('#onboard-cli-status').innerHTML = noticeHtml;
      }
      return;
    }
    if (st && !st.installed) {
      const cmd = installCmds[p.name] || '';
      showModal(`${p.label} CLI not found`, `
        <p class="quiet" style="font-size:12.5px;line-height:1.65;margin-bottom:12px">Added <strong>${esc(p.label)}</strong>, but the CLI binary isn't installed on this Mac (or not on your <code>PATH</code>).</p>
        ${cmd ? `<pre class="panel pad mono" style="font-size:11.5px;margin-bottom:14px;overflow-x:auto">${esc(cmd)}</pre>` : ''}
        <p class="muted" style="font-size:11.5px">Install it, then click <strong>Check status</strong> — or remove the preset below.</p>
      `, `<button type="button" class="small danger" data-action="remove-agent" data-name="${esc(p.name)}" data-close-modal="1">Remove preset</button>${cmd ? `<button type="button" class="small subtle" data-action="copy-text" data-copy="${esc(cmd)}">Copy install command</button>` : ''}<button type="button" class="primary small" data-action="close-modal">Keep anyway</button>`);
    } else if (st && !st.signed_in) {
      const cmd = loginCmds[p.name] || p.name;
      showModal(`Sign in to ${p.label}`, `
        <p class="quiet" style="font-size:12.5px;line-height:1.65;margin-bottom:12px"><strong>${esc(p.label)}</strong> is installed, but you need to sign in before Holt can use it or read real usage.</p>
        <pre class="panel pad mono" style="font-size:11.5px;margin-bottom:14px;overflow-x:auto">${esc(cmd)}</pre>
      `, `<button type="button" class="small subtle" data-action="copy-text" data-copy="${esc(cmd)}">Copy login command</button><button type="button" class="primary small" data-action="close-modal">Done</button>`);
    } else {
      toast(`Connected ${p.label}.`);
    }
    render(true);
  } else if (a === 'remove-custom') {
    await api('remove_custom_model', { name: d.name });
    toast(`Removed ${d.name}.`);
    await refresh(true, true);
  } else if (a === 'remove-agent') {
    const cfg = structuredClone(state.config);
    const removedAccounts = new Set(cfg.agents?.[d.name]?.accounts || []);
    delete cfg.agents?.[d.name];
    // Prune any orphaned pacing account no longer referenced by any remaining agent.
    const stillUsed = new Set(
      Object.values(cfg.agents || {}).flatMap(ag => ag?.accounts || [])
    );
    for (const acc of removedAccounts) {
      if (!stillUsed.has(acc) && cfg.accounts?.[acc]) {
        delete cfg.accounts[acc];
      }
    }
    await api('write_machine_config', cfg);
    if (d.closeModal) $('#modal')?.close();
    toast(`Removed ${d.name}.`);
    await refresh();
  } else if (a === 'unlock-all-limits') {
    const cfg = structuredClone(state.config);
    cfg.limits = cfg.limits || {};
    cfg.limits.max_parallel_runs = Math.max(8, Number(cfg.limits.max_parallel_runs || 8));
    cfg.limits.run_max_tokens = 0;
    cfg.limits.run_timeout_seconds = Math.max(3600, Number(cfg.limits.run_timeout_seconds || 3600));
    cfg.limits.verify_tries = Math.max(4, Number(cfg.limits.verify_tries || 4));
    for (const [, acc] of Object.entries(cfg.accounts || {})) {
      acc.reserve = 0;
      acc.monthly_cap_usd = null;
      acc.guess = acc.guess || {};
      for (const w of (acc.windows || ['1d'])) {
        acc.guess[w] = 1_000_000_000_000;
      }
    }
    await api('write_machine_config', cfg);
    toast('All artificial token caps & reserves unlocked.');
    await refresh();
  } else if (a === 'configure-model') {
    openModelSettingsModal(d.name);
  } else if (a === 'settings') {
    const maxW = state.config?.limits?.max_parallel_runs || 8;
    const maxTok = state.config?.limits?.run_max_tokens ?? 0;
    const timeoutS = state.config?.limits?.run_timeout_seconds ?? 3600;
    const tries = state.config?.limits?.verify_tries ?? 4;
    const autoEsc = state.config?.limits?.auto_escalate !== false;
    const overnightHeal = Boolean(state.config?.limits?.overnight_auto_heal);
    const overnightWaves = Number(state.config?.limits?.overnight_max_waves ?? 0);
    const askFrontierMax = state.config?.limits?.ask_frontier_max_calls ?? 1;
    const askFrontierCli = state.config?.limits?.ask_frontier_agent || 'auto';
    showModal('Workspace limits & settings', `
      <div class="setting-row"><div><strong>Maximum parallel workers</strong><small>Simultaneous runs across your machine (1–32).</small></div><select id="modal-max-workers">${[1, 2, 4, 8, 16, 32].map(n => `<option value="${n}" ${maxW === n ? 'selected' : ''}>${n}</option>`).join('')}</select></div>
      <div class="setting-row"><div><strong>Per-run token cap</strong><small>Safety limit per worker run (0 = unlimited).</small></div><select id="modal-max-tokens">${[[0, 'No cap (default)'], [1000000, '1M'], [5000000, '5M'], [15000000, '15M'], [50000000, '50M']].map(([v, l]) => `<option value="${v}" ${maxTok === v ? 'selected' : ''}>${l}</option>`).join('')}</select></div>
      <div class="setting-row"><div><strong>Per-run timeout</strong><small>Max wall time before stopping a stuck worker.</small></div><select id="modal-run-timeout">${[[900, '15 min'], [1800, '30 min'], [3600, '1 hour (default)'], [7200, '2 hours'], [14400, '4 hours']].map(([v, l]) => `<option value="${v}" ${timeoutS === v ? 'selected' : ''}>${l}</option>`).join('')}</select></div>
      <div class="setting-row"><div><strong>Auto-retry attempts</strong><small>Retries on test/check failure before asking you.</small></div><select id="modal-verify-tries">${[1, 2, 3, 4, 6, 8].map(n => `<option value="${n}" ${tries === n ? 'selected' : ''}>${n}</option>`).join('')}</select></div>
      <div class="setting-row"><div><strong>Auto-escalate on failure</strong><small>Escalate a failed build step to the Plan route once before pausing for you.</small></div><select id="modal-auto-escalate"><option value="true" ${autoEsc ? 'selected' : ''}>On (recommended)</option><option value="false" ${!autoEsc ? 'selected' : ''}>Off (stay on chosen model)</option></select></div>
      <div class="setting-row"><div><strong>Overnight Auto-Heal</strong><small>Auto-retry API &amp; subscription failures, auto-diagnose stuck runs, and auto-start escalated/evolve passes overnight.</small></div><select id="modal-overnight-heal"><option value="false" ${!overnightHeal ? 'selected' : ''}>Off</option><option value="true" ${overnightHeal ? 'selected' : ''}>On (unattended)</option></select></div>
      <div class="setting-row"><div><strong>Overnight auto-continue waves</strong><small>Bounded auto-proposed waves per day after each phase evolves.</small></div><select id="modal-overnight-waves">${[[0, 'Off (finish current wave)'], [1, '+1 wave'], [2, '+2 waves'], [3, '+3 waves']].map(([v, l]) => `<option value="${v}" ${overnightWaves === v ? 'selected' : ''}>${l}</option>`).join('')}</select></div>
      <div class="setting-row"><div><strong>Ask Frontier calls per build</strong><small>Limit how many times API builders can consult a CLI model mid-build (never runs on read-only stages).</small></div><select id="modal-ask-frontier-max">${[[0, 'Off (0)'], [1, '1 per build (default)'], [2, '2 per build'], [3, '3 per build']].map(([v, l]) => `<option value="${v}" ${askFrontierMax === v ? 'selected' : ''}>${l}</option>`).join('')}</select></div>
      <div class="setting-row"><div><strong>Ask Frontier preferred CLI</strong><small>Which CLI model Ask Frontier tries first.</small></div><select id="modal-ask-frontier-cli">${[['auto', 'Auto (agy → codex → claude)'], ['agy', 'Antigravity (agy)'], ['codex', 'Codex CLI'], ['claude', 'Claude Code']].map(([v, l]) => `<option value="${v}" ${askFrontierCli === v ? 'selected' : ''}>${l}</option>`).join('')}</select></div>
      <div class="setting-row"><div><strong>Autonomy mode</strong><small>Split keeps brain stages on owner clicks; Full allows API-only automation.</small></div><select id="modal-autonomy">${[['split', 'Split (recommended)'], ['full', 'Full (API accounts)']].map(([v, l]) => `<option value="${v}" ${(state.config?.autonomy || 'split') === v ? 'selected' : ''}>${l}</option>`).join('')}</select></div>
    `, `<button type="button" class="small subtle" data-action="unlock-all-limits">Unlock all limits</button><button type="button" class="primary small" data-action="close-modal">Done</button>`);
  } else if (a === 'help') {
    showModal('A factory you can actually follow', `
      <p class="quiet" style="font-size:12px;line-height:1.85;margin-bottom:18px">Your direction is the lasting system brief. A capable planner turns approved ideas into <10-minute micro-steps, cheap workhorses build them in isolated worktrees, local checks verify them, and focused review + instant preview let you ship fast.</p>
      <div class="onboard-grid">
        <div>${icon('direction')}<strong>1. Set direction</strong><p>Explain what you are building and what matters most.</p></div>
        <div>${icon('workflow')}<strong>2. Delegate fast</strong><p>Smart planner picks the workflow; cheap workers build in parallel.</p></div>
        <div>${icon('external')}<strong>3. Preview & ship</strong><p>Try the branch locally, tweak in one line, or merge cleanly.</p></div>
      </div>
      <p class="muted mono" style="margin-top:16px">Shortcuts: ⌘1–9 switch views · ⌘⇧P live preview · ⌘K command palette · ⌘N new idea · ⌘⇧M dictate</p>
    `, `<button type="button" class="subtle small" data-action="open-onboarding">Open 3-Step Setup</button><button type="button" class="primary small" data-action="close-modal">Got it</button>`);
  }
}

document.addEventListener('toggle', e => {
  const el = e.target;
  if (!el || el.tagName !== 'DETAILS') return;
  if (!state.openDetails) state.openDetails = new Map();
  const k = el.dataset?.detailsKey || el.querySelector?.('summary')?.textContent?.trim().slice(0, 60) || '';
  if (k) state.openDetails.set(`${state.view}:${k}`, Boolean(el.open));
}, true);

document.addEventListener('click', e => {
  const el = e.target.closest('button,[data-feature],[data-select-project],[data-action]');
  if (!el) return;
  if (el.closest?.('summary')) {
    e.preventDefault();
    e.stopPropagation();
  }
  handleAction(el).catch(err => showError(err));
});

document.addEventListener('change', async e => {
  const t = e.target;
  try {
    if (t.dataset.kickoffNeed && t.name === 'feat') {
    const kd = state.kickoffDrafts[Number(t.dataset.kickoffNeed)];
    if (kd) {
      if (t.checked) kd.checked.add(t.value);
      else kd.checked.delete(t.value);
    }
    return;
  }
  if (t.id === 'copilot-model-select') {
    state.copilotModel = t.value;
    try { localStorage.setItem('holt.copilotModel', t.value); } catch {}
    render(true);
    return;
  }
  if (t.id === 'usage-provider') { state.usageAccount = t.value; render(true); return; }
    if (t.dataset.stageRole) {
      if (!state.project) {
        toast('Create or open a project first to assign stage routes.');
        return;
      }
      await api('set_project_route', { project: state.project, stage: t.dataset.stageRole, workers: [t.value] });
      toast(`${t.dataset.stageRole} route updated to ${t.value}.`);
      await refresh();
      return;
    }
    if (t.dataset.wfSelect) {
      await api('set_project_workflow', { project: state.project, [t.dataset.wfSelect]: Number(t.value) });
      toast('Review time budget updated.');
      await refresh();
      return;
    }
    if (t.dataset.wfStrSelect) {
      await api('set_project_workflow', { project: state.project, [t.dataset.wfStrSelect]: t.value });
      toast('Review & merge mode saved.');
      await refresh();
      return;
    }
    if (t.id === 'max-workers-select' || t.id === 'modal-max-workers') {
      const cfg = structuredClone(state.config);
      cfg.limits = cfg.limits || {};
      cfg.limits.max_parallel_runs = Number(t.value);
      await api('write_machine_config', cfg);
      toast(`Max parallel workers set to ${t.value}.`);
      await refresh();
      return;
    }
    if (t.id === 'modal-ask-frontier-max') {
      const cfg = structuredClone(state.config);
      cfg.limits = cfg.limits || {};
      cfg.limits.ask_frontier_max_calls = Number(t.value);
      await api('write_machine_config', cfg);
      toast(cfg.limits.ask_frontier_max_calls === 0 ? 'Ask Frontier disabled.' : `Ask Frontier capped at ${cfg.limits.ask_frontier_max_calls} call(s) per build.`);
      await refresh();
      return;
    }
    if (t.id === 'modal-ask-frontier-cli') {
      const cfg = structuredClone(state.config);
      cfg.limits = cfg.limits || {};
      cfg.limits.ask_frontier_agent = t.value === 'auto' ? null : t.value;
      await api('write_machine_config', cfg);
      toast(`Ask Frontier preferred CLI set to ${t.value}.`);
      await refresh();
      return;
    }
    if (t.id === 'modal-auto-escalate') {
      const cfg = structuredClone(state.config);
      cfg.limits = cfg.limits || {};
      cfg.limits.auto_escalate = t.value === 'true';
      await api('write_machine_config', cfg);
      toast(cfg.limits.auto_escalate ? 'Auto-escalation enabled.' : 'Auto-escalation disabled — runs stay on your chosen model.');
      await refresh();
      return;
    }
    if (t.id === 'modal-overnight-heal') {
      const cfg = structuredClone(state.config);
      cfg.limits = cfg.limits || {};
      cfg.limits.overnight_auto_heal = t.value === 'true';
      await api('write_machine_config', cfg);
      toast(cfg.limits.overnight_auto_heal ? 'Overnight Auto-Heal enabled.' : 'Overnight Auto-Heal disabled.');
      await refresh();
      return;
    }
    if (t.id === 'modal-overnight-waves') {
      const cfg = structuredClone(state.config);
      cfg.limits = cfg.limits || {};
      cfg.limits.overnight_max_waves = Number(t.value);
      if (cfg.limits.overnight_max_waves > 0) cfg.limits.overnight_auto_heal = true;
      await api('write_machine_config', cfg);
      toast(cfg.limits.overnight_max_waves ? `Overnight auto-continue set to +${cfg.limits.overnight_max_waves} wave(s).` : 'Overnight auto-continue disabled.');
      await refresh();
      return;
    }
    if (t.id === 'modal-max-tokens') {
      const cfg = structuredClone(state.config);
      cfg.limits = cfg.limits || {};
      cfg.limits.run_max_tokens = Number(t.value);
      await api('write_machine_config', cfg);
      toast(`Per-run token cap updated.`);
      await refresh();
      return;
    }
    if (t.id === 'modal-run-timeout') {
      const cfg = structuredClone(state.config);
      cfg.limits = cfg.limits || {};
      cfg.limits.run_timeout_seconds = Number(t.value);
      await api('write_machine_config', cfg);
      toast(`Per-run timeout updated.`);
      await refresh();
      return;
    }
    if (t.id === 'modal-verify-tries') {
      const cfg = structuredClone(state.config);
      cfg.limits = cfg.limits || {};
      cfg.limits.verify_tries = Number(t.value);
      await api('write_machine_config', cfg);
      toast(`Auto-retry attempts set to ${t.value}.`);
      await refresh();
      return;
    }
    if (t.dataset.accountBudget) {
      const cfg = structuredClone(state.config);
      const acc = cfg.accounts?.[t.dataset.accountBudget];
      if (acc) {
        const val = Number(t.value);
        acc.guess = acc.guess || {};
        for (const w of (acc.windows || ['5h', '7d'])) {
          acc.guess[w] = w === '7d' && val < 1_000_000_000_000 ? val * 10 : val;
        }
        await api('write_machine_config', cfg);
        toast(`Updated token budget for ${t.dataset.accountBudget}.`);
        await refresh();
      }
      return;
    }
    if (t.id === 'modal-autonomy' || t.id === 'wf-autonomy-select') {
      const cfg = structuredClone(state.config);
      cfg.autonomy = t.value;
      await api('write_machine_config', cfg);
      toast(`Autonomy mode set to ${t.value}.`);
      await refresh();
      return;
    }
    if (t.dataset.accountReserve) {
      const cfg = structuredClone(state.config);
      if (cfg.accounts?.[t.dataset.accountReserve]) {
        cfg.accounts[t.dataset.accountReserve].reserve = Number(t.value);
        await api('write_machine_config', cfg);
        toast(`Reserve updated for ${t.dataset.accountReserve}.`);
        await refresh();
      }
    }
  } catch (err) {
    const b = form.querySelector('button[type=submit]');
    if (b) b.disabled = false;
    showError(err);
  }
});

document.addEventListener('input', e => {
  if (e.target.dataset?.kickoffNeed) {
    const kd = state.kickoffDrafts[Number(e.target.dataset.kickoffNeed)];
    if (kd) {
      if (e.target.name === 'ui_note') kd.ui_note = e.target.value;
      if (e.target.name === 'extra_note') kd.extra_note = e.target.value;
    }
  }
  if (e.target.id === 'composer-text') state.composerDraft = e.target.value;
  if (e.target.id === 'copilot-text') state.copilotDraft = e.target.value;
  if (e.target.id === 'cmd-palette-input') {
    state.cmdPaletteQuery = e.target.value;
    updatePaletteResults();
    return;
  }
  if (e.target.id === 'direction-text') state.directionDraft = e.target.value;
  if (e.target.id === 'memory-text') state.memoryDraft = e.target.value;
  if (e.target.id === 'global-memory-text') state.globalMemoryDraft = e.target.value;
  if (e.target.id === 'term-cmd-input') state.termDraft = e.target.value;
  if (e.target.id === 'workflow-prompt-text') state.workflowDraft = e.target.value;
  if (e.target.id === 'review-note-input') state.reviewNote = e.target.value;
});

document.addEventListener('submit', async e => {
  const form = e.target;
  if (!['copilot-composer', 'composer', 'terminal-form', 'kickoff-approve-form', 'redo-kickoff-form', 'line-comment-form', 'skill-form', 'idea-form', 'direction-form', 'memory-form', 'global-memory-form', 'workflow-prompt-form', 'provider-form', 'model-settings-form', 'add-project-form', 'new-app-form', 'dev-workflow-form'].includes(form.id)) return;
  e.preventDefault();
  const data = Object.fromEntries(new FormData(form));
  try {
    if (form.id === 'copilot-composer') {
      const ta = $('#copilot-text');
      const msg = String(ta?.value ?? data.message ?? '').trim();
      if (!msg) return;
      const sendBtn = form.querySelector('button[type=submit]');
      if (sendBtn) { sendBtn.disabled = true; sendBtn.textContent = 'Sending…'; }
      try {
        if (state.copilotMode === 'quick') {
          const attNote = state.copilotAttachments.length
            ? `\n\nAttached reference screenshots:\n${state.copilotAttachments.map(a => `- ${a.path}`).join('\n')}`
            : '';
          const res = await api('quick_task', { project: state.project, prompt: msg + attNote, fast_lane: true });
          if (res?.id) state.selected = res.id;
          state.copilotDraft = '';
          state.copilotAttachments = [];
          if (ta) { ta.value = ''; ta.blur(); }
          toast(`Fast-lane Quick Edit ${res?.id || ''} dispatched (quick checks + auto-merge).`);
          await refresh(true, true);
        } else {
          const attachments = state.copilotAttachments.map(a => a.path);
          await api('copilot_ask', { project: state.project, question: msg, agent: state.copilotModel, attachments });
          state.copilotDraft = '';
          state.copilotAttachments = [];
          if (ta) { ta.value = ''; ta.blur(); }
          toast('Project Copilot is on it.');
          await refresh(true, true);
        }
      } finally {
        if (sendBtn) sendBtn.disabled = false;
      }
      return;
    }
    if (form.id === 'composer') {
      const ta = $('#composer-text');
      const rawMsg = String(ta?.value ?? data.message ?? '').trim();
      const cur = selectedItem();
      if (!rawMsg) return;
      const attNote = state.composerAttachments.length
        ? `\n\nAttached reference screenshots:\n${state.composerAttachments.map(a => `- ${a.path}`).join('\n')}`
        : '';
      const msg = rawMsg + attNote;
      const sendBtn = form.querySelector('button[type=submit]');
      if (sendBtn) { sendBtn.disabled = true; sendBtn.textContent = 'Sending…'; }
      try {
        if (state.composerMode === 'quick') {
          const res = await api('quick_task', { project: state.project, prompt: msg });
          if (res?.id) state.selected = res.id;
          toast(`Quick task ${res?.id || ''} dispatched directly to builder.`);
        } else if (state.composerMode === 'revamp') {
          await api('revamp_project', { project: state.project, note: msg });
          toast('Revamp started! Direction updated, blueprint & revamp wave are generating now.');
        } else if (state.composerMode === 'tweak') {
          if (!cur) { toast('Select a feature first to send feedback.'); return; }
          const liveBuild = projectRuns().find(r => r.item === cur.id && r.stage === 'build' && ['starting', 'running', 'checking'].includes(r.status));
          if (liveBuild) {
            await api('steer_run', { project: state.project, id: cur.id, note: msg });
            toast(`Steered live build #${liveBuild.id} on ${cur.id}.`);
          } else {
            await api('tweak_item', { project: state.project, id: cur.id, note: msg });
            toast(`Started ${cur.id} v${itemVersion(cur) + 1} with your feedback.`);
          }
        } else {
          if (!cur) { toast('Select a feature first to ask Holt.'); return; }
          await api('ask', { project: state.project, target: `item:${cur.id}`, question: msg });
          toast(`Asked Holt about ${cur.id}.`);
        }
        state.composerDraft = '';
        state.composerAttachments = [];
        if (ta) { ta.value = ''; ta.blur(); }
        await refresh(true, true);
      } finally {
        if (sendBtn) sendBtn.disabled = false;
      }
    } else if (form.id === 'redo-kickoff-form') {
      const needId = Number(form.dataset.need);
      await api('redo_kickoff', {
        project: state.project,
        need_id: needId,
        model: String(data.model || '').trim(),
        feedback: String(data.feedback || '').trim(),
      });
      delete state.kickoffDrafts[needId];
      $('#modal')?.close();
      toast('Redoing Kickoff proposal…');
      await refresh(true, true);
    } else if (form.id === 'line-comment-form') {
      const note = String(data.note || '').trim();
      if (note) {
        await api('comment_line', {
          project: state.project,
          id: form.dataset.id,
          file: form.dataset.file,
          line: Number(form.dataset.line),
          note,
        });
        $('#modal')?.close();
        toast(`Dispatched line comment on ${form.dataset.file}:${form.dataset.line}.`);
        await refresh(true, true);
      }
    } else if (form.id === 'skill-form') {
      await api('save_skill', { name: String(data.name || '').trim(), content: String(data.content || '') });
      $('#modal')?.close();
      toast(`Saved skill ${String(data.name || '').trim()}.md.`);
      await refresh(true, true);
    } else if (form.id === 'idea-form') {
      const created = await api('new_item', { project: state.project, title: String(data.title).trim(), kind: 'idea', body: String(data.body || '') });
      $('#modal')?.close();
      state.selected = created?.id || '';
      state.view = 'factory';
      state.tab = 'live';
      toast(`Added idea ${created?.id || ''}.`);
      await refresh();
    } else if (form.id === 'direction-form') {
      const text = $('#direction-text')?.value || '';
      await api('write_direction', { project: state.project, text });
      state.directionDraft = null;
      toast('Direction saved to .factory/direction.md.');
      await refresh();
    } else if (form.id === 'terminal-form') {
      const cmd = String($('#term-cmd-input')?.value ?? data.command ?? '').trim();
      if (!cmd) return;
      const bg = form.querySelector('input[name=background]')?.checked === true;
      const res = await api('terminal_run', { project: state.project, command: cmd, background: bg, label: cmd.slice(0, 28) });
      state.termDraft = '';
      state.termProcId = res?.id || null;
      state.termOpen = true;
      if ($('#term-cmd-input')) $('#term-cmd-input').value = '';
      toast(bg ? `Started background process: ${cmd}` : `Running: ${cmd}`);
      await refresh(true, true);
    } else if (form.id === 'memory-form') {
      const text = $('#memory-text')?.value ?? '';
      await api('write_project_memory', { project: state.project, text });
      state.memoryDraft = null;
      toast('Project memory saved to .factory/memory.md.');
      await refresh(true, true);
    } else if (form.id === 'global-memory-form') {
      const text = $('#global-memory-text')?.value ?? '';
      await api('write_global_memory', { text });
      state.globalMemoryDraft = null;
      toast('Global user memory saved to ~/.holt/memory.md.');
      await refresh(true, true);
    } else if (form.id === 'workflow-prompt-form') {
      const text = $('#workflow-prompt-text')?.value || '';
      await api('write_workflow_prompt', { project: state.project, text });
      state.workflowDraft = null;
      toast('Workflow prompt saved to .factory/workflow.md.');
      await refresh();
    } else if (form.id === 'provider-form') {
      const visionVal = String(data.vision || 'auto');
      const hiddenSet = new Set(endpointDiscoveryState?.hidden || []);
      const enabledModels = endpointDiscoveryState?.models
        ? endpointDiscoveryState.models.filter(m => !hiddenSet.has(m))
        : [];
      const hiddenModels = endpointDiscoveryState?.hidden || [];
      await api('add_custom_model', {
        name: String(data.name).trim(),
        base_url: String(data.base_url).trim(),
        model: String(data.model || '').trim(),
        enabled_models: enabledModels,
        hidden_models: hiddenModels,
        api_key: String(data.api_key || ''),
        vision: visionVal === 'auto' ? null : visionVal === 'true',
        reasoning_effort: String(data.reasoning_effort || 'auto'),
        context_window: data.context_window ? Number(data.context_window) : null,
        max_output_tokens: data.max_output_tokens ? Number(data.max_output_tokens) : null,
        price_input: data.price_input ? Number(data.price_input) : null,
        price_cached_input: data.price_cached_input ? Number(data.price_cached_input) : null,
        price_output: data.price_output ? Number(data.price_output) : null,
        route: data.route,
        route_stage: data.route,
        route_project: Boolean(state.project && data.route && data.route !== '0'),
        project: state.project || null,
      });
      endpointDiscoveryState = null;
      $('#modal')?.close();
      toast(enabledModels.length ? `Connected ${data.name} with ${enabledModels.length} model(s) available.` : `Connected ${data.name}.`);
      await refresh();
    } else if (form.id === 'model-settings-form') {
      const mname = form.dataset.modelName;
      const isCustom = form.dataset.isCustom === '1';
      const overrideModel = (form.dataset.overrideModel || '').trim();
      const visionVal = String(data.vision || 'auto');
      const payload = {
        name: mname,
        vision: visionVal === 'auto' ? null : visionVal === 'true',
        reasoning_effort: String(data.reasoning_effort || 'auto'),
        context_window: data.context_window ? Number(data.context_window) : 0,
        max_output_tokens: data.max_output_tokens ? Number(data.max_output_tokens) : 0,
        max_turns: data.max_turns ? Number(data.max_turns) : 0,
        hide_from_stages: Boolean(form.querySelector('input[name="hide_from_stages"]')?.checked),
      };
      if (overrideModel) {
        payload.model_id = overrideModel;
      } else if (isCustom) {
        const newName = String(data.new_name || '').trim();
        if (newName && newName !== mname) payload.new_name = newName;
        const baseUrl = String(data.base_url || '').trim();
        if (baseUrl) payload.base_url = baseUrl;
        const modelId = String(data.model || '').trim();
        if (modelId) payload.model = modelId;
        const apiKey = String(data.api_key || '').trim();
        if (apiKey) payload.api_key = apiKey;
        if (data.price_input !== undefined || data.price_output !== undefined || data.price_cached_input !== undefined) {
          payload.price_input = data.price_input !== '' ? Number(data.price_input) : null;
          payload.price_cached_input = data.price_cached_input !== '' ? Number(data.price_cached_input) : null;
          payload.price_output = data.price_output !== '' ? Number(data.price_output) : null;
        }
      } else if (data.cli_models !== undefined) {
        payload.models = String(data.cli_models || '')
          .split(',')
          .map(s => s.trim())
          .filter(Boolean);
      }
      await api('update_connection', payload);
      $('#modal')?.close();
      toast(overrideModel ? `Saved custom override for ${overrideModel}.` : `Saved settings for ${payload.new_name || mname}.`);
      await refresh();
    } else if (form.id === 'kickoff-approve-form') {
      const needId = Number(form.dataset.need);
      const kd = state.kickoffDrafts[needId];
      const selected = kd ? Array.from(kd.checked) : Array.from(form.querySelectorAll('input[name=feat]:checked')).map(el => el.value);
      const uiNote = String(kd?.ui_note ?? form.querySelector('[name=ui_note]')?.value ?? '').trim();
      const extraNote = String(kd?.extra_note ?? form.querySelector('[name=extra_note]')?.value ?? '').trim();
      const btn = form.querySelector('button[type=submit]');
      if (btn) { btn.disabled = true; btn.textContent = 'Generating Blueprint & UI Spec…'; }
      const kp = state.kickoffPreviews[needId];
      const approvedDesign = (kp && kp.selectedIdx != null && kp.options?.[kp.selectedIdx]) ? kp.options[kp.selectedIdx] : null;
      await api('approve_kickoff', {
        project: state.project,
        need_id: needId,
        selected_features: selected,
        ui_note: uiNote,
        extra_note: extraNote,
        ...(approvedDesign ? { approved_design: approvedDesign } : {}),
      });
      delete state.kickoffDrafts[needId];
      delete state.kickoffPreviews[needId];
      state.view = 'runs';
      toast(`Kickoff approved (${selected.length} features)! Generating detailed Blueprint + UI Spec and building Phase 1.`);
      await refresh(true, true);
    } else if (form.id === 'new-app-form') {
      const btn = form.querySelector('button[type=submit]');
      if (btn) { btn.disabled = true; btn.textContent = 'Creating app & starting planner…'; }
      const rawName = String(data.name || '').trim();
      const slug = rawName.toLowerCase().replace(/[^a-z0-9_-]+/g, '-').replace(/^-+|-+$/g, '') || 'new-app';
      const interactive = form.querySelector('[name=interactive]')?.checked !== false;
      const res = await api('bootstrap_new_project', {
        name: slug,
        path: String(data.path || '').trim() || `~/Documents/${slug}`,
        kickoff_model: String(data.kickoff_model || '').trim(),
        ui_build_model: String(data.ui_build_model || '').trim(),
        build_model: String(data.build_model || '').trim(),
        pitch: String(data.pitch).trim(),
        stack: String(data.stack || '').trim(),
        ui_style: String(data.ui_style || '').trim(),
        must_haves: String(data.must_haves || '').trim(),
        constraints: String(data.constraints || '').trim(),
        interactive,
      });
      $('#modal')?.close();
      state.project = res?.name || slug;
      resetProjectScopedState();
      state.view = interactive ? 'next' : 'runs';
      toast(interactive
        ? `Created ${state.project}! Architect is designing your Kickoff proposal in Next.`
        : `Created ${state.project}! Architect is designing the blueprint, UI spec & roadmap.`);
      await refresh(true, true);
    } else if (form.id === 'add-project-form') {
      const analyze = Boolean(form.querySelector('[name=analyze]')?.checked);
      const res = await api('add_project', {
        path: String(data.path).trim(),
        name: String(data.name || '').trim() || undefined,
        kickoff_model: String(data.kickoff_model || '').trim() || undefined,
        build_model: String(data.build_model || '').trim() || undefined,
        analyze,
      });
      $('#modal')?.close();
      if (res?.name) state.project = res.name;
      resetProjectScopedState();
      toast(analyze ? `Added ${res?.name || 'project'} — planner is analyzing the codebase for next features.` : 'Project added.');
      await refresh(true, true);
    } else if (form.id === 'safety-form') {
      await api('save_safety_config', {
        block_destructive_commands: Boolean(form.querySelector('[name=block_destructive_commands]')?.checked),
        sandbox_workers: Boolean(form.querySelector('[name=sandbox_workers]')?.checked),
        extra_blocked_patterns: String(data.extra_blocked_patterns || ''),
      });
      $('#modal')?.close();
      toast('Safety & guardrail settings saved.');
      await refresh(true, true);
    } else if (form.id === 'budget-form') {
      await api('save_budget_limits', {
        daily_spend_cap_usd: data.daily_spend_cap_usd !== '' ? Number(data.daily_spend_cap_usd) : null,
        circuit_breaker_failures: data.circuit_breaker_failures !== '' ? Number(data.circuit_breaker_failures) : 3,
      });
      $('#modal')?.close();
      toast('Budget & circuit breaker settings saved.');
      await refresh(true, true);
    } else if (form.id === 'notifications-form') {
      await api('save_notifications_config', {
        enabled: Boolean(form.querySelector('[name=enabled]')?.checked),
        on_phase_complete: Boolean(form.querySelector('[name=on_phase_complete]')?.checked),
        on_needs_you: Boolean(form.querySelector('[name=on_needs_you]')?.checked),
        on_stalled: Boolean(form.querySelector('[name=on_stalled]')?.checked),
        on_failed: Boolean(form.querySelector('[name=on_failed]')?.checked),
        on_merged: Boolean(form.querySelector('[name=on_merged]')?.checked),
        quiet_start_hour: data.quiet_start_hour !== '' ? Number(data.quiet_start_hour) : null,
        quiet_end_hour: data.quiet_end_hour !== '' ? Number(data.quiet_end_hour) : null,
      });
      $('#modal')?.close();
      toast('Notification settings saved.');
      await refresh(true, true);
    } else if (form.id === 'dev-workflow-form') {
      await api('set_project_workflow', {
        project: state.project,
        profile: data.profile,
        preview_command: data.preview_command,
        preview_url: data.preview_url,
        git_merge: data.git_merge,
        review_failure_policy: data.review_failure_policy,
      });
      toast('Developer workflow settings saved to .factory/config.yaml.');
      await refresh();
    }
  } catch (err) {
    const b = form.querySelector('button[type=submit]');
    if (b) b.disabled = false;
    showError(err);
  }
});

// Fallback light-dismiss for <dialog closedby="any"> on runtimes without native closedBy support.
const modalEl = $('#modal');
modalEl?.addEventListener('close', stopLiveFeed);
modalEl?.addEventListener('cancel', e => {
  if (activeHsClose) {
    e.preventDefault();
    activeHsClose();
  }
});
if (modalEl && !('closedBy' in HTMLDialogElement.prototype)) {
  const outside = (e, d) => {
    const r = d.getBoundingClientRect();
    return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
  };
  let pressedOutside = false;
  modalEl.addEventListener('pointerdown', e => { pressedOutside = outside(e, modalEl); });
  modalEl.addEventListener('pointerup', e => {
    if (modalEl.dataset?.lockBackdrop === '1') return;
    if (pressedOutside && outside(e, modalEl)) modalEl.close();
  });
}

window.addEventListener('keydown', e => {
  if ((e.metaKey || e.ctrlKey) && e.key === 'Enter' && document.activeElement?.closest('#composer')) {
    e.preventDefault();
    $('#composer')?.requestSubmit();
    return;
  }
  if ((e.metaKey || e.ctrlKey) && e.shiftKey && !e.altKey && e.key.toLowerCase() === 'p') {
    e.preventDefault();
    handleAction({ dataset: { action: 'toggle-live-preview' } });
    return;
  }
  if ((e.metaKey || e.ctrlKey) && !e.shiftKey && !e.altKey) {
    if (e.key.toLowerCase() === 'n') {
      e.preventDefault();
      handleAction({ dataset: { action: 'idea' } });
    } else if (/^[1-9]$/.test(e.key)) {
      const target = VIEW_ORDER[Number(e.key) - 1];
      if (target) { e.preventDefault(); state.view = target; render(true); }
    }
  }
});

function showOnboardingModal(step = 1) {
  if (typeof document === 'undefined' || !$('#modal')) return;
  const enabledList = enabledAgents();
  const hasModel = enabledList.length > 0;
  const hasProject = (state.projects || []).length > 0;
  const activeStep = Math.max(1, Math.min(3, Number(step) || 1));

  const stepper = `<div class="onboard-stepper" role="tablist">
    ${[
      [1, '01', 'Connect AI', hasModel],
      [2, '02', 'First Project', hasProject],
      [3, '03', 'Workspace Style', false],
    ].map(([n, num, label, done]) => `
      <button type="button" class="onboard-step-btn ${activeStep === n ? 'active' : ''} ${done ? 'is-done' : ''}" data-action="onboard-step" data-step="${n}">
        <span class="mono">${done ? '✓' : num}</span>
        <span>${label}</span>
      </button>`).join('')}
  </div>`;

  let body = '';
  let foot = '';
  if (activeStep === 1) {
    body = `
      ${hasModel
        ? `<div class="ep-status-banner is-ok" style="margin-bottom:14px">✓ ${enabledList.length} model(s) connected (${esc(enabledList.slice(0, 3).map(modelDisplayName).join(', '))}${enabledList.length > 3 ? '…' : ''}). You’re ready for Step 2, or add another provider below.</div>`
        : `<p class="quiet" style="font-size:12.5px;line-height:1.55;margin-bottom:12px">Connect any OpenAI-compatible API key (stored safely in macOS Keychain) or enable an installed coding CLI.</p>`}
      <div class="section-label">Quick-connect an API provider</div>
      <div class="provider-preset-grid" id="onboard-preset-grid">
        ${API_PRESETS.slice(0, 8).map(pr => `<button type="button" class="provider-preset-btn" data-ob-preset="${esc(pr.id)}"><strong>${esc(pr.label)}</strong><small>${esc(pr.hint)}</small></button>`).join('')}
      </div>
      <form id="onboard-api-form" class="panel pad" style="margin-bottom:14px">
        <div class="split">
          <label class="field"><span>Connection name</span><input name="name" required maxlength="64" placeholder="e.g. openrouter or deepseek"></label>
          <label class="field"><span>Base URL</span><input name="base_url" type="url" required placeholder="https://openrouter.ai/api/v1"></label>
        </div>
        <div class="flex" style="gap:8px;align-items:flex-end;flex-wrap:wrap">
          <label class="field" style="flex:1;min-width:180px;margin-bottom:0"><span>API key <span class="muted">(optional for Ollama/LM Studio)</span></span><input name="api_key" type="password" autocomplete="new-password" placeholder="sk-..."></label>
          <button type="button" class="small subtle" id="onboard-test-btn">Test &amp; detect models</button>
          <button type="submit" class="primary small">Connect &amp; save</button>
        </div>
        <div id="onboard-api-status"></div>
        <label class="field" style="margin-top:8px;margin-bottom:0"><span>Model ID <span class="muted">(optional — auto-detected from /models if left blank)</span></span><input name="model" placeholder="leave blank to auto-detect, or enter e.g. deepseek-chat"></label>
      </form>
      <div class="section-label">Or connect a local subscription CLI</div>
      <div id="onboard-cli-status" style="margin-bottom:8px"></div>
      <div class="onboard-cli-grid">
        ${PRESETS.map(pr => {
          const connected = Boolean(state.config?.agents?.[pr.name]?.enabled);
          return `<div class="panel pad between" style="padding:9px 12px;gap:8px">
            <div style="min-width:0"><strong style="font-size:12px">${esc(pr.label)}</strong><small class="muted" style="display:block;font-size:10.5px">${esc(pr.detail)}</small></div>
            ${connected ? tag('Connected', 'green') : `<button type="button" class="small subtle" data-action="connect-preset" data-preset="${esc(pr.name)}" data-from-onboard="1">Connect</button>`}
          </div>`;
        }).join('')}
      </div>
    `;
    foot = `<button type="button" class="small ghost" data-action="close-modal">Skip for now</button><button type="button" class="${hasModel ? 'primary' : 'subtle'} small" data-action="onboard-step" data-step="2">Continue to Project ${icon('arrow')}</button>`;
  } else if (activeStep === 2) {
    body = `
      ${hasProject
        ? `<div class="ep-status-banner is-ok" style="margin-bottom:14px">✓ Active project ready: <strong>${esc(state.project)}</strong>. Continue to Step 3 or add another workspace below.</div>`
        : `<p class="quiet" style="font-size:12.5px;line-height:1.55;margin-bottom:12px">Start fresh from a prompt (or starter template), or open any existing folder on your Mac.</p>`}
      <div class="section-label">Option A — Start a new app from an idea</div>
      <div class="onboard-tpl-row">
        ${STARTER_TEMPLATES.map((t, idx) => `<button type="button" class="small subtle" data-ob-tpl="${idx}">${esc(t.label)}</button>`).join('')}
      </div>
      <form id="onboard-new-app-form" class="panel pad" style="margin-bottom:14px">
        <div class="split">
          <label class="field"><span>App name</span><input name="name" required placeholder="e.g. pocket-ledger"></label>
          <label class="field"><span>Folder (optional)</span><div class="flex" style="gap:6px"><input name="path" id="ob-new-path" style="flex:1;min-width:0" placeholder="Auto: ~/Documents/<name>"><button type="button" class="small subtle" data-action="pick-folder" data-target="ob-new-path">Browse…</button></div></label>
        </div>
        <label class="field"><span>What should Holt build?</span><textarea name="pitch" rows="2" required placeholder="Describe your app in 1–2 sentences…"></textarea></label>
        <button type="submit" class="primary small">Create project &amp; start kickoff ${icon('arrow')}</button>
      </form>
      <div class="section-label">Option B — Open an existing folder or Git repo</div>
      <form id="onboard-existing-form" class="panel pad">
        <div class="flex" style="gap:8px;align-items:flex-end;flex-wrap:wrap">
          <label class="field" style="flex:1;min-width:220px;margin-bottom:0"><span>Local folder path <span class="muted">(auto-initializes Git if needed)</span></span><input name="path" id="ob-exist-path" required placeholder="/Users/you/projects/my-app"></label>
          <button type="button" class="small subtle" data-action="pick-folder" data-target="ob-exist-path">Browse…</button>
          <button type="submit" class="subtle small">Open folder</button>
        </div>
      </form>
    `;
    foot = `<button type="button" class="small ghost" data-action="onboard-step" data-step="1">← Back</button><button type="button" class="${hasProject ? 'primary' : 'subtle'} small" data-action="onboard-step" data-step="3">Choose workspace style ${icon('arrow')}</button>`;
  } else {
    body = `
      <p class="quiet" style="font-size:12.5px;line-height:1.55;margin-bottom:14px">Pick how much surface you want on day one. You can switch between <strong>Simple</strong> and <strong>Factory</strong> anytime from the bottom-left sidebar toggle.</p>
      <div class="split" style="gap:12px">
        <div class="panel pad onboard-mode-card">
          <div class="between" style="margin-bottom:8px"><strong>Simple Mode</strong>${tag('Recommended', 'green')}</div>
          <p class="muted" style="font-size:12px;line-height:1.55;margin-bottom:14px">Distraction-free Workspace, Project Copilot, Quick Edit fast lane, Embedded Live Preview, and Command Chat. Hides advanced routing and factory controls until you want them.</p>
          <button type="button" class="primary full small" data-action="onboard-finish" data-mode="simple">Launch in Simple Mode ${icon('arrow')}</button>
        </div>
        <div class="panel pad onboard-mode-card">
          <div class="between" style="margin-bottom:8px"><strong>Factory Mode</strong>${tag('Power User', 'blue')}</div>
          <p class="muted" style="font-size:12px;line-height:1.55;margin-bottom:14px">Full autonomous factory cockpit with Direction, Workflow recipes, Stage-by-Stage Model Routing, Usage Clocks, Runs timeline, and Next-Wave Research.</p>
          <button type="button" class="subtle full small" data-action="onboard-finish" data-mode="factory">Launch in Factory Mode ${icon('arrow')}</button>
        </div>
      </div>
    `;
    foot = `<button type="button" class="small ghost" data-action="onboard-step" data-step="2">← Back</button><button type="button" class="small ghost" data-action="close-modal">Close</button>`;
  }

  showModal('Welcome to Holt · Quick Setup', stepper + body, foot);
  const modalNode = $('#modal');
  modalNode?.classList?.add('modal-wide');
  if (modalNode?.dataset) modalNode.dataset.lockBackdrop = '1';
  modalNode?.setAttribute?.('closedby', 'closerequest');

  if (activeStep === 1) {
    endpointDiscoveryState = null;
    const form = $('#onboard-api-form');
    const statusBox = $('#onboard-api-status');
    const testBtn = $('#onboard-test-btn');
    $('#onboard-preset-grid')?.querySelectorAll?.('[data-ob-preset]')?.forEach(btn => {
      btn.addEventListener('click', () => {
        const pr = API_PRESETS.find(x => x.id === btn.dataset.obPreset);
        if (!pr || !form) return;
        $('#onboard-preset-grid')?.querySelectorAll?.('[data-ob-preset]')?.forEach(b => b.classList.toggle('active', b === btn));
        form.querySelector('input[name="name"]').value = pr.id;
        form.querySelector('input[name="base_url"]').value = pr.url;
        if (pr.local) {
          detectEndpointModels({ base_url: pr.url, api_key: '' }, statusBox, true, testBtn);
        } else {
          form.querySelector('input[name="api_key"]')?.focus?.();
        }
      });
    });
    testBtn?.addEventListener('click', () => {
      if (!form) return;
      const base_url = form.querySelector('input[name="base_url"]')?.value?.trim() || '';
      const api_key = form.querySelector('input[name="api_key"]')?.value?.trim() || '';
      if (!base_url) { toast('Pick a provider or enter a Base URL first.'); return; }
      detectEndpointModels({ base_url, api_key }, statusBox, true, testBtn);
    });
    form?.addEventListener('submit', async (ev) => {
      ev.preventDefault();
      const name = form.querySelector('input[name="name"]')?.value?.trim() || '';
      const base_url = form.querySelector('input[name="base_url"]')?.value?.trim() || '';
      const api_key = form.querySelector('input[name="api_key"]')?.value?.trim() || '';
      const model = form.querySelector('input[name="model"]')?.value?.trim() || '';
      if (!name || !base_url) return;
      const subBtn = form.querySelector('button[type="submit"]');
      if (subBtn) { subBtn.disabled = true; subBtn.textContent = 'Connecting…'; }
      try {
        const hiddenSet = new Set(endpointDiscoveryState?.hidden || []);
        const enabled_models = endpointDiscoveryState
          ? (endpointDiscoveryState.models || []).filter(m => !hiddenSet.has(m))
          : [];
        const hidden_models = endpointDiscoveryState ? Array.from(hiddenSet) : [];
        await api('add_custom_model', {
          name,
          base_url,
          api_key,
          model,
          enabled_models,
          hidden_models,
          route: '0',
          project: state.project || '',
        });
        await refresh(true, true);
        toast(`Connected ${name}!`);
        showOnboardingModal(2);
      } catch (e) {
        if (statusBox) statusBox.innerHTML = `<div class="ep-status-banner is-err">✗ ${esc(formatEndpointError(e))}</div>`;
      } finally {
        if (subBtn) { subBtn.disabled = false; subBtn.textContent = 'Connect & save'; }
      }
    });
  } else if (activeStep === 2) {
    const newForm = $('#onboard-new-app-form');
    $('#modal')?.querySelectorAll?.('[data-ob-tpl]')?.forEach(btn => {
      btn.addEventListener('click', () => {
        const tpl = STARTER_TEMPLATES[Number(btn.dataset.obTpl)];
        if (!tpl || !newForm) return;
        newForm.querySelector('input[name="name"]').value = tpl.name;
        newForm.querySelector('textarea[name="pitch"]').value = tpl.pitch;
      });
    });
    newForm?.addEventListener('submit', async (ev) => {
      ev.preventDefault();
      const name = newForm.querySelector('input[name="name"]')?.value?.trim() || '';
      const pitch = newForm.querySelector('textarea[name="pitch"]')?.value?.trim() || '';
      const path = newForm.querySelector('input[name="path"]')?.value?.trim() || '';
      if (!name || !pitch) return;
      const subBtn = newForm.querySelector('button[type="submit"]');
      if (subBtn) { subBtn.disabled = true; subBtn.textContent = 'Creating…'; }
      try {
        const res = await api('bootstrap_new_project', { name, pitch, path, interactive: true });
        if (res?.name) { state.project = res.name; resetProjectScopedState(); }
        await refresh(true, true);
        toast(`Created ${res?.name || name}!`);
        showOnboardingModal(3);
      } catch (e) {
        toast(e?.message || String(e), true);
      } finally {
        if (subBtn) { subBtn.disabled = false; subBtn.textContent = 'Create project & start kickoff →'; }
      }
    });
    const existForm = $('#onboard-existing-form');
    existForm?.addEventListener('submit', async (ev) => {
      ev.preventDefault();
      const path = existForm.querySelector('input[name="path"]')?.value?.trim() || '';
      if (!path) return;
      const subBtn = existForm.querySelector('button[type="submit"]');
      if (subBtn) { subBtn.disabled = true; subBtn.textContent = 'Opening…'; }
      try {
        const res = await api('add_project', { path, auto_init: true });
        if (res?.name) { state.project = res.name; resetProjectScopedState(); }
        await refresh(true, true);
        toast(`Added ${res?.name || 'project'}!`);
        showOnboardingModal(3);
      } catch (e) {
        toast(e?.message || String(e), true);
      } finally {
        if (subBtn) { subBtn.disabled = false; subBtn.textContent = 'Open folder'; }
      }
    });
  }
}

window.__TAURI__?.event?.listen?.('holt://refresh', () => { refresh(true, true); });
window.__TAURI__?.event?.listen?.('holt://event', () => { refresh(); });
window.__TAURI__?.event?.listen?.('holt://navigate', (ev) => {
  const payload = ev?.payload;
  if (typeof payload === 'string' && VIEW_ORDER.includes(payload)) {
    state.view = payload;
    render(true);
  } else if (payload && typeof payload === 'object') {
    if (payload.project) {
      state.project = payload.project;
      resetProjectScopedState();
    }
    if (payload.item) state.selected = payload.item;
    state.view = 'factory';
    refresh(true, true);
  }
});
if (!IS_POPOVER) {
  window.__TAURI__?.core?.invoke?.('subscribe', {})?.catch?.(() => {});
}
hydrate();
if (!IS_POPOVER) hydrateAppearanceFromBackend();
refresh();
setInterval(() => {
  if (IS_POPOVER && typeof document !== 'undefined' && document.hidden) return;
  for (const el of document.querySelectorAll('[data-live-since]')) {
    const ts = el.getAttribute('data-live-since');
    if (ts) el.textContent = fmtDur(ts, null);
  }
}, 1000);

let idlePollTicks = 0;
setInterval(() => {
  if (IS_POPOVER && typeof document !== 'undefined' && document.hidden) return;
  if (!state.online) {
    // Auto-reconnect after daemon restarts instead of staying stuck offline forever.
    if (++idlePollTicks >= 3) {
      idlePollTicks = 0;
      refresh(true, true);
    }
    return;
  }
  const hasActive = (state.runs || []).some(r =>
    ['queued', 'starting', 'running', 'checking', 'passed', 'merging'].includes(r.status)
  );
  if (hasActive || ++idlePollTicks >= 7) {
    idlePollTicks = 0;
    refresh();
  }
}, 750);

async function uploadImageAttachment(file, target) {
  try {
    const dataUrl = await new Promise((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(String(reader.result || ''));
      reader.onerror = () => reject(new Error('Failed to read image'));
      reader.readAsDataURL(file);
    });
    const b64 = dataUrl.includes(',') ? dataUrl.split(',')[1] : dataUrl;
    const saved = await api('save_attachment', { name: file.name || 'screenshot.png', data_base64: b64 });
    const list = target === 'composer' ? state.composerAttachments : state.copilotAttachments;
    list.push({ name: saved.name, path: saved.path });
    toast(`Attached ${saved.name}`);
    render(true);
  } catch (e) {
    toast(e.message || 'Could not attach image');
  }
}

async function openDeployModal() {
  if (!state.project) { toast('Select a project first.'); return; }
  try {
    const status = await api('cloud_tools_status', { project: state.project });
    const tools = status?.tools || [];
    const hosts = tools.filter(t => t.kind === 'host');
    const dbs = tools.filter(t => t.kind === 'db');
    const renderCard = (t) => {
      const actionBtn = t.installed
        ? (t.kind === 'host'
            ? `<button type="button" class="small primary" data-action="cloud-deploy" data-provider="${esc(t.id)}">Deploy ↗</button>`
            : `<button type="button" class="small primary" data-action="cloud-provision-db" data-provider="${esc(t.id)}">Connect</button>`)
        : `<button type="button" class="small subtle" data-action="cloud-install-cli" data-provider="${esc(t.id)}" title="${esc(t.install_cmd)}">Install CLI</button>`;
      return `
        <div class="panel pad" style="margin-bottom:8px">
          <div class="between" style="gap:10px;align-items:center">
            <div style="min-width:0">
              <div class="flex" style="gap:8px;align-items:center">
                <strong>${esc(t.name)}</strong>
                ${t.installed ? tag('Ready', 'green') : tag('Not installed')}
              </div>
              <small class="muted" style="display:block;margin-top:3px">${esc(t.desc)}</small>
              ${!t.installed ? `<small class="mono muted" style="font-size:10px;display:block;margin-top:2px">Setup: ${esc(t.install_cmd)} &amp;&amp; ${esc(t.login_cmd)}</small>` : ''}
            </div>
            ${actionBtn}
          </div>
        </div>`;
    };
    showModal(`Deploy & Cloud · ${state.project}`, `
      <div id="deploy-status-out" class="panel pad" hidden style="margin-bottom:12px;font-size:12px"></div>
      <div class="between" style="margin-bottom:8px">
        <span class="mono muted" style="font-size:11px;text-transform:uppercase;letter-spacing:.06em">Host &amp; Deploy (Live URL)</span>
        <label class="inline mono muted" style="font-size:11px;cursor:pointer"><input id="deploy-prod-toggle" type="checkbox" style="width:auto"> Production</label>
      </div>
      ${hosts.map(renderCard).join('')}
      <div class="between" style="margin:14px 0 8px">
        <span class="mono muted" style="font-size:11px;text-transform:uppercase;letter-spacing:.06em">Hosted Database &amp; Backend</span>
        ${status?.has_database_url ? tag('DATABASE_URL set', 'green') : ''}
      </div>
      ${dbs.map(renderCard).join('')}
    `, `<button type="button" class="small" data-action="close-modal">Close</button>`);
  } catch (e) {
    toast(e.message || e);
  }
}

async function openCheckpointsModal() {
  if (!state.project) { toast('Select a project first.'); return; }
  try {
    const cps = await api('checkpoints', { project: state.project });
    const rows = (cps || []).map(cp => `
      <div class="panel pad" style="margin-bottom:10px">
        <div class="between" style="gap:10px">
          <div style="min-width:0">
            <div class="flex" style="gap:8px;flex-wrap:wrap">
              <strong>${esc(cp.label || cp.short)}</strong>
              ${cp.is_current ? tag('Current version', 'green') : ''}
            </div>
            <small class="muted mono">${esc(cp.short)} · ${cp.at ? fmtTime(cp.at) : ''}</small>
          </div>
          ${cp.is_current ? '' : `<button type="button" class="small subtle" data-action="restore-checkpoint" data-commit="${esc(cp.id)}">Restore this version</button>`}
        </div>
        ${cp.stat ? `<details style="margin-top:8px"><summary class="mono muted" style="cursor:pointer;font-size:10px">What changed</summary><pre class="code" style="margin-top:6px;max-height:120px;overflow:auto">${esc(cp.stat)}</pre></details>` : ''}
      </div>
    `).join('');
    const gi = state.telemetry?.git_info;
    const curBranch = gi?.branch || 'main';
    const remoteBtns = gi?.remote
      ? `<div class="flex" style="gap:8px;margin-top:10px"><button type="button" class="small subtle" data-action="git-pull">Pull${gi.behind ? ` ↓${gi.behind}` : ''}</button><button type="button" class="small subtle" data-action="git-push">Push${gi.ahead ? ` ↑${gi.ahead}` : ''}</button><button type="button" class="small primary" data-action="create-pr">Create PR ↗</button></div>`
      : '';
    const gitSync = `<details style="margin-top:14px"><summary class="mono muted" style="cursor:pointer;font-size:10px">Target branch &amp; GitHub sync (${esc(curBranch)})</summary><div style="margin-top:10px"><div class="flex" style="gap:8px;align-items:center"><input id="target-branch-input" class="input" type="text" value="${esc(curBranch)}" placeholder="e.g. feat/my-branch" style="flex:1;min-width:0;font-family:var(--mono);font-size:12px" /><button type="button" class="small subtle" data-action="set-target-branch">Switch / Create branch</button></div><p class="muted" style="font-size:11px;margin-top:6px">Holt merges all autonomous builds into this branch instead of touching other branches.</p>${remoteBtns}</div></details>`;
    showModal(`Checkpoints · ${state.project}`, `
      <p class="quiet" style="font-size:12px;margin-bottom:14px">Every shipped feature and iteration is saved automatically. Restore your app to any earlier milestone in one click — no Git commands needed.</p>
      <div style="max-height:360px;overflow-y:auto">${rows || '<p class="muted">No checkpoints recorded yet.</p>'}</div>
      ${gitSync}
    `, `<button type="button" class="small" data-action="close-modal">Close</button>`);
  } catch (e) {
    toast(e.message || e);
  }
}

function paletteEntries(q) {
  const query = (q || '').trim().toLowerCase();
  const entries = [
    { label: 'Project Copilot (Whole project)', meta: '⌘/', attrs: 'data-feature="__copilot__" data-action="close-modal"' },
    { label: 'New idea / feature', meta: 'Factory', attrs: 'data-action="idea"' },
    { label: 'Deploy & Cloud (Cloudflare, Vercel, Supabase, Neon, Postgres)', meta: 'Ship', attrs: 'data-action="open-deploy"' },
    { label: 'Checkpoints (Time-travel restore)', meta: 'Versions', attrs: 'data-action="open-checkpoints"' },
    { label: 'Propose next wave of improvements', meta: '4-Lens Critic', attrs: 'data-action="propose-wave"' },
    { label: 'Start local dev server', meta: 'Preview', attrs: 'data-action="start-dev-server"' },
    { label: 'Toggle Live thinking & Terminal drawer', meta: '⌘J', attrs: 'data-action="toggle-term"' },
    { label: 'Getting Started Launchpad Checklist', meta: 'Guide', attrs: 'data-action="show-launchpad"' },
    { label: 'Projects & New App Wizard', meta: 'Switch / Delete', attrs: 'data-action="project"' },
    ...state.projects.map(p => ({
      label: `Switch project → ${p.name}`,
      meta: p.paused ? 'Paused' : 'Active',
      attrs: `data-select-project="${esc(p.name)}"`,
    })),
    ...state.items.filter(i => !['parked', 'dropped'].includes(i.status)).map(it => ({
      label: `${it.id}${itemVersion(it) > 1 ? ` v${itemVersion(it)}` : ''} · ${it.title}`,
      meta: stageLabel(itemStage(it)),
      attrs: `data-feature="${esc(it.id)}" data-action="close-modal"`,
    })),
  ];
  if (!query) return entries.slice(0, 14);
  return entries.filter(e => `${e.label} ${e.meta}`.toLowerCase().includes(query)).slice(0, 14);
}

function updatePaletteResults() {
  const box = $('#cmd-palette-results');
  if (!box) return;
  const rows = paletteEntries(state.cmdPaletteQuery);
  box.innerHTML = rows.map(r => `<button type="button" class="palette-item" ${r.attrs}><span>${esc(r.label)}</span><span class="mono muted" style="font-size:10px">${esc(r.meta)}</span></button>`).join('')
    || '<p class="muted" style="font-size:12px;padding:12px">No matching commands or features.</p>';
}

function openCommandPalette() {
  state.cmdPaletteQuery = '';
  showModal('Command palette', `
    <input id="cmd-palette-input" type="text" placeholder="Jump to a feature, switch project, open Copilot, or run an action…" autofocus style="width:100%">
    <div id="cmd-palette-results" class="palette-list"></div>
  `, `<span class="mono muted" style="font-size:10px;margin-right:auto">⌘K Palette · ⌘J Live feed · ⌘/ Copilot</span><button type="button" class="small" data-action="close-modal">Close</button>`);
  updatePaletteResults();
  setTimeout(() => $('#cmd-palette-input')?.focus(), 10);
}

document.addEventListener('keydown', e => {
  if (e.key === 'Enter' && e.target?.id === 'cmd-palette-input') {
    e.preventDefault();
    const first = $('#cmd-palette-results .palette-item');
    if (first) first.click();
    return;
  }
  if (
    e.key === 'Enter' &&
    !e.shiftKey &&
    !e.metaKey &&
    !e.ctrlKey &&
    !e.altKey &&
    !e.isComposing &&
    (e.target?.id === 'composer-text' || e.target?.id === 'copilot-text')
  ) {
    e.preventDefault();
    e.target.closest('form')?.requestSubmit();
    return;
  }
  if (!(e.metaKey || e.ctrlKey)) return;
  const key = (e.key || '').toLowerCase();
  if (key === 'k') {
    e.preventDefault();
    openCommandPalette();
  } else if (key === 'j') {
    e.preventDefault();
    state.termOpen = !state.termOpen;
    renderTerminalDrawer();
  } else if (key === '/') {
    e.preventDefault();
    state.view = 'factory';
    state.tab = 'live';
    state.selected = '__copilot__';
    render(true);
    setTimeout(() => $('#copilot-text')?.focus(), 20);
  }
});

document.addEventListener('paste', e => {
  const activeId = document.activeElement?.id;
  if (activeId !== 'copilot-text' && activeId !== 'composer-text') return;
  const items = e.clipboardData?.items;
  if (!items) return;
  for (const item of items) {
    if (item.type && item.type.startsWith('image/')) {
      const file = item.getAsFile();
      if (file) {
        e.preventDefault();
        uploadImageAttachment(file, activeId === 'composer-text' ? 'composer' : 'copilot');
        return;
      }
    }
  }
});

/* Sleek animated custom dropdown engine — upgrades every <select> app-wide while preserving
   native value/FormData/change semantics and full keyboard navigation. */
// activeHsClose hoisted near top of main.js so render() can safely check it.

function isModelLikeSelect(sel) {
  const id = (sel.id || '').toLowerCase();
  const name = (sel.name || '').toLowerCase();
  const label = (sel.getAttribute('aria-label') || '').toLowerCase();
  return id.includes('model') || id.includes('provider') || name.includes('model') || label.includes('model');
}

function hsDotColorFor(text, val, isModel) {
  if (!isModel) return null;
  const raw = String(val || text || '');
  if (!raw || raw === 'auto') return '#93c5fd';
  return modelColor(raw);
}

function enhanceSelect(sel) {
  if (!sel || sel.dataset.hsEnhanced === '1' || sel.multiple || sel.size > 1) return;
  sel.dataset.hsEnhanced = '1';

  const isCompact = sel.classList.contains('copilot-model-select') || Boolean(sel.closest('.work-head, .topbar, .setting-row'));
  const isBlock = !isCompact && Boolean(sel.closest('.field'));
  const modelLike = isModelLikeSelect(sel);

  const wrap = document.createElement('span');
  wrap.className = `hs${isCompact ? ' hs-compact' : ''}${isBlock ? ' hs-block' : ''}`;
  sel.parentNode.insertBefore(wrap, sel);
  wrap.appendChild(sel);
  sel.classList.add('hs-native');
  sel.tabIndex = -1;

  const trigger = document.createElement('button');
  trigger.type = 'button';
  trigger.className = 'hs-trigger';
  trigger.setAttribute('aria-haspopup', 'listbox');
  trigger.setAttribute('aria-expanded', 'false');
  const ariaLabel = sel.getAttribute('aria-label') || sel.title || '';
  if (ariaLabel) trigger.setAttribute('aria-label', ariaLabel);
  if (sel.title) trigger.title = sel.title;

  const dot = document.createElement('span');
  dot.className = 'hs-dot';
  const labelEl = document.createElement('span');
  labelEl.className = 'hs-label';
  const chev = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  chev.setAttribute('viewBox', '0 0 16 16');
  chev.setAttribute('fill', 'none');
  chev.classList.add('hs-chevron');
  const path = document.createElementNS('http://www.w3.org/2000/svg', 'path');
  path.setAttribute('d', 'M4 6l4 4 4-4');
  path.setAttribute('stroke', 'currentColor');
  path.setAttribute('stroke-width', '1.6');
  path.setAttribute('stroke-linecap', 'round');
  path.setAttribute('stroke-linejoin', 'round');
  chev.appendChild(path);

  trigger.appendChild(dot);
  trigger.appendChild(labelEl);
  trigger.appendChild(chev);
  wrap.appendChild(trigger);

  const syncTrigger = () => {
    const opt = sel.options[sel.selectedIndex] || sel.options[0];
    const txt = opt ? opt.textContent.trim() : '';
    const val = opt ? opt.value : '';
    labelEl.textContent = txt || 'Select…';
    const c = hsDotColorFor(txt, val, modelLike);
    if (c) {
      dot.style.display = 'block';
      dot.style.background = c;
      dot.style.color = c;
      wrap.style.setProperty('--accent-dot', c);
    } else {
      dot.style.display = 'none';
      wrap.style.setProperty('--accent-dot', '#60a5fa');
    }
    trigger.disabled = Boolean(sel.disabled);
  };
  syncTrigger();
  sel.addEventListener('change', syncTrigger);

  const openMenu = () => {
    if (sel.disabled) return;
    if (activeHsClose) activeHsClose();

    const menu = document.createElement('div');
    menu.className = 'hs-menu';
    menu.setAttribute('role', 'listbox');
    if (ariaLabel) {
      const hdr = document.createElement('div');
      hdr.className = 'hs-menu-header';
      hdr.textContent = ariaLabel;
      menu.appendChild(hdr);
    }

    let activeIdx = Math.max(0, sel.selectedIndex);
    const optBtns = [];
    Array.from(sel.options).forEach((opt, idx) => {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = `hs-option${idx === sel.selectedIndex ? ' is-selected' : ''}${idx === activeIdx ? ' is-active' : ''}`;
      b.setAttribute('role', 'option');
      b.setAttribute('aria-selected', idx === sel.selectedIndex ? 'true' : 'false');
      b.disabled = Boolean(opt.disabled);
      const c = hsDotColorFor(opt.textContent, opt.value, modelLike);
      if (c) {
        b.style.setProperty('--opt-color', c);
        const od = document.createElement('span');
        od.className = 'hs-dot';
        od.style.background = c;
        od.style.color = c;
        b.appendChild(od);
      }
      const ot = document.createElement('span');
      ot.className = 'hs-option-text';
      ot.textContent = opt.textContent.trim();
      ot.title = opt.value || opt.textContent.trim();
      b.appendChild(ot);

      const ck = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
      ck.setAttribute('viewBox', '0 0 16 16');
      ck.setAttribute('fill', 'none');
      ck.classList.add('hs-check');
      const cp = document.createElementNS('http://www.w3.org/2000/svg', 'path');
      cp.setAttribute('d', 'M3.5 8.5l3 3 6-6.5');
      cp.setAttribute('stroke', 'currentColor');
      cp.setAttribute('stroke-width', '1.8');
      cp.setAttribute('stroke-linecap', 'round');
      cp.setAttribute('stroke-linejoin', 'round');
      ck.appendChild(cp);
      b.appendChild(ck);

      b.addEventListener('click', ev => {
        ev.stopPropagation();
        if (sel.value !== opt.value) {
          sel.value = opt.value;
          sel.dispatchEvent(new Event('change', { bubbles: true }));
        } else {
          syncTrigger();
        }
        closeMenu();
        trigger.focus();
      });
      b.addEventListener('mouseenter', () => {
        optBtns.forEach(x => x.classList.remove('is-active'));
        b.classList.add('is-active');
        activeIdx = idx;
      });
      optBtns.push(b);
      menu.appendChild(b);
    });

    // Mount inside an open <dialog> top layer when inside a modal so backdrop/top-layer never hides it.
    const hostDialog = sel.closest('dialog[open]');
    (hostDialog || document.body).appendChild(menu);

    const rect = trigger.getBoundingClientRect();
    const minW = Math.max(rect.width, isCompact ? 200 : 170);
    menu.style.minWidth = `${minW}px`;
    // Probe the actual fixed-position origin (viewport vs. backdrop-filter <dialog> containing block in WKWebView).
    menu.style.transition = 'none';
    menu.style.transform = 'none';
    menu.style.top = '0px';
    menu.style.left = '0px';
    const actualW = Math.min(Math.max(minW, menu.offsetWidth || minW), Math.min(360, window.innerWidth * 0.92));
    const menuH = Math.min(menu.scrollHeight || 220, Math.min(310, window.innerHeight * 0.55));
    const spaceBelow = window.innerHeight - rect.bottom - 12;
    const placeAbove = spaceBelow < Math.min(menuH, 160) && rect.top > spaceBelow;
    const vpTop = placeAbove ? Math.max(8, rect.top - menuH - 6) : Math.min(window.innerHeight - menuH - 8, rect.bottom + 6);
    const vpLeft = Math.max(8, Math.min(window.innerWidth - actualW - 8, rect.left));
    const anchor = menu.getBoundingClientRect();
    menu.style.top = `${vpTop - anchor.top}px`;
    menu.style.left = `${vpLeft - anchor.left}px`;
    menu.style.transform = '';
    void menu.offsetHeight;
    menu.style.transition = '';
    if (placeAbove) menu.classList.add('is-above');

    wrap.classList.add('is-open');
    trigger.setAttribute('aria-expanded', 'true');
    requestAnimationFrame(() => {
      menu.classList.add('is-visible');
      optBtns[activeIdx]?.scrollIntoView?.({ block: 'nearest' });
    });

    const onOutside = ev => {
      if (!menu.contains(ev.target) && !wrap.contains(ev.target)) closeMenu();
    };
    const onScroll = ev => {
      if (menu.contains(ev.target)) return;
      closeMenu();
    };
    const onKey = ev => {
      if (ev.key === 'Escape') {
        ev.preventDefault();
        ev.stopPropagation();
        ev.stopImmediatePropagation?.();
        closeMenu();
        trigger.focus();
      } else if (ev.key === 'ArrowDown' || ev.key === 'ArrowUp') {
        ev.preventDefault();
        const dir = ev.key === 'ArrowDown' ? 1 : -1;
        let next = activeIdx;
        for (let i = 0; i < optBtns.length; i++) {
          next = (next + dir + optBtns.length) % optBtns.length;
          if (!optBtns[next].disabled) break;
        }
        activeIdx = next;
        optBtns.forEach((x, i) => x.classList.toggle('is-active', i === activeIdx));
        optBtns[activeIdx]?.scrollIntoView?.({ block: 'nearest' });
      } else if (ev.key === 'Enter' || ev.key === ' ') {
        ev.preventDefault();
        optBtns[activeIdx]?.click();
      }
    };

    const closeMenu = () => {
      if (activeHsClose === closeMenu) activeHsClose = null;
      wrap.classList.remove('is-open');
      trigger.setAttribute('aria-expanded', 'false');
      menu.classList.remove('is-visible');
      document.removeEventListener('mousedown', onOutside, true);
      document.removeEventListener('keydown', onKey, true);
      window.removeEventListener('resize', closeMenu);
      document.removeEventListener('scroll', onScroll, true);
      setTimeout(() => menu.remove(), 170);
    };

    activeHsClose = closeMenu;
    document.addEventListener('mousedown', onOutside, true);
    document.addEventListener('keydown', onKey, true);
    window.addEventListener('resize', closeMenu);
    document.addEventListener('scroll', onScroll, true);
  };

  trigger.addEventListener('click', ev => {
    ev.stopPropagation();
    if (wrap.classList.contains('is-open')) {
      if (activeHsClose) activeHsClose();
    } else {
      openMenu();
    }
  });
  trigger.addEventListener('keydown', ev => {
    if (ev.key === 'ArrowDown' || ev.key === 'ArrowUp' || ev.key === 'Enter' || ev.key === ' ') {
      ev.preventDefault();
      openMenu();
    }
  });
}

function enhanceAllSelects(root = document) {
  if (typeof document === 'undefined' || !root?.querySelectorAll || typeof MutationObserver === 'undefined') return;
  root.querySelectorAll('select').forEach(enhanceSelect);
}

if (typeof document !== 'undefined' && typeof MutationObserver !== 'undefined' && document.body) {
  enhanceAllSelects(document);
  const hsObserver = new MutationObserver(mutations => {
    for (const m of mutations) {
      for (const node of m.addedNodes) {
        if (node.nodeType !== 1) continue;
        if (node.tagName === 'SELECT') enhanceSelect(node);
        else if (node.querySelectorAll) node.querySelectorAll('select').forEach(enhanceSelect);
      }
    }
  });
  hsObserver.observe(document.body, { childList: true, subtree: true });
  applyAppearance();
  document.addEventListener('submit', e => {
    if (e.target?.id === 'assistant-form') {
      e.preventDefault();
      const input = $('#assistant-input');
      if (input) sendAssistantMessage(input.value);
    }
  });
  document.addEventListener('change', e => {
    if (e.target?.id === 'assistant-model-select') {
      state.assistantModel = e.target.value;
      try { localStorage.setItem('holt.assistant.model', state.assistantModel); } catch {}
    } else if (e.target?.id === 'assistant-scope-select') {
      handleAction({ dataset: { action: 'assistant-set-scope', scope: e.target.value || 'all' } });
    }
  });
  document.addEventListener('keydown', e => {
    if (e.target?.id === 'assistant-input' && e.key === 'Enter' && !e.shiftKey) {
      e.preventDefault();
      sendAssistantMessage(e.target.value);
      return;
    }
    // ⌘⇧M (macOS) or Ctrl+Shift+M: toggle Voice Dictation on the active chatbox.
    if ((e.metaKey || e.ctrlKey) && e.shiftKey && e.key.toLowerCase() === 'm') {
      e.preventDefault();
      const active = document.activeElement;
      const scopedMic = active?.closest?.('.voice-ta-wrap')?.querySelector?.('.voice-mic-btn');
      const cxMic = $('.cx-mic-inline');
      const btn = scopedMic || cxMic || document.querySelector('.voice-mic-btn');
      if (btn) {
        btn.click();
      } else {
        toast('Focus a chatbox first to start voice dictation.');
      }
    }
  });

  // Universal API Voice Dictation mic button for every <textarea> chatbox.
  // activeVoiceSession hoisted near top of main.js so render() can safely check it.
  const micSvg = '<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3Z"/><path d="M19 10v2a7 7 0 0 1-14 0v-2"/><line x1="12" y1="19" x2="12" y2="22"/></svg>';
  const stopVoiceSession = () => {
    if (!activeVoiceSession) return;
    const { recorder, stream, btn } = activeVoiceSession;
    activeVoiceSession = null;
    btn?.classList.remove('is-recording');
    btn?.classList.add('is-transcribing');
    if (btn) btn.title = 'Transcribing…';
    if (recorder && recorder.state !== 'inactive') {
      try { recorder.stop(); } catch {}
    }
    stream?.getTracks?.().forEach(t => t.stop());
  };
  const enhanceTextareaWithMic = (ta) => {
    if (!ta || ta.dataset.voiceEnhanced || ta.dataset.noAutoMic || ta.readOnly || ta.disabled) return;
    if (ta.closest('.voice-ta-wrap')) return;
    ta.dataset.voiceEnhanced = '1';
    const parent = ta.parentElement;
    if (!parent) return;
    const wrap = document.createElement('div');
    wrap.className = 'voice-ta-wrap';
    parent.insertBefore(wrap, ta);
    wrap.appendChild(ta);
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'voice-mic-btn';
    btn.title = 'Dictate with Voice API';
    btn.setAttribute('aria-label', 'Dictate with Voice API');
    btn.innerHTML = micSvg;
    btn.addEventListener('click', async (ev) => {
      ev.preventDefault();
      ev.stopPropagation();
      if (activeVoiceSession?.btn === btn) {
        stopVoiceSession();
        return;
      }
      if (activeVoiceSession) stopVoiceSession();
      if (!state.config?.voice?.enabled) {
        toast('Connect a Voice API in Models → Voice & Image APIs first.');
        state.view = 'models';
        render(true);
        return;
      }
      if (!navigator.mediaDevices?.getUserMedia || typeof MediaRecorder === 'undefined') {
        toast('Microphone recording is not available in this WebView.', true);
        return;
      }
      try {
        const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
        const mimePref = ['audio/webm;codecs=opus', 'audio/webm', 'audio/mp4', 'audio/ogg'].find(m => MediaRecorder.isTypeSupported?.(m)) || '';
        const recorder = mimePref ? new MediaRecorder(stream, { mimeType: mimePref }) : new MediaRecorder(stream);
        const chunks = [];
        recorder.ondataavailable = (e) => { if (e.data?.size) chunks.push(e.data); };
        recorder.onstop = async () => {
          try {
            const actualMime = recorder.mimeType || mimePref || 'audio/webm';
            const ext = actualMime.includes('mp4') ? 'm4a' : actualMime.includes('ogg') ? 'ogg' : 'webm';
            const blob = new Blob(chunks, { type: actualMime });
            const buf = new Uint8Array(await blob.arrayBuffer());
            let bin = '';
            for (let i = 0; i < buf.length; i += 0x8000) {
              bin += String.fromCharCode(...buf.subarray(i, i + 0x8000));
            }
            const audio_b64 = btoa(bin);
            const res = await api('transcribe_audio', { audio_b64, filename: `recording.${ext}`, mime: actualMime });
            const transcript = String(res?.text || '').trim();
            if (transcript) {
              const start = typeof ta.selectionStart === 'number' ? ta.selectionStart : ta.value.length;
              const end = typeof ta.selectionEnd === 'number' ? ta.selectionEnd : ta.value.length;
              const before = ta.value.slice(0, start);
              const after = ta.value.slice(end);
              const sep = before && !/\s$/.test(before) ? ' ' : '';
              const trail = after && !/^\s/.test(after) ? ' ' : '';
              ta.value = `${before}${sep}${transcript}${trail}${after}`;
              ta.dispatchEvent(new Event('input', { bubbles: true }));
              ta.focus();
            } else {
              toast('No speech detected.');
            }
          } catch (err) {
            toast(String(err?.message || err || 'Transcription failed'), true);
          } finally {
            btn.classList.remove('is-recording', 'is-transcribing');
            btn.title = 'Dictate with Voice API';
          }
        };
        activeVoiceSession = { recorder, stream, btn };
        btn.classList.add('is-recording');
        btn.title = 'Listening… click to stop & transcribe';
        recorder.start();
      } catch (err) {
        toast(`Microphone error: ${err?.message || err}`, true);
      }
    });
    wrap.appendChild(btn);
  };
  document.querySelectorAll('textarea').forEach(enhanceTextareaWithMic);
  const micObserver = new MutationObserver(muts => {
    for (const m of muts) {
      for (const node of m.addedNodes) {
        if (node.nodeType !== 1) continue;
        if (node.tagName === 'TEXTAREA') enhanceTextareaWithMic(node);
        else if (node.querySelectorAll) node.querySelectorAll('textarea').forEach(enhanceTextareaWithMic);
      }
    }
  });
  micObserver.observe(document.body, { childList: true, subtree: true });

  // Interactive per-model highlight on Usage bar graph segments and legend items.
  const applyUsageHoverModel = (model) => {
    const chart = document.querySelector('.usage-chart.stacked');
    const legendItems = document.querySelectorAll('.chart-legend .legend-item[data-legend-model]');
    if (!model) {
      chart?.classList.remove('has-hover-model');
      document.querySelectorAll('.usage-seg.is-hovered-model, .tip-row.is-hovered-model, .tip-row.is-dimmed, .legend-item.is-hovered-model, .legend-item.is-dimmed').forEach(el => {
        el.classList.remove('is-hovered-model', 'is-dimmed');
      });
      return;
    }
    chart?.classList.add('has-hover-model');
    document.querySelectorAll('.usage-seg[data-seg-model]').forEach(seg => {
      seg.classList.toggle('is-hovered-model', seg.dataset.segModel === model);
    });
    document.querySelectorAll('.tip-row[data-tip-model]').forEach(row => {
      const match = row.dataset.tipModel === model;
      row.classList.toggle('is-hovered-model', match);
      row.classList.toggle('is-dimmed', !match);
    });
    legendItems.forEach(item => {
      const match = item.dataset.legendModel === model;
      item.classList.toggle('is-hovered-model', match);
      item.classList.toggle('is-dimmed', !match);
    });
  };
  document.addEventListener('pointerover', e => {
    const seg = e.target?.closest?.('.usage-seg[data-seg-model]');
    if (seg) { applyUsageHoverModel(seg.dataset.segModel); return; }
    const leg = e.target?.closest?.('.legend-item[data-legend-model]');
    if (leg) { applyUsageHoverModel(leg.dataset.legendModel); return; }
  });
  document.addEventListener('pointerout', e => {
    const seg = e.target?.closest?.('.usage-seg[data-seg-model]');
    const leg = e.target?.closest?.('.legend-item[data-legend-model]');
    if (seg || leg) {
      const next = e.relatedTarget?.closest?.('.usage-seg[data-seg-model], .legend-item[data-legend-model]');
      if (!next) applyUsageHoverModel(null);
    }
  });
}
