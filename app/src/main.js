const invoke = (...args) => window.__TAURI__.core.invoke(...args);
const api = (method, params = {}) => invoke('api', {method, params});
const $ = s => document.querySelector(s);
const esc = s => String(s ?? '').replace(/[&<>"']/g, c => ({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const state = {view:'bridge',nowMode:'map',project:'',projects:[],items:[],runs:[],needs:[],usage:[],events:[],online:false,dirty:false};
const views = [['bridge','Bridge'],['board','Board'],['now','Now'],['usage','Usage'],['health','Health'],['direction','Direction'],['docs','Docs'],['setup','Setup']];
let saveEditor = null, refreshing = false;
function ask(title,value='') {return new Promise(resolve=>{const dialog=$('#question');$('#question-title').textContent=title;$('#question-input').value=value;dialog.returnValue='';dialog.addEventListener('close',()=>resolve(dialog.returnValue==='ok'?$('#question-input').value:null),{once:true});dialog.showModal();$('#question-input').focus();});}
function error(e) { $('#error').textContent = String(e); $('#error').hidden = false; }
function clearError() { $('#error').hidden = true; }
function button(label,action,extra='',cls='small') {return `<button class="${cls}" data-action="${action}" ${extra}>${label}</button>`;}
function frame(title,body,action='') {return `<div class="fr"><div class="section-heading"><h2>${title}</h2>${action}</div>${body}</div>`;}
function empty(text) {return `<div class="empty">${text}</div>`;}
function badge(s) {return `<span class="badge ${esc(s)}">${esc(s.replaceAll('_',' '))}</span>`;}
function nav() {
 $('#nav').innerHTML = views.map(([id,label],i) => `<button data-action="view" data-view="${id}" class="${(state.view===id || (state.view==='item'&&id==='board'))?'active':''}"><span class="num">0${i+1}</span>${label}${id==='bridge'&&state.needs.length?`<span class="count">${state.needs.length}</span>`:''}</button>`).join('');
 $('#title').textContent = views.find(([id])=>id===state.view)?.[1] || (state.view==='review'?'Review run':'Item');
 $('#eyebrow').textContent = state.project ? `${state.project.toUpperCase()} / YOUR LOCAL FACTORY` : 'YOUR LOCAL FACTORY';
 $('#connection').innerHTML = `<span class="dot ${state.online?'live':''}"></span>${state.online?'Foreman online':'Foreman offline'}`;
 const project=state.projects.find(p=>p.name===state.project);
 $('#project-state').textContent = project ? (project.paused?'PAUSED':'RUNNING') : '';
 $('#new-idea').disabled = !state.online || !state.project;
}
async function refresh(render = true) {
 if (refreshing) return; refreshing=true;
 try {
  const status=await api('status'); state.online=true; state.projects=status.projects;
  if (!state.projects.some(p=>p.name===state.project)) state.project=state.projects[0]?.name || '';
  $('#project').innerHTML=state.projects.length?state.projects.map(p=>`<option value="${esc(p.name)}" ${p.name===state.project?'selected':''}>${esc(p.name)}${p.paused?' · paused':''}</option>`).join(''):'<option>No projects yet</option>';
  [state.runs,state.needs,state.usage,state.pending]=await Promise.all([api('runs'),api('needs_you'),api('usage'),api('pending_needs')]);
  state.items=state.project ? await api('items',{project:state.project}) : [];
  $('#updated').textContent=`UPDATED ${new Date().toLocaleTimeString([], {hour:'2-digit',minute:'2-digit'})}`;
 } catch(e) {state.online=false;if(state.view!=='setup')state.view='setup';}
 finally {refreshing=false;nav();if(render)await renderView();}
}
async function renderView() {
 nav();const el=$('#content');
 if (state.view==='setup') return setup(el);
 if (!state.project) {el.innerHTML=frame('Give Holt a project', '<p class="quiet">Add a Git repository, brief its direction, then choose work for the factory.</p>'+button('Add a project','add-project','','primary'));return;}
 if (state.view==='bridge') {bridge(el);if(state.pending)el.innerHTML+=frame('Next sitting',`<p class="hint">${Number(state.pending)} decisions are held for your next configured sitting.</p>`);return;}
 if (state.view==='board') return board(el);
 if (state.view==='item') return renderItem(el);
 if (state.view==='now') return now(el);
 if (state.view==='usage') return usage(el);
 if (state.view==='review') {const data=await api('run_diff',{id:state.reviewRunId});state.reviewDiff=data.diff;el.innerHTML=frame('Inspect the code diff',`<pre>${esc(data.diff)}</pre><label for="review-note">Your review note</label><textarea id="review-note" aria-label="Review note"></textarea>`+button('Approve this review','approve-review','','primary'));return;}
 if (state.view==='health') {const {history:metrics}=await api('health',{project:state.project}); const latest=new Map(); for(const m of metrics)if(!latest.has(m.name))latest.set(m.name,m); el.innerHTML=frame('Measured project health',latest.size?[...latest.values()].map(m=>`<div class="row"><span class="grow">${esc(m.name.replaceAll('_',' '))}</span><span class="mono">${Number(m.value).toLocaleString(undefined,{maximumFractionDigits:3})}</span><span class="quiet">${esc(m.at.slice(0,10))}</span></div>`).join(''):empty('Metrics appear after a merge or the daily health check.'));return;}
 if (state.view==='direction') {const text=await api('direction',{project:state.project});el.innerHTML=frame('The direction that steers your factory',`<p class="hint">Write your vision, pillars, priorities and no-go list. Saving pauses the project until you approve the new direction.</p><textarea id="direction-text" aria-label="Project direction">${esc(text)}</textarea>`+button('Save direction','save-direction','','primary')+button('Draft from a brief','draft-direction'));return;}
 if (state.view==='docs') {const docs=await api('docs',{project:state.project});el.innerHTML=frame('Project documents',docs.length?docs.map((d,i)=>`<div class="row"><span class="mono grow">${esc(d.path)}</span>${button('Edit','edit-doc',`data-index="${i}"`)}</div>`).join(''):empty('No documents yet.'),button('New document','new-doc'));state.docs=docs;return;}
}
function bridge(el) {
 const active=state.runs.filter(r=>['starting','running','checking','merging'].includes(r.status));
 const mine=state.needs.filter(n=>n.project===state.project);
 el.innerHTML=`<div class="stats">${[['Needs you',mine.length,'amber-text'],['Active workers',active.length,'blue-text'],['Built items',state.items.filter(i=>['built','shipped'].includes(i.status)).length,''],['Ready steps',state.items.filter(i=>['planned','building'].includes(i.status)).reduce((n,i)=>n+i.steps.filter(s=>s.status==='planned').length,0),'']].map(([label,value,c])=>`<div class="fr stat"><span class="label">${label}</span><span class="value ${c}">${value}</span></div>`).join('')}</div>`;
 el.innerHTML+=frame('The factory',`<div class="pipeline">${[['IDEA',''],['PLAN','gate'],['BUILD','worker '+(active.length?'live':'')],['VERIFY',''],['MERGE',''],['RELEASE','gate']].map(([label,c],i)=>`${i?'<span class="edge"></span>':''}<div class="stage ${c}"><i></i>${label}</div>`).join('')}</div><div class="actions">${button(state.projects.find(p=>p.name===state.project)?.paused?'Start project':'Pause project','toggle-project','','primary')}${button('View work','go-board')}</div>`);
 el.innerHTML+=frame('Needs you',mine.length?mine.map(question).join(''):empty('Nothing waiting on you. Add an idea to begin.'));
 const recent=state.runs.filter(r=>r.project===state.project).slice(0,4);
 el.innerHTML+=frame('Recent work',recent.length?recent.map(runRow).join(''):empty('Your first worker run will appear here.'));
}
function question(n) {
 const p=n.payload || {}; const label = p.choice || p.title || p.item || n.item || (n.kind==='release'?`Release ${p.version || ''}`:n.kind==='ideas'?'Ideas to approve':'Project direction');
 const content=n.kind==='direction'?p.draft : p.report || (p.ideas?.length ? p.ideas.map(i=>`${i.id}: ${i.title} · ${i.impact} impact / ${i.effort} effort${i.source!=='owner'?' · external source':''}`).join('\n') : null) || (p.findings?.length ? p.findings.map(f=>`${f.kind}: ${f.path} · ${f.name}`).join('\n') : p.branch || 'Review this decision before continuing.');
 return `<div class="row"><div class="grow"><div class="queue-kind">◇ ${esc(n.kind)}</div><h3>${esc(label)}</h3><details><summary class="quiet">Read details</summary><pre>${esc(content)}</pre></details><div class="actions" style="margin-top:14px">${button(n.kind==='health'?'Acknowledge':n.kind==='release'?'Approve release':n.kind==='failed'?(p.owner?'Open owner task':'Retry task'):n.kind==='publication'?'Retry publication':n.kind==='audit'?'Looks good':'Approve','answer',`data-id="${n.id}" data-answer="${n.kind==='audit'?'ok':n.kind==='publication'?'retry':'approve'}"`,'small amber')}${n.kind==='audit'?button('Report missed issue','answer',`data-id="${n.id}" data-answer="missed"`):''}${n.kind==='direction'?button('Edit direction','go-direction'):''}${n.kind==='failed'&&!p.owner?button('Retry with note','answer',`data-id="${n.id}" data-answer="retry" data-note="true"`)+(n.step>0?button('Split into smaller steps','split-failed',`data-id="${n.id}"`):'')+button('Take ownership','answer',`data-id="${n.id}" data-answer="take"`)+button('Park','answer',`data-id="${n.id}" data-answer="park"`):''}</div></div></div>`;
}
function board(el) {
 const groups=[['Ideas',['idea','considering']],['Approved work',['planned','building']],['Delivered',['built','shipped']],['Set aside',['parked','rejected']]];
 el.innerHTML=`<div class="section-heading"><p class="hint">Approve an idea for Codex to plan and build, or write its steps yourself.</p><div class="actions">${button('Find ideas','research')}${button('Prioritise','prioritise')}</div></div><div class="columns">${groups.map(([label,statuses])=>{const rows=state.items.filter(i=>statuses.includes(i.status)).sort((a,b)=>value(b)-value(a));return `<div class="column"><h3>${label} / ${rows.length}</h3>${rows.map(i=>`<button class="item-card" data-action="item" data-id="${esc(i.id)}"><span class="mono">${esc(i.id)} · ${esc(i.status)}</span><strong>${esc(i.title)}</strong><span class="meta">${esc(i.impact)} IMPACT · ${esc(i.effort)} EFFORT · ${value(i).toFixed(2)} VALUE</span></button>`).join('') || '<div class="empty">—</div>'}</div>`;}).join('')}</div>`;
}
function value(i) {return ({H:3,M:2,L:1}[i.impact] || 1)/({S:1,'S–M':1.5,M:2,'M–L':2.5,L:3}[i.effort] || 2);}
function runActions(r) {return `${r.status==='queued'?button('Start now','start-run',`data-id="${r.id}"`):''}${r.status==='queued'&&['plan','research','prioritise','direction'].includes(r.stage)?button('Cancel','cancel-stage',`data-id="${r.id}"`):''}${r.stage==='build'&&r.status==='waiting_review'?button('Review yourself','review-run',`data-id="${r.id}"`):''}${['running','starting','checking'].includes(r.status)?button('Stop','stop-run',`data-id="${r.id}"`):''}${['needs_owner','waiting_owner'].includes(r.status)?button('Needs you','go-bridge','','small amber'):''}`;}
function runRow(r) {return `<div class="row"><span class="bullet"></span><div class="grow"><span class="mono">${esc(r.item)}${r.step?'/'+r.step:''} · ${esc(r.stage)}</span> <span class="quiet">${esc(r.agent || (r.status==='queued'?'Queued':'Unassigned'))}</span><p>${esc(r.summary || r.branch || 'Queued')}</p></div>${badge(r.status)}${runActions(r)}</div>`;}
function toneOf(statuses) {return statuses.some(s=>['starting','running','checking','merging'].includes(s))?'live':statuses.some(s=>['needs_owner','waiting_owner','failed'].includes(s))?'warn':'';}
function stepRail(stepStatus, buildRun, reviews, itemStatus, hasReleaseGate) {
 const st = buildRun?.status || stepStatus || 'planned';
 const shipped = itemStatus === 'shipped';
 const built = shipped || stepStatus === 'built' || st === 'merged';
 const buildState = built || ['checking','waiting_review','passed','merging'].includes(st) ? 'done' : ['starting','running'].includes(st) ? 'live' : ['needs_owner','failed'].includes(st) ? 'warn' : '';
 const checkState = built || ['waiting_review','passed','merging'].includes(st) ? 'done' : st === 'checking' ? 'live' : '';
 const revLive = st === 'waiting_review' || reviews.some(r=>['starting','running','checking'].includes(r.status));
 const revWarn = reviews.some(r=>['needs_owner','failed'].includes(r.status));
 const revDone = built || ['passed','merging'].includes(st) || (reviews.length>0 && reviews.every(r=>r.status==='merged'));
 const revState = revWarn ? 'warn' : revLive ? 'live' : revDone ? 'done' : '';
 const mergeState = built ? 'done' : ['passed','merging'].includes(st) ? 'live' : st === 'waiting_owner' ? 'warn' : '';
 const shipState = shipped ? 'done' : (built && hasReleaseGate) ? 'warn' : '';
 const phases = [['Build','worker',buildState],['Check','code',checkState],[reviews.length?`Review (${reviews.length})`:'Review','worker',revState],['Merge','code',mergeState],['Ship','gate',shipState]];
 return `<div class="map-rail" role="list" aria-label="Step pipeline">${phases.map(([label,role,c],idx)=>`${idx?`<span class="map-edge ${c==='done'?'done':''}" aria-hidden="true"></span>`:''}<span class="map-phase ${role} ${c}" role="listitem"><i aria-hidden="true"></i>${esc(label)}</span>`).join('')}</div>`;
}
function now(el) {
 const rows=state.runs.filter(r=>r.project===state.project);
 const mine=state.needs.filter(n=>n.project===state.project);
 const activeCount=rows.filter(r=>['starting','running','checking','merging'].includes(r.status)).length;
 const queuedCount=rows.filter(r=>r.status==='queued').length;
 const mergedCount=rows.filter(r=>r.status==='merged').length;
 const projectObj=state.projects.find(p=>p.name===state.project);
 const toggle=`<div class="toggle-group" role="group" aria-label="Now layout">${button('Map','now-mode','data-mode="map"',`small ${state.nowMode==='map'?'active':''}`)}${button('List','now-mode','data-mode="list"',`small ${state.nowMode==='list'?'active':''}`)}</div>`;
 const kpis=`<div class="stats" style="margin-bottom:22px">${[['Active workers',activeCount,activeCount?'blue-text':''],['Queued runs',queuedCount,''],['Waiting on you',mine.length,mine.length?'amber-text':''],['Merged runs',mergedCount,'']].map(([label,val,c])=>`<div class="fr stat"><span class="label">${label}</span><span class="value ${c}">${val}</span></div>`).join('')}</div>`;
 if (state.nowMode==='list') {el.innerHTML=kpis+frame('Runs',rows.length?rows.map(runRow).join(''):empty('No runs yet. Approve a plan and start the project.'),toggle);return;}
 const itemMap=new Map();
 for (const it of state.items) {
  if (['planned','building','built','shipped'].includes(it.status) || rows.some(r=>r.item===it.id)) itemMap.set(it.id,{record:it,runs:[]});
 }
 const factoryRuns=[];
 for (const r of rows) {
  if (r.item?.startsWith('@')) {factoryRuns.push(r);continue;}
  if (!itemMap.has(r.item)) itemMap.set(r.item,{record:{id:r.item,title:r.stage,status:r.status,steps:[]},runs:[]});
  itemMap.get(r.item).runs.push(r);
 }
 const clusters=[...itemMap.values()].sort((a,b)=>{
  const rank=c=>{const st=c.runs.map(r=>r.status);if(st.some(s=>['starting','running','checking','merging'].includes(s)))return 0;if(st.some(s=>['needs_owner','waiting_owner','queued','waiting_review'].includes(s)))return 1;if(['building','planned'].includes(c.record.status))return 2;return 3;};
  return rank(a)-rank(b) || b.runs.reduce((m,r)=>Math.max(m,r.id||0),0)-a.runs.reduce((m,r)=>Math.max(m,r.id||0),0);
 });
 if (!clusters.length && !factoryRuns.length) {el.innerHTML=kpis+frame('Factory map',empty('No runs or planned items yet. Approve an idea on Board and start the project.'),toggle);return;}
 const hasReleaseGate=mine.some(n=>n.kind==='release');
 const renderCluster=({record:it,runs:iruns})=>{
  const planRuns=iruns.filter(r=>r.stage==='plan');
  const reviewRuns=iruns.filter(r=>r.stage==='review');
  const stepNums=[...new Set([...(it.steps||[]).map(s=>s.n),...iruns.filter(r=>r.step>0).map(r=>r.step)])].sort((a,b)=>a-b);
  const branches=[];
  if (planRuns.length) {
   const pr=planRuns[0];const tone=toneOf([pr.status]);
   branches.push(`<li class="map-branch ${tone}"><div class="map-branch-top"><span class="map-branch-id">${esc(it.id)}-plan</span><span class="quiet mono">${esc(pr.agent || (pr.status==='queued'?'Queued':'Unassigned'))}</span>${badge(pr.status)}<div class="map-branch-actions">${runActions(pr)}</div></div><p class="map-summary">› ${esc(pr.summary || pr.branch || 'Planning stage')}</p></li>`);
  }
  for (const n of stepNums) {
   const stepDef=(it.steps||[]).find(s=>s.n===n);
   const sruns=iruns.filter(r=>r.step===n && r.stage!=='review');
   const latest=sruns[0];
   const revs=stepNums.length===1 ? reviewRuns : reviewRuns.filter(r=>r.step===n);
   const tone=toneOf([latest?.status,stepDef?.status,...revs.map(r=>r.status)]);
   const agentLabel=latest?.agent || (stepDef?.owner?'owner':(latest?.status==='queued'?'Queued':'Unassigned'));
   const statusLabel=latest?.status || stepDef?.status || 'planned';
   const summary=latest?.summary || latest?.branch || (stepDef?.status==='planned'?'Planned · awaiting dispatch':'Completed');
   const subRevs=revs.map(rv=>`<div class="map-sub-row"><span class="mono">${esc(it.id)}-review #${rv.id}</span><span class="quiet mono">${esc(rv.agent || (rv.status==='queued'?'Queued':'Unassigned'))}</span>${badge(rv.status)}<span class="grow mono quiet">${esc(rv.summary || rv.branch || '')}</span>${runActions(rv)}</div>`).join('');
   branches.push(`<li class="map-branch ${tone}"><div class="map-branch-top"><span class="map-branch-id">${esc(it.id)}-${n}</span><span class="map-branch-title">${esc(stepDef?.title || latest?.stage || 'Step '+n)}</span>${stepDef?.effort?`<span class="mono quiet">${esc(stepDef.effort)}</span>`:''}<span class="quiet mono">${esc(agentLabel)}</span>${badge(statusLabel)}<div class="map-branch-actions">${latest?runActions(latest):''}</div></div>${stepRail(stepDef?.status,latest,revs,it.status,hasReleaseGate)}<p class="map-summary">› ${esc(summary)}</p>${subRevs?`<div class="map-sub">${subRevs}</div>`:''}</li>`);
  }
  if (!stepNums.length && !planRuns.length) {
   for (const r of iruns) {
    const tone=toneOf([r.status]);
    branches.push(`<li class="map-branch ${tone}"><div class="map-branch-top"><span class="map-branch-id">${esc(r.item)} · ${esc(r.stage)}</span><span class="quiet mono">${esc(r.agent || (r.status==='queued'?'Queued':'Unassigned'))}</span>${badge(r.status)}<div class="map-branch-actions">${runActions(r)}</div></div><p class="map-summary">› ${esc(r.summary || r.branch || 'Queued')}</p></li>`);
   }
  }
  const doneSteps=(it.steps||[]).filter(s=>['built','shipped'].includes(s.status)).length;
  const totalSteps=(it.steps||[]).length;
  const clusterTone=toneOf([it.status,...iruns.map(r=>r.status)]);
  const canOpen=state.items.some(x=>x.id===it.id);
  return `<section class="map-cluster ${clusterTone}" aria-label="${esc(it.id)}"><div class="map-item"><div class="map-item-head">${canOpen?`<button class="map-item-link" data-action="item" data-id="${esc(it.id)}">${esc(it.id)}</button>`:`<span class="mono">${esc(it.id)}</span>`}${badge(it.status || 'active')}</div><p class="map-item-title">${esc(it.title || it.id)}</p><span class="map-item-meta">${totalSteps?`${doneSteps}/${totalSteps} steps built`:`${iruns.length} run${iruns.length===1?'':'s'}`}</span></div><ul class="map-branches" role="list">${branches.join('')}</ul></section>`;
 };
 const factoryCluster = factoryRuns.length ? `<section class="map-cluster ${toneOf(factoryRuns.map(r=>r.status))}" aria-label="Factory stages"><div class="map-item"><div class="map-item-head"><span class="mono">@FACTORY</span>${badge(factoryRuns.some(r=>r.status==='running')?'running':'stages')}</div><p class="map-item-title">Discovery, prioritisation &amp; direction</p><span class="map-item-meta">${factoryRuns.length} stage run${factoryRuns.length===1?'':'s'}</span></div><ul class="map-branches" role="list">${factoryRuns.map(r=>`<li class="map-branch ${toneOf([r.status])}"><div class="map-branch-top"><span class="map-branch-id">${esc(r.item)} · ${esc(r.stage)}</span><span class="quiet mono">${esc(r.agent || (r.status==='queued'?'Queued':'Unassigned'))}</span>${badge(r.status)}<div class="map-branch-actions">${runActions(r)}</div></div><p class="map-summary">› ${esc(r.summary || r.branch || 'Queued')}</p></li>`).join('')}</ul></section>` : '';
 const rootDot = activeCount ? 'live' : '';
 el.innerHTML = kpis + frame('Factory map',`<div class="mindmap"><div class="map-root"><span class="dot ${rootDot}"></span>${esc(state.project)} · ${projectObj?.paused?'PAUSED':'RUNNING'}</div><div class="map-trunk">${factoryCluster}${clusters.map(renderCluster).join('')}</div></div>`,toggle);
}
function usage(el) {el.innerHTML=frame('Recorded account usage',state.usage.length?state.usage.map(u=>`<div class="row"><div class="grow"><h3>${esc(u.account)}</h3><p>${Number(u.input).toLocaleString()} input · ${Number(u.output).toLocaleString()} output</p></div><span class="mono">${u.unit==='usd'?'$'+Number(u.units).toFixed(2):Number(u.units).toLocaleString()+' tokens'}</span></div>`).join(''):empty('Usage will appear after a worker reports it.'));el.innerHTML+=frame('Usage is an estimate','<p class="hint">Holt records what the agent CLI reports. Subscription limits are learned from limit errors; these counters do not include your other sessions. Holt reserves estimated in-flight usage and applies account windows, project shares and configured owner hours. Dollar caps require an adapter that reports dollar costs.</p>');}
async function setup(el) {
 el.innerHTML=frame('Your local foreman',`<p class="quiet">${state.online?'The foreman is running on your machine.':'Start the foreman to add projects and run workers.'}</p>${!state.online?button('Start foreman','start-foreman','','primary'):button('Add a project','add-project','','primary')}`);
 if (!state.online) return;
 const config=await api('machine_config'); state.config=config;
 const agents=await api('agents_status');
 el.innerHTML+=frame('Coding agents',Object.entries(agents).map(([name,a])=>`<div class="row"><div class="grow"><h3>${esc(name)}</h3><p>${a.installed ? (a.signed_in===true?'Installed and signed in':a.signed_in===false?'Sign in through the agent CLI':'Installed · sign-in checked on first run'):'Not available on PATH'}${a.version?` · ${esc(a.version)}`:''}</p></div>${badge(a.installed?'available':'offline')}</div>`).join('') || '<p class="quiet">Connect an installed agent to begin.</p>',`<div class="actions">${button('Connect Codex','connect-codex')}${button('Connect Antigravity','connect-antigravity')}${button('Connect Gemini','connect-gemini')}${button('Advanced settings','configure')}</div>`);
 el.innerHTML+=frame('Projects',state.projects.length?state.projects.map(p=>`<div class="row"><div class="grow"><h3>${esc(p.name)}</h3><p class="mono">${esc(p.path)}</p></div>${badge(p.paused?'paused':'running')}</div>`).join(''):empty('Add a clean Git repository on its main branch.'));
 el.innerHTML+=frame('Local preview','<p class="hint">The trial includes Codex planning and builds, typed research and prioritisation, usage pacing, health metrics, local device locks, and a host PR adapter. Real Codex runs have been tested locally. Holt has also built a parser change through its own foreman. Cross-vendor acceptance, hardware trials, live remote-host acceptance, visual flow acceptance and update signing remain pending.</p>');
}
async function editor(title,text,onSave,label='Content') {
 $('#editor-error').hidden=true;$('#editor-title').textContent=title;$('#editor-label').textContent=label;$('#editor-text').value=text;saveEditor=onSave;$('#editor').showModal();$('#editor-text').focus();
}
async function openItem(id) {state.itemId=id;state.view='item';await renderView();}
async function renderItem(el) {
 const data=await api('item',{project:state.project,id:state.itemId});state.currentItem=data;
 const i=data.record;const pending=i.steps.filter(s=>['planned','building'].includes(s.status));const body=data.text.split('\n---\n').slice(1).join('\n---\n').trim();
 el.innerHTML=`<div class="section-heading" style="margin-bottom:22px"><span class="mono">${esc(i.id)}</span><div class="actions">${badge(i.status)}${button('Back to Board','go-board')}</div></div>`;
 el.innerHTML+=frame(esc(i.title),`<p class="quiet" style="white-space:pre-wrap">${esc(body || 'Add the goal and context to this idea.')}</p><div class="actions">${['idea','considering'].includes(i.status)?button('Approve and plan','approve-idea','','primary')+button('Plan manually','plan-item'):''}${button('Edit details','edit-item')}${i.steps.some(s=>s.owner&&['planned','building'].includes(s.status))?button('Submit your branch','submit-owner'):''}${pending.length?button(pending.every(s=>s.owner)?'Return to workers':'Take ownership',pending.every(s=>s.owner)?'give-item':'take-item'):''}${!['shipped','rejected','parked'].includes(i.status)?button('Park','park-item'):''}</div>`);
 el.innerHTML+=frame('Done when',i.done_when.length?i.done_when.map(t=>`<div class="row"><span class="bullet"></span><span>${esc(t)}</span></div>`).join(''):empty('Define a verifiable outcome when you plan the task.'));
 el.innerHTML+=frame('Steps',i.steps.length?i.steps.map(s=>`<div class="row"><span class="mono">${s.n}</span><span class="grow">${esc(s.title)}</span><span class="mono quiet">${esc(s.effort)}</span>${badge(s.status)}</div>`).join(''):empty('No plan yet.'));
 if(i.status==='built'||i.status==='shipped'){const report=await api('report',{project:state.project,id:i.id});el.innerHTML+=frame('Report',`<pre>${esc(report)}</pre>`);}
}
async function planItem() {
 const {record:i,text}=state.currentItem;
 const outcome=await ask('What must be true when this task is done?');if(!outcome)return;
 const body=text.split('\n---\n').slice(1).join('\n---\n');const yaml=JSON.stringify;
 const planned=`---\nid: ${i.id}\ntitle: ${yaml(i.title)}\nkind: plan\nstatus: planned\nimpact: ${i.impact}\neffort: S\nsource: owner\ndepends_on: []\ndone_when:\n  - ${yaml(outcome)}\nsteps:\n  - { n: 1, title: ${yaml(i.title)}, effort: S, status: planned }\n---\n${body || i.title}\n`;
 await api('write_item',{project:state.project,id:i.id,text:planned});await refresh();
}
$('#editor').addEventListener('close',()=>{$('#editor [data-plan]')?.remove();saveEditor=null;});
$('#editor-save').onclick=async()=>{if(!saveEditor)return;const b=$('#editor-save');b.disabled=true;try{await saveEditor($('#editor-text').value);$('#editor').close();clearError();await refresh();}catch(e){$('#editor-error').textContent=String(e);$('#editor-error').hidden=false;}finally{b.disabled=false;}};
async function act(action,el) {
 clearError();
 switch(action) {
 case 'view':state.view=el.dataset.view;await renderView();break;
 case 'now-mode':state.nowMode=el.dataset.mode;await renderView();break;
 case 'go-bridge':state.view='bridge';await renderView();break;
 case 'go-board':state.view='board';await renderView();break;
 case 'go-direction':state.view='direction';await renderView();break;
 case 'start-foreman':el.disabled=true;el.textContent='Starting…';await invoke('start_foreman');await refresh();break;
 case 'add-project':{const path=await ask('Full path to a clean Git repository on main:');if(path){await api('add_project',{path});state.view='direction';state.project='';await refresh();}break;}
 case 'toggle-project':{const p=state.projects.find(p=>p.name===state.project);await api(p?.paused?'resume':'pause',{project:state.project});await refresh();break;}
 case 'save-direction':await api('write_direction',{project:state.project,text:$('#direction-text').value});state.view='bridge';await refresh();break;
 case 'answer':{const n=state.needs.find(n=>String(n.id)===el.dataset.id);const params={id:n.id,answer:el.dataset.answer};if(n.kind==='failed'&&n.payload.owner&&params.answer==='approve'){state.project=n.project;await openItem(n.item);break;}if(n.kind==='failed'&&params.answer==='approve')params.answer='retry';if(el.dataset.note){const note=await ask('Note for the retry');if(note===null)return;params.note=note;}if(n.kind==='audit'&&params.answer==='missed'){const note=await ask('What did the checks miss?');if(!note)return;params.note=note;}if(n.kind==='release'){const version=await ask('Release version (local Git tag):',n.payload.version || 'v0.1.0');if(!version)return;params.version=version;}await api('answer',params);await refresh();break;}
 case 'item':await openItem(el.dataset.id);break;
 case 'plan-item':await planItem();break;
 case 'approve-idea':await api('approve_idea',{project:state.project,id:state.itemId});state.view='now';await refresh();break;
 case 'draft-direction':{const brief=await ask('Brief the direction you want for this project');if(brief){await api('draft_direction',{project:state.project,brief});state.view='now';await refresh();}break;}
 case 'research':await api('research',{project:state.project});state.view='now';await refresh();break;
 case 'prioritise':await api('prioritise',{project:state.project});state.view='now';await refresh();break;
 case 'take-item':await api('take',{project:state.project,id:state.itemId});await refresh();break;
 case 'give-item':await api('give',{project:state.project,id:state.itemId});await refresh();break;
 case 'edit-item':{const d=state.currentItem;await editor(`${d.record.id} · edit details`,d.text,text=>api('write_item',{project:state.project,id:d.record.id,text}),'Advanced item record');break;}
 case 'park-item':{const reason=await ask('Why are you parking this item?');if(reason){await api('move_item',{project:state.project,id:state.itemId,status:'parked',reason});await refresh();}break;}
 case 'connect-antigravity':{const c=await api('machine_config');c.agents.antigravity ||= {adapter:'holt-agent-antigravity',accounts:['antigravity-subscription']};if(c.agents.antigravity.accounts.includes('antigravity-subscription'))c.accounts['antigravity-subscription'] ??= {windows:['5h','7d'],reserve:.3,guess:{'5h':2000000,'7d':20000000}};await api('write_machine_config',c);await refresh();break;}
 case 'connect-gemini':{const c=await api('machine_config');c.agents.gemini ||= {adapter:'holt-agent-gemini',accounts:['gemini-subscription']};if(c.agents.gemini.accounts.includes('gemini-subscription'))c.accounts['gemini-subscription'] ??= {windows:['1d'],reserve:.3,guess:{'1d':2000000}};await api('write_machine_config',c);await refresh();break;}
 case 'connect-codex':{const c=await api('machine_config');c.agents.codex ||= {adapter:'holt-agent-codex',accounts:['subscription']};if(c.agents.codex.accounts.includes('subscription'))c.accounts.subscription ??={windows:['5h','7d'],reserve:.3,guess:{'5h':2000000,'7d':20000000}};await api('write_machine_config',c);await refresh();break;}
 case 'submit-owner':{const i=state.currentItem.record;const step=await ask('Step number to submit',String(i.steps.find(s=>s.owner&&['planned','building'].includes(s.status)).n));if(!step)return;const branch=await ask('Committed local branch to verify and merge');if(!branch)return;await api('merge_owner',{project:state.project,id:i.id,step:Number(step),branch});state.view='now';await refresh();break;}
 case 'split-failed':{const n=state.needs.find(n=>String(n.id)===el.dataset.id);await api('split',{project:n.project,id:n.item,step:n.step});await refresh();break;}
 case 'review-run':state.reviewRunId=Number(el.dataset.id);state.view='review';await renderView();break;
 case 'approve-review':await api('approve_review',{id:state.reviewRunId,note:$('#review-note').value,diff:state.reviewDiff});state.view='now';await refresh();break;
 case 'start-run':await api('start_run',{id:Number(el.dataset.id)});await refresh();break;
case 'cancel-stage':await api('cancel_stage',{id:Number(el.dataset.id)});await refresh();break;
 case 'stop-run':await api('stop_run',{id:Number(el.dataset.id)});await refresh();break;
 case 'configure':{const current=state.config;const template=Object.keys(current.agents || {}).length?current:{...current,agents:{codex:{adapter:'holt-agent-codex',accounts:['subscription']}},accounts:{subscription:{windows:['5h','7d'],reserve:.3,guess:{'5h':2000000,'7d':20000000}}}};await editor('Coding agents and account limits',JSON.stringify(template,null,2),text=>api('write_machine_config',JSON.parse(text)),'Machine configuration · adapter executable and account estimates');break;}
 case 'edit-doc':{const d=state.docs[Number(el.dataset.index)];await editor(d.path,d.text,text=>api('write_doc',{project:state.project,path:d.path,text}));break;}
 case 'new-doc':{const name=await ask('Document name (without .md):');if(!name || !/^[a-zA-Z0-9_-]+$/.test(name))return;const path=`docs/${name}.md`;await editor(path,'---\nkind: research\n---\n# '+name+'\n',text=>api('write_doc',{project:state.project,path,text}));break;}
 }
}
document.addEventListener('click',e=>{const el=e.target.closest('[data-action]');if(el)act(el.dataset.action,el).catch(error);});
$('#project').onchange=async e=>{state.project=e.target.value;await refresh();};$('#refresh').onclick=()=>refresh();
$('#pause-all').onclick=async()=>{try{await api('pause');await refresh();}catch(e){error(e);}};
$('#new-idea').onclick=()=>editor('New idea','',async text=>{const [title,...rest]=text.trim().split('\n');if(!title)throw Error('Give the idea a title.');await api('new_item',{project:state.project,title,body:rest.join('\n')});state.view='board';},'First line: title. Remaining lines: goal and context.');
document.addEventListener('keydown',e=>{if(!e.metaKey || $('#editor').open)return;if(e.key==='n'){e.preventDefault();$('#new-idea').click();}const i=Number(e.key)-1;if(i>=0&&i<views.length){e.preventDefault();state.view=views[i][0];renderView().catch(error);}});
await refresh();
let updateTimer;
await window.__TAURI__.event.listen('holt://event',()=>{clearTimeout(updateTimer);updateTimer=setTimeout(()=>{if(!$('#editor').open && !$('#question').open && !['direction','review'].includes(state.view))refresh();},200);});
await invoke('subscribe');

await window.__TAURI__.event.listen('holt://error',e=>error(e.payload));
