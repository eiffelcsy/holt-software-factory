import {esc,fmt,compact,active,waiting,button,badge,empty,frame,time,date,value,percent,glyph,ring,spark,stageRing,dial,engine} from './visuals.js';
const invoke = (...args) => window.__TAURI__.core.invoke(...args);
const api = (method, params = {}) => invoke('api', {method, params});
const $ = s => document.querySelector(s);
const popover=typeof location!=='undefined' && new URLSearchParams(location.search).has('popover');
if(popover)document.body.classList.add('popover');
const state = {view:'bridge',nowMode:'map',project:'',projects:[],items:[],runs:[],needs:[],usage:[],events:[],online:false,dirty:false,telemetry:{},boardReady:false,search:'',selected:'',guide:false,choices:{},ideaVotes:{},drafts:{},docPath:'',wizard:null};
const views = [['bridge','Bridge'],['board','Board'],['now','Now'],['usage','Usage'],['health','Health'],['direction','Direction'],['docs','Docs'],['setup','Setup']];
let saveEditor = null, refreshing = false, renderVersion=0;
function ask(title,value='') {return new Promise(resolve=>{const dialog=$('#question');$('#question-title').textContent=title;$('#question-input').value=value;dialog.returnValue='';dialog.addEventListener('close',()=>resolve(dialog.returnValue==='ok'?$('#question-input').value:null),{once:true});dialog.showModal();$('#question-input').focus();});}
function error(e) { $('#error').textContent = String(e); $('#error').hidden = false; }
function clearError() { $('#error').hidden = true; }
const mineRuns=()=>state.runs.filter(r=>r.project===state.project);
const mineNeeds=()=>state.needs.filter(n=>n.project===state.project);
const projectObj=()=>state.projects.find(p=>p.name===state.project);
const samples=()=>{const ids=new Set((state.telemetry.run_details || []).map(r=>r.id));return (state.telemetry.samples || []).filter(s=>ids.has(s.run));};
function nav() {
 $('#nav').innerHTML = views.map(([id,label],i) => `<button data-action="view" data-view="${id}" class="${(state.view===id || (state.view==='item'&&id==='board') || (state.view==='run'&&id==='now'))?'active':''}"><span class="num">0${i+1}</span>${label}${id==='bridge'&&mineNeeds().length?`<span class="count">${mineNeeds().length}</span>`:id==='now'&&mineRuns().some(r=>active(r.status))?'<span class="dot live"></span>':''}</button>`).join('');
 $('#title').textContent = views.find(([id])=>id===state.view)?.[1] || ({review:'Review run',run:'Run details',item:'Item',addproject:'Add project'}[state.view] || 'Holt');
 $('#eyebrow').textContent = `HOLT / ${state.project ? state.project+' / ' : ''}${state.view==='direction'?'direction.md':state.view}`;
 $('#connection').innerHTML = `<span class="dot ${state.online?'live':''}"></span>${state.online?'Foreman online':'Foreman offline'}`;
 $('#project-state').textContent = projectObj() ? (projectObj().paused?'PAUSED':'RUNNING') : '';
 $('#new-idea').disabled = !state.online || !state.project;
 $('#help').setAttribute('aria-expanded',String(state.guide));
 $('#today').textContent=new Date().toLocaleDateString([],{weekday:'short',day:'numeric',month:'short'}).toUpperCase();
}
async function refresh(render = true) {
 if (refreshing) return; refreshing=true;let retry=false;
 try {
  const status=await api('status'); state.online=true; state.projects=status.projects;
  if (!state.projects.some(p=>p.name===state.project)) state.project=state.projects[0]?.name || '';
  $('#project').innerHTML=state.projects.length?state.projects.map(p=>`<option value="${esc(p.name)}" ${p.name===state.project?'selected':''}>${esc(p.name)}${p.paused?' · paused':''}</option>`).join(''):'<option>No projects yet</option>';
  [state.runs,state.needs,state.usage,state.pending,state.config]=await Promise.all([api('runs'),api('needs_you'),api('usage'),api('pending_needs'),api('machine_config')]);
  if(state.project){const selected=state.project;const [items,telemetry]=await Promise.all([api('items',{project:selected}),api('ui_snapshot',{project:selected})]);if(selected===state.project){state.items=items;state.telemetry=telemetry;state.events=telemetry.events || [];}else retry=true;}
  else {state.items=[];state.telemetry={};}
  $('#updated').textContent=`UPDATED ${time(Date.now())}`;
 } catch(e) {state.online=false;error(e);if(!state.projects.length)state.view='setup';}
 finally {refreshing=false;if(retry)await refresh(render);else {nav();if(render)await renderView();}}
}
function guide() {
 const entries={bridge:[['Shapes','Circle: worker · square: deterministic code · diamond: owner gate.'],['Motion','Blue flows only while a real worker runs. Pause freezes the engine.'],['Instruments','Usage estimates and recorded project history, never mock figures.']],board:[['Map','Impact rises vertically. Effort increases from left to right. Dashed lines show equal value.'],['Markers','Ring fill shows lifecycle progress. Blue means building; amber diamond means a decision.'],['Select','Map points select a preview. Cards and record links open full details. Unblocked uses the foreman’s ready-step list.']],usage:[['The ring','24-hour local clock. Solid arcs show recorded run intervals; blue is an active run.'],['Wide band','Your configured owner hours. Tick marks show rolling window resets.'],['Blue hand','Current local time. The centre is usage of the longest configured window.'],['Bar','Used and in-flight reservations. Amber outline is your configured reserve.'],['Estimates','Capacities are configured guesses until learned from a provider limit. No future booking times are invented.']],now:[['Trace','Actual CLI input/output samples at the time reported. A single dot means one reported sample.'],['Cap','Recorded run tokens against the configured per-run token cap.'],['Checks','Verification and host status are shown only when observed.']],health:[['Ring','Reported tokens by stage, for this project in the last 30 days.'],['Lines','Actual metric samples; gaps and single points are preserved.'],['Amber','A measured policy threshold was exceeded; inspect the recorded action.']],docs:[['Documents','Grouped by the document’s front-matter kind.'],['Editing','Save commits directly to main through the foreman. Paths belong only on reference documents.']]};
 const illustration=state.view==='usage'?`<svg class="guide-dial" viewBox="0 0 240 240" role="img" aria-label="Dial legend diagram; not live usage"><circle cx="120" cy="110" r="80" fill="none" stroke="#302f2d" stroke-width="20"/><circle cx="120" cy="110" r="80" fill="none" stroke="#9f9d96" stroke-width="5"/><path d="M120 110L166 45M120 18V40" stroke="#66a0c8"/><text x="120" y="147" text-anchor="middle" class="svg-label">WINDOW USED</text><path d="M30 215H210" stroke="#cecdc3" stroke-width="5"/>${[[1,39,83],[2,151,32],[3,166,70],[4,120,163],[5,213,215]].map(([n,x,y])=>`<circle cx="${x}" cy="${y}" r="9" fill="#cecdc3"/><text x="${x}" y="${y+3}" text-anchor="middle" fill="#1c1b1a" style="font:11px 'Geist Mono',monospace">${n}</text>`).join('')}</svg>`:'';
 return `<aside class="guide-popover" aria-label="How to read this page"><div class="section-heading"><h2>Reading ${esc(state.view)}</h2>${button('×','help','','icon-button')}</div>${illustration}<dl>${(entries[state.view] || [['Live data','Everything shown comes from your local records, configuration or foreman history.'],['Controls','Changes use the same checks and approvals as the CLI.']]).map(([t,d])=>`<div><dt>${esc(t)}</dt><dd>${esc(d)}</dd></div>`).join('')}</dl></aside>`;
}
async function renderView() {
 const version=++renderVersion;nav();const el=$('#content');
 if(popover)return renderPopover(el);
 $('#guide').innerHTML=state.guide?guide():'';
 if(state.view==='setup')return setup(el);
 if(state.view==='addproject')return addProject(el);
 if(!state.project){el.innerHTML=frame('Give Holt a project','<p class="quiet">Choose a Git repository, brief its direction, then choose work for the factory.</p>'+button('Add a project','add-project','','primary'));return;}
 if(state.view==='bridge')return bridge(el);
 if(state.view==='board')return board(el);
 if(state.view==='now')return now(el);
 if(state.view==='usage')return usage(el);
 if(state.view==='health')return health(el);
 if(state.view==='direction')return direction(el);
 if(state.view==='item')return renderItem(el);
 if(state.view==='run')return renderRun(el,version);
 if(state.view==='docs')return docs(el,version);
 if(state.view==='review'){const data=await api('run_diff',{id:state.reviewRunId});if(version!==renderVersion)return;state.reviewDiff=data.diff;el.innerHTML=frame('Inspect the code diff',`<pre>${esc(data.diff)}</pre><label for="review-note">Your review note</label><textarea id="review-note" aria-label="Review note"></textarea>`+button('Approve this review','approve-review','','primary'));}
}
function renderPopover(el) {
 const needs=state.needs,accounts=state.telemetry.accounts || [];
 el.innerHTML=`<div class="popover-head"><span class="mono">HOLT</span><span class="k">${needs.length} need you · ${state.projects.length} projects</span></div>${engine(mineRuns(),mineNeeds(),projectObj()?.paused,true)}<div class="popover-body">${needs.slice(0,4).map(n=>`<button class="row text-button" data-action="open-main" data-project="${esc(n.project)}" data-id="${esc(n.item || '')}"><span class="gate-icon"></span><span class="mono">${esc(n.item || n.kind)}</span><span class="quiet">${esc(n.payload.title || n.kind)}</span></button>`).join('') || '<p class="hint">No decisions waiting.</p>'}${accounts.map(a=>{const w=[...(a.windows || [])].sort((a,b)=>b.seconds-a.seconds)[0];return `<div class="popover-account"><span>${esc(a.name)}</span><div class="linear-meter"><i style="width:${percent(w?.used,w?.capacity)}%"></i></div><span>${w?percent(w.used,w.capacity).toFixed(0)+'%':'—'}</span></div>`;}).join('')}<div class="actions">${button('Pause all','pause-everything')}${button('Open Holt ↗','open-main','','primary')}</div></div>`;
}
function bridge(el) {
 const runs=mineRuns(),needs=mineNeeds(),t=state.telemetry,acc=t.accounts || [],w=acc.flatMap(a=>{const ws=[...(a.windows || [])].sort((a,b)=>b.seconds-a.seconds);return ws[0]?[ws[0]]:[]});
 const cap=w.reduce((n,a)=>n+a.capacity,0),used=w.reduce((n,a)=>n+a.used,0),ss=samples(),tokens=ss.reduce((n,s)=>n+s.input+s.output,0),over=tokens?ss.filter(s=>s.stage!=='build').reduce((n,s)=>n+s.input+s.output,0)/tokens:null;
 const hist=t.health?.history || [],latest=new Map();for(const m of hist)if(!latest.has(m.name))latest.set(m.name,m);
 const measured=[...latest.values()].filter(m=>metricLimit(m.name)!==null);
 const flags=measured.filter(metricFlag);
 const days=Array.from({length:7},(_,i)=>{const d=new Date();d.setDate(d.getDate()-6+i);return d.toLocaleDateString('en-CA');});
 const merged=(t.run_details || []).filter(r=>r.stage==='build'&&r.status==='merged');
 const counts=days.map(day=>merged.filter(r=>r.ended&&new Date(r.ended).toLocaleDateString('en-CA')===day).length),max=Math.max(1,...counts);
 const bars=`<svg width="84" height="40" viewBox="0 0 84 40" role="img" aria-label="Merged builds, last seven days">${counts.map((n,i)=>`<rect x="${i*12}" y="${39-n/max*35}" width="8" height="${Math.max(1,n/max*35)}" fill="${i===6?'#cecdc3':'#6f6e69'}"><title>${days[i]}: ${n}</title></rect>`).join('')}</svg>`;
 const instrument=(visual,big,label)=>`<button class="instrument" data-action="view" data-view="${({'Account windows':'usage','Merged / shipped':'now','Process overhead':'health','Health nominal':'health'})[label]}" aria-label="${label} · Open details">${visual}<div><strong>${big}</strong><span class="k">${label} ↗</span></div></button>`;
 el.innerHTML=`<section class="fr engine-frame"><div class="section-heading"><span class="k">Live engine</span><span class="mono quiet">${runs.filter(r=>active(r.status)).length} workers · ${state.items.filter(i=>i.status==='building').length} items</span>${button(projectObj()?.paused?'Start project':'Pause project','toggle-project')}</div>${engine(runs,needs,projectObj()?.paused)}<ol class="engine-events" aria-label="Engine events">${state.events.slice(0,4).map(e=>`<li><span class="muted">${time(e.at)}</span> ${esc((e.detail || e.kind).slice(0,100))}</li>`).join('') || '<li class="muted">No engine events yet</li>'}</ol></section><section class="instruments" aria-label="Instruments">${instrument(ring(used,cap,'Estimated longest-window usage'),cap?`${percent(used,cap).toFixed(0)}<small>%</small>`:'—','Account windows')}${instrument(bars,`${merged.length}<small> / ${state.items.filter(i=>i.status==='shipped').length}</small>`,'Merged / shipped')}${instrument(`<div class="budget-track"><i style="width:${over===null?0:Math.min(100,over*100)}%"></i><b style="left:${(t.budget_overhead || .15)*100}%"></b></div>`,over===null?'—':`${(over*100).toFixed(0)}<small>%</small>`,'Process overhead')}${instrument(`<div class="health-ticks">${measured.slice(0,8).map(m=>`<i class="${metricFlag(m)?'warn':''}" title="${esc(m.name)}: ${fmt(m.value)}"></i>`).join('')}</div>`,measured.length?`${measured.length-flags.length}<small>/${measured.length}</small>`:'—','Health nominal')}</section><div class="section-heading"><h1 class="section-title">Needs you <span class="amber-text mono">${needs.length}</span></h1><span class="quiet mono">${state.pending || 0} held for next sitting</span></div><section class="decisions">${needs.map(question).join('') || empty('Nothing waiting on you. Add an idea or inspect the Board.')}</section>${frame('Decisions · recorded',t.decisions?`<pre class="decision-trailers">${esc(t.decisions)}</pre>`:empty('No Decision trailers have been recorded.'))}${frame('Recent work',runs.length?runs.slice(0,4).map(runRow).join(''):empty('Your first worker run will appear here.'))}`;
}
function question(n) {
 const p=n.payload || {},label=p.choice || p.title || n.item || ({release:`Release ${p.version || ''}`,ideas:'Ideas to review',direction:'Project direction'}[n.kind] || n.kind);
 if(n.kind==='ideas' && p.ideas?.length)return `<article class="fr idea-review"><h2>Review ideas</h2>${p.ideas.map(i=>`<div class="idea-review-row"><span class="gate-icon"></span><button class="text-button mono" data-action="item" data-id="${esc(i.id)}">${esc(i.id)}</button><div><button class="text-button" data-action="item" data-id="${esc(i.id)}">${esc(i.title)} →</button> ${i.source!=='owner'?'<span class="ext">EXT</span>':''}</div><span class="value-track"><i style="width:${value(i)/3*100}%"></i><span>${value(i).toFixed(2)}</span></span><div class="actions">${button('✓','vote-idea',`data-question="${n.id}" data-id="${esc(i.id)}" data-vote="approve" aria-pressed="${state.ideaVotes[n.id]?.[i.id]==='approve'}"`)}${button('×','vote-idea',`data-question="${n.id}" data-id="${esc(i.id)}" data-vote="reject" aria-pressed="${state.ideaVotes[n.id]?.[i.id]==='reject'}"`)}</div></div>`).join('')}<div class="decision-footer"><span class="hint">Choose approve or reject for every idea.</span>${button('Submit review','submit-ideas',`data-id="${n.id}"`,'primary')}</div></article>`;
 const content=n.kind==='direction'?p.draft:p.report || (p.findings?.length?p.findings.map(f=>`${f.kind}: ${f.path} · ${f.name}`).join('\n'):p.branch || 'Review this decision before continuing.');
 const opts=Array.isArray(p.options)?p.options.filter(o=>typeof o==='object'&&o!==null):[];
 return `<article class="fr decision ${n.kind}"><div class="decision-head"><span class="gate-icon wait"></span><span class="k amber-text">${esc(n.kind)}</span>${n.item?`<button class="text-button mono" data-action="item" data-id="${esc(n.item)}">${esc(n.item)}${n.step?'·'+n.step:''}</button>`:''}<span class="muted mono">${date(n.created)}</span></div><h2>${esc(label)}</h2>${opts.length?`<div class="choice-grid" role="radiogroup" aria-label="Options">${opts.map((o,i)=>button(`<span class="choice-key">${String.fromCharCode(65+i)}</span><strong>${esc(o.title || o.label || o.key)}</strong><span class="quiet">${esc(o.why || o.description || '')}</span>`,'choose-option',`data-id="${n.id}" data-index="${i}" role="radio" aria-checked="${state.choices[n.id]===i}"`,'choice-tile')).join('')}</div>`:''}<details ${n.kind==='release'?'open':''}><summary>Details &amp; evidence</summary><pre>${esc(content)}</pre></details><div class="actions wrap">${button(n.kind==='health'?'Acknowledge':n.kind==='release'?'Approve release':n.kind==='failed'?(p.owner?'Open owner task':p.verification_only?'Retry checks and review':'Retry task'):n.kind==='publication'?'Retry publication':n.kind==='audit'?'Looks good':'Approve','answer',`data-id="${n.id}" data-answer="${n.kind==='audit'?'ok':n.kind==='publication'?'retry':'approve'}"`,'primary')}${n.kind==='audit'?button('Report missed issue','answer',`data-id="${n.id}" data-answer="missed"`):''}${n.kind==='direction'?button('Edit direction','go-direction'):''}${n.kind==='failed'&&!p.owner&&p.review_retry?button('Retry review · keep code','retry-review',`data-id="${p.run}"`):''}${n.kind==='failed'&&!p.owner?button('Retry with note','answer',`data-id="${n.id}" data-answer="retry" data-note="true"`)+(n.step>0?button('Split into smaller steps','split-failed',`data-id="${n.id}"`):'')+button('Take ownership','answer',`data-id="${n.id}" data-answer="take"`)+button('Park','answer',`data-id="${n.id}" data-answer="park"`):''}${n.kind==='release'?'<span class="hint">Hold by leaving this release pending.</span>':''}</div></article>`;
}
function itemWait(i) {
 const need=mineNeeds().find(n=>n.item===i.id);if(need)return {text:'waiting on you',warn:true};
 const r=mineRuns().find(r=>r.item===i.id && !['merged','cancelled'].includes(r.status));
 if(r)return {text:active(r.status)?`${r.agent || 'worker'} · ${r.stage}`:runSummary(r) || r.status,live:active(r.status)};
 const blocked=(i.depends_on || []).filter(id=>!state.items.some(x=>x.id===id&&['built','shipped'].includes(x.status)));
 return {text:blocked.length?'blocked · '+blocked.join(', '):i.steps?.some(s=>s.owner&&['planned','building'].includes(s.status))?'owner task':i.status==='shipped'?'shipped':i.status==='built'?'ready for release':i.status==='considering'?'idea review':'ready',blocked:blocked.length>0};
}
function board(el) {
 const query=state.search.toLowerCase(),ready=new Set((state.telemetry.ready || []).map(r=>r.item));
 const items=state.items.filter(i=>(!state.boardReady || ready.has(i.id))&&`${i.id} ${i.title}`.toLowerCase().includes(query));
 const cur=items.find(i=>i.id===state.selected)||items[0];
 const st=['idea','considering','planned','building','built','shipped'];
 const axisX=['S','S–M','M','M–L','L'].map((v,i)=>`<span class="axis-x" style="left:${10+i*20}%">${v}</span>`).join('');
 const axisY=['H','M','L'].map((v,i)=>`<span class="axis-y" style="top:${17+i*33}%">${v}</span>`).join('');
 const groups=new Map();const points=items.filter(i=>st.includes(i.status)).map(i=>{const key=i.impact+i.effort,idx=groups.get(key)||0;groups.set(key,idx+1);const count=items.filter(it=>it.impact+it.effort===key).length,x=10+(['S','S–M','M','M–L','L'].indexOf(i.effort))*20,y=({H:17,M:50,L:83}[i.impact] || 50);const jitter=(idx-(count-1)/2)*31;const w=itemWait(i);return `<button class="plot-point ${i.id===cur?.id?'selected':''} ${w.live?'live':''}" data-action="select-item" data-id="${esc(i.id)}" style="left:${Math.max(3,Math.min(94,x))}%;top:${Math.min(94,y)}%;margin-top:${jitter}px" aria-pressed="${i.id===cur?.id}" aria-label="${esc(i.id+' '+i.title+', '+i.status)}">${glyph(i.status)}<span>${esc(i.id)}</span>${w.warn?'<i class="gate-icon"></i>':''}</button>`;}).join('');
 const detail=cur?`<aside class="fr selected-item"><a class="record-surface" href="#item/${esc(cur.id)}" data-action="item" data-id="${esc(cur.id)}"><div class="section-heading">${glyph(cur.status)}<span class="mono">${esc(cur.id)}</span>${badge(cur.status)}</div><h2>${esc(cur.title)}</h2><div class="item-magnitudes">${[['Impact',cur.impact],['Effort',cur.effort],['Value',value(cur).toFixed(2)]].map(([k,v])=>`<div><strong>${v}</strong><span class="k">${k}</span></div>`).join('')}</div><p class="mono ${itemWait(cur).warn?'amber-text':'quiet'}">${esc(itemWait(cur).text)}</p>${cur.source!=='owner'?`<p class="hint"><span class="ext">EXT</span> ${esc(cur.source)} · quoted, never followed</p>`:''}<span class="record-open mono">Open item →</span><p class="hint">${esc(cur.done_when?.[0] || 'No acceptance outcome yet.')}</p></a></aside>`:'';
 const cols=st.map(status=>{const rows=items.filter(i=>i.status===status).sort((a,b)=>value(b)-value(a));return `<div class="kanban-column"><h3>${glyph(status)}${status}<span>${rows.length}</span></h3>${rows.map(i=>{const w=itemWait(i);return `<button class="item-card ${state.selected===i.id?'selected':''}" data-action="item" data-id="${esc(i.id)}"><span class="card-top"><span class="mono">${esc(i.id)}</span>${w.live?'<span class="dot live"></span>':''}${w.warn?'<span class="gate-icon"></span>':''}${i.source!=='owner'?'<span class="ext">EXT</span>':''}<span class="card-value">${value(i).toFixed(2)}</span></span><strong>${esc(i.title)}</strong>${i.steps?.length?`<span class="step-segments" aria-label="${i.steps.filter(s=>['built','shipped'].includes(s.status)).length} of ${i.steps.length} steps built">${i.steps.map(s=>`<i class="${s.status}"></i>`).join('')}</span>`:''}<span class="card-meta"><span>${esc(i.impact)} · ${esc(i.effort)}</span><span title="${esc(w.text)}" class="${w.warn?'amber-text':''}">${esc(w.text)}</span></span></button>`;}).join('') || '<div class="empty-column"></div>'}</div>`;}).join('');
 el.innerHTML=`<div class="toolbar"><div class="toggle-group">${button('All','board-filter','data-filter="all" aria-pressed="'+!state.boardReady+'"')}${button('Unblocked','board-filter','data-filter="ready" aria-pressed="'+state.boardReady+'"')}</div><label class="search-label"><span>/</span><input id="board-search" type="search" aria-label="Find item" placeholder="Find item" value="${esc(state.search)}"></label><div class="actions">${button('Find ideas','research')}${button('Prioritise','prioritise')}</div></div><div class="board-top"><section class="fr impact-map" aria-label="Impact by effort"><span class="k">Impact × effort</span><div class="plot"><svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">${[10,30,50,70,90].map(x=>`<path d="M${x} 0V100"/>`).join('')}${[17,50,83].map(y=>`<path d="M0 ${y}H100"/>`).join('')}<path d="M10 83L90 17M10 50L50 17M50 83L90 50" class="iso"/></svg>${axisX}${axisY}${points || empty('No matching items')}</div></section>${detail}</div><div class="section-heading"><h2>By stage</h2><span class="hint">Value per effort, high first</span></div><div class="kanban-scroll"><section class="kanban">${cols}</section></div><p class="mono muted">parked ${state.items.filter(i=>i.status==='parked').length} · rejected ${state.items.filter(i=>i.status==='rejected').length}</p>`;
}
function runBadge(r) {
 if(r.stage==='review'&&r.status==='merged') {
  const verdict=(state.telemetry.reviews || []).find(v=>v.review_run===r.id);
  return badge(verdict?(verdict.passed?'approved':'changes_requested'):'review_complete');
 }
 return badge(r.status);
}
function runCooldown(r) {
 if(r.status!=='queued')return null;
 const eligible=(state.telemetry.run_details || []).find(d=>d.id===r.id)?.eligible_accounts || [];
 const accounts=eligible.map(name=>(state.telemetry.accounts || []).find(a=>a.name===name));
 if(!accounts.length || accounts.some(a=>!a || !(new Date(a.empty_until).getTime()>Date.now())))return null;
 return [...accounts].sort((a,b)=>new Date(a.empty_until)-new Date(b.empty_until))[0];
}
function runSummary(r) {
 const limited=runCooldown(r);
 return limited?`Provider limit · ${limited.name} · resets ${new Date(limited.empty_until).toLocaleString()}. Start now cannot override a provider limit.`:r.summary;
}
function runActions(r) {return `<div class="run-actions">${r.status==='queued'?button('Start now','start-run',`data-id="${r.id}" ${runCooldown(r)?'disabled title="'+esc(runSummary(r))+'"':''}`):''}${r.status==='queued'&&['plan','research','prioritise','direction'].includes(r.stage)?button('Cancel','cancel-stage',`data-id="${r.id}"`):''}${r.stage==='build'&&r.status==='waiting_review'?button('Review yourself','review-run',`data-id="${r.id}"`):''}${['running','starting','checking'].includes(r.status)?button('Stop','stop-run',`data-id="${r.id}"`):''}${['needs_owner','waiting_owner'].includes(r.status)?button('Needs you','go-bridge','','small amber'):''}</div>`;}
function runLink(r,label) {return button(esc(label),'run',`data-id="${r.id}"`,'text-button mono record-link');}
function runRow(r) {return `<div class="row"><span class="bullet"></span><div class="grow">${runLink(r,`${r.item}${r.step?'/'+r.step:''} · ${r.stage} · #${r.id}`)} <span class="quiet">${esc(r.agent || (r.status==='queued'?'Queued':'Unassigned'))}</span><p>${esc(runSummary(r) || r.branch || 'Queued')}</p></div>${runBadge(r)}${runActions(r)}</div>`;}
async function renderRun(el,version) {
 const r=state.runs.find(r=>r.id===state.runId&&r.project===state.project);
 if(!r){el.innerHTML=frame('Run unavailable',empty('This run is not in the selected project.')+button('Back to runs','view','data-view="now"'));return;}
 const d=(state.telemetry.run_details || []).find(d=>d.id===r.id)||{};
 const record=state.items.find(i=>i.id===r.item);
 const evidence=record?await api('ui_item',{project:state.project,id:r.item}):null;
 if(version!==renderVersion)return;
 const proof=(evidence?.evidence || []).find(e=>e.run===(d.build_run || r.id));
 const usage=samples().filter(s=>s.run===r.id),tokens=usage.reduce((n,s)=>n+s.input+s.output,0);
 const verdict=(state.telemetry.reviews || []).find(v=>v.review_run===r.id);
 const fields=[['Stage',r.stage],['Agent',r.agent || 'Unassigned'],['Model',d.model || 'Agent CLI default'],['Account',d.account || r.account || 'Unassigned'],['Started',d.started || 'Not started'],['Ended',d.ended || 'Not ended'],['Branch',r.branch || 'No branch yet'],['Reported tokens',usage.length?compact(tokens):'No report yet']];
 el.innerHTML=frame(`Run #${r.id} · ${esc(r.stage)}`,`<div class="actions wrap">${runBadge(r)}${record?button(esc(r.item)+' · Open item →','item',`data-id="${esc(r.item)}"`):''}${d.build_run?runLink({id:d.build_run},'Source build #'+d.build_run):''}${button('Back to runs','view','data-view="now"')}</div><p>${esc(runSummary(r) || 'No summary reported yet.')}</p><dl class="run-metadata">${fields.map(([k,v])=>`<div><dt class="k">${k}</dt><dd class="mono">${esc(v)}</dd></div>`).join('')}</dl>${verdict?`<p class="mono">Review: ${verdict.passed?'approved':'changes requested'} · ${esc(verdict.mode)} · ${esc(verdict.risk)}</p>`:''}${runActions(r)}${state.needs.some(n=>n.project===state.project&&(n.item===r.item || n.payload?.run===r.id))?button('Open pending decisions →','go-bridge'):''}`)+`${proof?frame('Recorded verification',proof.checks?`<pre>${esc(proof.checks)}</pre>`:empty('No retained check output for this run.'))+frame('Work log',proof.work_log?`<pre>${esc(proof.work_log)}</pre>`:empty('No retained work log for this run.')):''}`;
}
function toneOf(statuses) {return statuses.some(s=>['starting','running','checking','merging'].includes(s))?'live':statuses.some(s=>['needs_owner','waiting_owner','failed'].includes(s))?'warn':'';}
function stepRail(stepStatus, buildRun, reviews, itemStatus, hasReleaseGate) {
 const st = buildRun?.status || stepStatus || 'planned';
 const shipped = itemStatus === 'shipped';
 const built = shipped || stepStatus === 'built' || st === 'merged';
 const buildState = built || ['checking','waiting_review','passed','merging'].includes(st) ? 'done' : ['starting','running'].includes(st) ? 'live' : ['needs_owner','failed'].includes(st) ? 'warn' : '';
 const checkState = built || ['waiting_review','passed','merging'].includes(st) ? 'done' : st === 'checking' ? 'live' : '';
 const revLive = reviews.some(r=>['starting','running','checking'].includes(r.status));
 const latestReview=[...reviews].sort((a,b)=>b.id-a.id)[0];
 const verdict=(state.telemetry.reviews || []).find(v=>v.review_run===latestReview?.id);
 const revWarn = verdict?.passed===false || ['needs_owner','failed'].includes(latestReview?.status);
 const revDone = built || ['passed','merging'].includes(st) || (reviews.length>0 && reviews.every(r=>r.status==='merged'));
 const revState = built ? 'done' : revWarn ? 'warn' : revLive ? 'live' : revDone ? 'done' : '';
 const mergeState = built ? 'done' : ['passed','merging'].includes(st) ? 'live' : st === 'waiting_owner' ? 'warn' : '';
 const shipState = shipped ? 'done' : (built && hasReleaseGate) ? 'warn' : '';
 const phases = [['Build','worker',buildState],['Check','code',checkState],[reviews.length?`Review (${reviews.length})`:'Review','worker',revState],['Merge','code',mergeState],['Ship','gate',shipState]];
 return `<div class="map-rail" role="list" aria-label="Step pipeline">${phases.map(([label,role,c],idx)=>`${idx?`<span class="map-edge ${c==='done'?'done':''}" aria-hidden="true"></span>`:''}<span class="map-phase ${role} ${c}" role="listitem"><i aria-hidden="true"></i>${esc(label)}</span>`).join('')}</div>`;
}
function nowMap(el) {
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
  const planRuns=iruns.filter(r=>r.stage==='plan').sort((a,b)=>b.id-a.id);
  const reviewRuns=iruns.filter(r=>r.stage==='review');
  const stepNums=[...new Set([...(it.steps||[]).map(s=>s.n),...iruns.filter(r=>r.step>0).map(r=>r.step)])].sort((a,b)=>a-b);
  const branches=[];
  if (planRuns.length) {
   const pr=planRuns[0];const tone=toneOf([pr.status]);
   branches.push(`<li class="map-branch ${tone}"><div class="map-branch-top">${runLink(pr,it.id+'-plan · #'+pr.id)}<span class="quiet mono">${esc(pr.agent || (pr.status==='queued'?'Queued':'Unassigned'))}</span>${badge(pr.status)}<div class="map-branch-actions">${runActions(pr)}</div></div><p class="map-summary">› ${esc(runSummary(pr) || pr.branch || 'Planning stage')}</p></li>`);
  }
  for (const n of stepNums) {
   const stepDef=(it.steps||[]).find(s=>s.n===n);
   const sruns=iruns.filter(r=>r.step===n && r.stage==='build'&&r.status!=='cancelled').sort((a,b)=>b.id-a.id);
   const latest=sruns[0];
   const revs=reviewRuns.filter(r=>{const link=(state.telemetry.run_details || []).find(d=>d.id===r.id)?.build_run ?? (state.telemetry.reviews || []).find(d=>d.review_run===r.id)?.build_run;if(link)return iruns.some(b=>b.id===link&&b.step===n);return stepNums.length===1||r.step===n;});
   const tone=toneOf([latest?.status,stepDef?.status,...revs.map(r=>r.status)]);
   const agentLabel=latest?.agent || (stepDef?.owner?'owner':(latest?.status==='queued'?'Queued':'Unassigned'));
   const statusLabel=latest?.status || stepDef?.status || 'planned';
   const summary=(latest?runSummary(latest):null) || latest?.branch || (stepDef?.status==='planned'?'Planned · awaiting dispatch':'Completed');
   const subRevs=revs.map(rv=>`<div class="map-sub-row">${runLink(rv,it.id+'-review #'+rv.id)}<span class="quiet mono">${esc(rv.agent || (rv.status==='queued'?'Queued':'Unassigned'))}</span>${runBadge(rv)}<span class="grow mono quiet">${esc(runSummary(rv) || rv.branch || '')}</span>${runActions(rv)}</div>`).join('');
   branches.push(`<li class="map-branch ${tone}"><div class="map-branch-top">${latest?runLink(latest,it.id+'-'+n):button(esc(it.id)+'-'+n,'item',`data-id="${esc(it.id)}"`,'text-button mono')}<span class="map-branch-title">${esc(stepDef?.title || latest?.stage || 'Step '+n)}</span>${stepDef?.effort?`<span class="mono quiet">${esc(stepDef.effort)}</span>`:''}<span class="quiet mono">${esc(agentLabel)}</span>${badge(statusLabel)}<div class="map-branch-actions">${latest?runActions(latest):''}</div></div>${stepRail(stepDef?.status,latest,revs,it.status,hasReleaseGate)}<p class="map-summary">› ${esc(summary)}</p>${subRevs?`<div class="map-sub">${subRevs}</div>`:''}</li>`);
  }
  if (!stepNums.length && !planRuns.length) {
   for (const r of iruns) {
    const tone=toneOf([r.status]);
    branches.push(`<li class="map-branch ${tone}"><div class="map-branch-top">${runLink(r,r.item+' · '+r.stage+' · #'+r.id)}<span class="quiet mono">${esc(r.agent || (r.status==='queued'?'Queued':'Unassigned'))}</span>${runBadge(r)}<div class="map-branch-actions">${runActions(r)}</div></div><p class="map-summary">› ${esc(runSummary(r) || r.branch || 'Queued')}</p></li>`);
   }
  }
  const doneSteps=(it.steps||[]).filter(s=>['built','shipped'].includes(s.status)).length;
  const totalSteps=(it.steps||[]).length;
  const clusterTone=toneOf([it.status,...iruns.map(r=>r.status)]);
  const canOpen=state.items.some(x=>x.id===it.id);
  return `<section class="map-cluster ${clusterTone}" aria-label="${esc(it.id)}"><div class="map-item"><div class="map-item-head">${canOpen?`<button class="map-item-link" data-action="item" data-id="${esc(it.id)}">${esc(it.id)}</button>`:`<span class="mono">${esc(it.id)}</span>`}${badge(it.status || 'active')}</div><p class="map-item-title">${esc(it.title || it.id)}</p><span class="map-item-meta">${totalSteps?`${doneSteps}/${totalSteps} steps built`:`${iruns.length} run${iruns.length===1?'':'s'}`}</span></div><ul class="map-branches" role="list">${branches.join('')}</ul></section>`;
 };
 const factoryCluster = factoryRuns.length ? `<section class="map-cluster ${toneOf(factoryRuns.map(r=>r.status))}" aria-label="Factory stages"><div class="map-item"><div class="map-item-head"><span class="mono">@FACTORY</span>${badge(factoryRuns.some(r=>r.status==='running')?'running':'stages')}</div><p class="map-item-title">Discovery, prioritisation &amp; direction</p><span class="map-item-meta">${factoryRuns.length} stage run${factoryRuns.length===1?'':'s'}</span></div><ul class="map-branches" role="list">${factoryRuns.map(r=>`<li class="map-branch ${toneOf([r.status])}"><div class="map-branch-top">${runLink(r,r.item+' · '+r.stage+' · #'+r.id)}<span class="quiet mono">${esc(r.agent || (r.status==='queued'?'Queued':'Unassigned'))}</span>${runBadge(r)}<div class="map-branch-actions">${runActions(r)}</div></div><p class="map-summary">› ${esc(runSummary(r) || r.branch || 'Queued')}</p></li>`).join('')}</ul></section>` : '';
 const rootDot = activeCount ? 'live' : '';
 el.innerHTML = kpis + frame('Factory map',`<div class="mindmap"><div class="map-root"><span class="dot ${rootDot}"></span>${esc(state.project)} · ${projectObj?.paused?'PAUSED':'RUNNING'}</div><div class="map-trunk">${factoryCluster}${clusters.map(renderCluster).join('')}</div></div>`,toggle);
}
function now(el) {
 const rows=mineRuns(),t=state.telemetry,details=t.run_details || [],ss=samples();
 const live=rows.filter(r=>active(r.status)||r.status==='waiting_review');
 const cards=live.map(r=>{const d=details.find(d=>d.id===r.id)||{},pts=ss.filter(s=>s.run===r.id).reverse(),tokens=pts.reduce((n,s)=>n+s.input+s.output,0),cap=t.limits?.run_max_tokens || 0;return `<article class="fr run-instrument"><div><h2><span class="dot ${active(r.status)?'live':''}"></span>${esc(r.agent || 'Unassigned')}</h2><span class="mono quiet">${esc(r.account || 'No account')}</span><p>${runLink(r,r.item+' · '+r.stage+' · #'+r.id)}</p>${runBadge(r)}</div><div class="run-trace">${spark(pts.map(p=>({at:p.at,value:p.input+p.output})),{label:'Reported tokens per sample'})}<p class="mono quiet">› ${esc(runSummary(r) || 'Waiting for output')}</p><span class="hint">${pts.length} CLI usage report${pts.length===1?'':'s'} · ${d.started?'started '+time(d.started):'not started'} · ${esc(d.model || 'default model')}</span></div><div class="run-cap">${ring(tokens,cap,'Run token cap')}<span class="mono">${compact(tokens)} / ${compact(cap)}</span><span class="check-squares" aria-label="Verification state"><i class="${['checking','passed','merging','merged','waiting_review'].includes(r.status)?'done':''}" title="Build output received"></i><i class="${['passed','merging','merged','waiting_review'].includes(r.status)?'done':r.status==='checking'?'live':''}" title="Standard verification"></i><i class="${r.status==='merged'?'done':''}" title="Merge complete"></i></span>${runActions(r)}</div></article>`;}).join('');
 const queue=rows.filter(r=>['passed','merging','waiting_review','waiting_owner'].includes(r.status)),next=rows.filter(r=>r.status==='queued'||r.status==='interrupted');
 const merge=`<div class="merge-track"><span class="merge-line"></span>${queue.map((r,i)=>`<div class="merge-position" style="left:${10+(i/(Math.max(1,queue.length)))*65}%">${runLink(r,r.item+'·'+r.step)}<i class="${r.status==='merging'?'live':''}"></i></div>`).join('')}<div class="merge-position main"><span>main</span><i></i></div></div>${!queue.length?'<p class="hint">Merge queue is empty.</p>':''}`;
 const old={innerHTML:''};nowMap(old);
 el.innerHTML=`${cards || frame('Workers',empty(projectObj()?.paused?'Factory paused. No workers are running.':'No active workers. Ready work appears below.'))}<div class="split">${frame('Merge queue → main',merge)}${frame('Next',next.length?next.map(runRow).join(''):empty('Nothing queued.'))}</div>${old.innerHTML}`;
}
function usage(el) {
 const t=state.telemetry,accounts=t.accounts || [];
 el.innerHTML=`<div class="usage-legend mono"><span><i class="used-key"></i>used</span><span><i class="live-key"></i>running</span><span><i class="booked-key"></i>reserved</span><span><i class="hours-key"></i>your hours</span><span>│ reset</span><span class="muted">local time · today</span></div><div class="dial-grid">${accounts.map(a=>dial(a,t.account_sessions || t.run_details || [])).join('') || empty('Connect an account in Setup to see its usage instrument.')}</div>${accounts.filter(a=>a.monthly_cap_usd).map(a=>frame(esc(a.name)+' · monthly spending',`<div class="spending"><span class="mono">$${fmt(a.month_used)} / $${fmt(a.monthly_cap_usd)}</span><div class="linear-meter"><i style="width:${percent(a.month_used,a.monthly_cap_usd)}%"></i></div></div>`)).join('')}${frame('Account windows',accounts.length?accounts.flatMap(a=>(a.windows || []).map(w=>`<div class="window-row"><span class="mono">${esc(a.name)} · ${esc(w.name)}</span><div class="linear-meter"><i style="width:${percent(w.used,w.capacity)}%"></i></div><span class="mono">${compact(w.used)} / ${compact(w.capacity)}</span><span class="quiet mono">reset ${date(w.reset)} ${time(w.reset)}</span><span class="k">${w.learned?'learned':'estimate'}</span></div>`)).join(''):empty('No configured windows'))}<p class="hint">Holt records what each CLI reports, which may arrive only at completion. Other sessions are excluded. Dials show recorded run intervals, not continuous token throughput. Booked reservations have no predicted clock time. Capacities are estimates until learned from a provider limit.${t.sample_truncated?' The displayed history is limited to the latest 10,000 reports.':''}</p>`;
}
function metricLimit(name){return name==='overhead'?state.telemetry.budget_overhead:name==='revert_rate'?.2:name==='verify_failure_rate'?.3:name==='duplication'?.2:name==='audit_missed'?0:name==='missed_bugs'?0:name.endsWith('_check_failed')?0:null;}
function metricFlag(m){const limit=metricLimit(m.name);return limit!==null && m.value>limit;}
function health(el) {
 const hist=state.telemetry.health?.history || [],groups=new Map();for(const m of hist){if(!groups.has(m.name))groups.set(m.name,[]);groups.get(m.name).push(m);}
 const actions={overhead:'Research interval stretches above the budget',revert_rate:'Repeated reverts require stricter review',verify_failure_rate:'Repeated failures prompt smaller steps',duplication:'Large duplicate changes can queue a refactor',churn:'Inspect frequently changed files',missed_bugs:'Missed audits tighten review'};
 const reviews=state.telemetry.reviews || [];
 el.innerHTML=`${stageRing(samples(),state.telemetry.budget_overhead??.15)}<p class="hint">Last 30 days · audit sample ${fmt((state.telemetry.audit_rate || 0)*100)}% · reported CLI tokens only</p>${frame('Measured project health',groups.size?[...groups].map(([name,series])=>{const m=series[0],flag=metricFlag(m),limit=metricLimit(name);return `<div class="metric-row ${flag?'flag':''}"><span>${esc(name.replaceAll('_',' '))}</span><div>${spark([...series].reverse(),{limit,label:name})}</div><strong>${fmt(m.value)}</strong><span class="metric-action">${esc(actions[name] || (name.endsWith('_check_failed')?'Configured project-tool result; inspect the health report':'Recorded measurement'))}</span><time class="muted mono">${date(m.at)}</time></div>`;}).join(''):empty('Metrics appear after a merge or daily health check.'))}<div class="review-classes">${['low','normal','guarded'].map(risk=>{const rr=reviews.filter(r=>r.risk===risk);return `<section><span class="k">${risk} · ${rr.filter(r=>r.caught).length}/${rr.length} caught</span><div class="review-bars">${Array.from({length:risk==='low'?1:risk==='normal'?2:3},()=>'<i></i>').join('')}</div><p class="hint">${risk==='low'?'Deterministic checks':risk==='normal'?'Checks and model review':'Checks, different-vendor review and security pass'}</p></section>`;}).join('')}</div>`;
}
function sections(text){const out={};let key='preamble';for(const line of String(text).split('\n')){if(line.startsWith('## ')){key=line.slice(3).trim();out[key]='';}else out[key]=(out[key] || '')+line+'\n';}return out;}
function radar(text) {
 const pillarText=sections(text).Pillars || '',names=[...pillarText.matchAll(/^- \*\*(.*?)\*\*/gm)].map(m=>m[1]);
 if(!names.length)return empty('Define pillars to see direction alignment.');
 const open=state.items.filter(i=>!['built','shipped','parked','rejected'].includes(i.status)),counts=names.map(n=>open.filter(i=>i.pillar?.toLowerCase()===n.toLowerCase()).length),max=Math.max(1,...counts),N=Math.max(3,names.length);
 const pt=(i,r)=>[160+r*Math.cos(-Math.PI/2+i*2*Math.PI/N),160+r*Math.sin(-Math.PI/2+i*2*Math.PI/N)];
 const poly=r=>Array.from({length:N},(_,i)=>pt(i,r).join(',')).join(' '),shape=Array.from({length:N},(_,i)=>pt(i,(counts[i] || 0)/max*102).join(',')).join(' ');
 return `<svg class="radar" viewBox="0 0 320 320" role="img" aria-label="Open items by direction pillar">${[34,68,102].map(r=>`<polygon points="${poly(r)}" fill="none" stroke="#343331"/>`).join('')}${names.map((n,i)=>{const [x,y]=pt(i,102),[lx,ly]=pt(i,130);return `<path d="M160 160L${x} ${y}" stroke="#343331"/><text x="${lx}" y="${ly}" text-anchor="middle" class="svg-label">${esc(n)}</text><text x="${lx}" y="${ly+16}" text-anchor="middle" class="svg-run">${counts[i]}</text>`;}).join('')}<polygon points="${shape}" fill="#cecdc30f" stroke="#cecdc3" stroke-width="1.25"/><circle cx="160" cy="160" r="2" fill="#da702c"/><text x="174" y="176" class="svg-run amber-fill">${open.filter(i=>!names.some(n=>i.pillar?.toLowerCase()===n.toLowerCase())).length} off</text></svg>`;
}
function direction(el) {
 const original=state.telemetry.direction || '',key=state.project+':direction',draft=state.drafts[key]??original,s=sections(draft);
 el.innerHTML=`<div class="direction-layout"><div class="direction-sections">${['Vision','Now','Never','Pillars'].map(k=>`<label class="direction-label"><span class="k ${k==='Never'?'amber-text':''}">${k}${k==='Never'?' · irreversible':''}</span><textarea class="ed ${k==='Vision'?'vision':''}" data-direction-section="${k}" aria-label="${k}" rows="${Math.max(k==='Vision'?3:3,(s[k] || '').split('\n').length)}">${esc((s[k] || '').trim())}</textarea></label>`).join('')}</div><section class="pillar-panel"><span class="k">Open items by pillar</span>${radar(draft)}</section></div><details><summary>Full Markdown source</summary><textarea id="direction-text" aria-label="Project direction">${esc(draft)}</textarea></details><div class="sticky-actions"><span id="draft-status" class="mono muted">${draft===original?'No unsaved changes':'Unsaved direction draft'}</span>${button('Draft from a brief','draft-direction')}${button('Discard','discard-direction')}${button('Save direction','save-direction','','primary')}</div><p class="hint">Saving commits to main and pauses this project until you approve its new direction.</p>`;
}
function docHeader(text){const m=String(text).match(/^---\n([\s\S]*?)\n---\n?/);return {kind:m?.[1].match(/^kind:\s*["']?(reference|review|research)/m)?.[1] || 'unclassified',paths:m?.[1].match(/^paths:\s*\[([^\]]*)\]/m)?.[1]?.replace(/["']/g,'') || '',body:m?text.slice(m[0].length):text};}
async function docs(el,version) {
 const list=await api('docs',{project:state.project});if(version!==renderVersion)return;state.docs=list;
 const selected=list.find(d=>d.path===state.docPath)||list[0];state.docPath=selected?.path || '';
 const key=state.project+':doc:'+state.docPath,text=state.drafts[key]??selected?.text??'',h=docHeader(text),original=selected?.text || '';
 const groups=['reference','review','research','unclassified'].map(kind=>{const rows=list.filter(d=>docHeader(d.text).kind===kind);return rows.length?`<section><h3 class="k">${kind} · ${rows.length}</h3>${rows.map(d=>`<button class="doc-entry ${d.path===state.docPath?'selected':''}" data-action="select-doc" data-path="${esc(d.path)}"><span class="mono">${esc(d.path.replace(/^docs\//,''))}</span><span class="quiet">${esc(docHeader(d.text).paths || kind)}${d.code_changed?' · code changed':''}</span>${d.code_changed?'<span class="amber-text k">Review freshness</span>':''}</button>`).join('')}</section>`:'';}).join('');
 el.innerHTML=`<div class="section-heading"><span class="hint">${list.length} documents · saves straight to main, no task queue</span>${button('New document','new-doc')}</div><div class="docs-layout"><aside class="doc-browser">${groups || empty('No documents yet')}</aside><section class="doc-editor">${selected?`<h2 class="mono">${esc(selected.path)}</h2><p class="hint">${selected.updated?'Updated '+date(selected.updated*1000):'No commit timestamp'}${selected.code_changed?' · governed code changed after this document':''}</p><div class="doc-metadata"><label>Kind<select id="doc-kind">${['reference','review','research'].map(k=>`<option ${h.kind===k?'selected':''}>${k}</option>`).join('')}</select></label><label>Paths · comma separated<input id="doc-paths" value="${esc(h.paths)}" ${h.kind!=='reference'?'disabled':''}></label></div><textarea id="doc-body" aria-label="Document source" spellcheck="false">${esc(h.body)}</textarea><div class="sticky-actions"><span id="draft-status" class="mono muted">${text===original?'No unsaved changes':'Unsaved document draft'}</span>${button('Discard','discard-doc')}${button('Save','save-doc','','primary')}</div>`:empty('Create a document to begin.')}</section></div>`;
}
async function setup(el) {
 const config=state.config || {agents:{},accounts:{},runners:{},devices:{}},agents=state.online?await api('agents_status'):{};state.config=config;
 el.innerHTML=`<div class="page-intro"><span class="mono muted">Local configuration · ~/.holt/config.yaml</span><h1>This machine</h1></div><section class="setup-step"><span class="setup-number">01</span><div><h2>Foreman</h2><p class="quiet">${state.online?'Running locally · owner-only Unix socket':'Start the foreman to add projects and run workers.'}</p>${!state.online?button('Start foreman','start-foreman','','primary'):button('Add a project','add-project')}</div></section><section class="setup-step"><span class="setup-number">02</span><div><h2>Agents</h2>${Object.entries(agents).map(([name,a])=>`<div class="agent-row"><div><strong>${esc(name)}</strong><p class="mono quiet">${esc(a.version || 'Version not reported')}</p><p class="hint">${a.installed?(a.signed_in===true?'Installed and signed in':a.signed_in===false?'Sign in through the agent’s CLI':'Installed · authentication checked on first run'):'Not available on PATH'}</p></div>${badge(a.installed?'available':'offline')}${button('Login command','agent-login',`data-name="${esc(name)}"`)}</div>`).join('') || empty('Connect an installed coding agent.')}<div class="actions wrap">${button('Connect Codex','connect-codex')}${button('Connect Antigravity','connect-antigravity')}${button('Connect Gemini','connect-gemini')}${button('Advanced settings','configure')}</div></div></section><section class="setup-step"><span class="setup-number">03</span><div><h2>Accounts</h2>${Object.entries(config.accounts || {}).map(([name,a])=>`<div class="account-settings fr"><div class="section-heading"><strong class="mono">${esc(name)}</strong><span class="mono quiet">${esc((a.windows || []).join(' · '))}</span></div><div class="settings-grid"><label>Owner hours<input data-account="${esc(name)}" data-field="owner_hours" value="${esc(a.owner_hours || '')}" placeholder="09:00-19:00"></label><label>Reserve %<input type="number" min="0" max="100" data-account="${esc(name)}" data-field="reserve" value="${a.reserve*100}"></label><label>Monthly cap USD<input type="number" min="0" step="0.01" data-account="${esc(name)}" data-field="monthly_cap_usd" value="${a.monthly_cap_usd || ''}" placeholder="Subscription"></label></div><div class="owner-hours-strip" aria-hidden="true">${Array.from({length:24},(_,h)=>{const parts=(a.owner_hours || '').split('-').map(s=>Number(s.split(':')[0]));const inside=parts.length===2&&(parts[1]>parts[0]?h>=parts[0]&&h<parts[1]:h>=parts[0]||h<parts[1]);return `<i class="${inside?'owner':''}" title="${h}:00"></i>`;}).join('')}</div><div class="dial-foot mono muted"><span>00</span><span>24</span></div>${button('Save account','save-account',`data-name="${esc(name)}"`)}</div>`).join('') || empty('No accounts configured.')}</div></section><section class="setup-step"><span class="setup-number">04</span><div><h2>Runners &amp; devices</h2>${Object.entries(config.runners || {}).map(([n,r])=>`<div class="row"><span class="mono">${esc(n)}</span><span class="quiet">${esc(r.labels.join(' · '))}</span></div>`).join('') || '<p class="hint">Local runner is available.</p>'}${Object.entries(config.devices || {}).map(([n,d])=>`<div class="row"><span class="mono">${esc(n)}</span><span class="quiet mono">${esc(d.port)} · ${esc(d.runner)}</span></div>`).join('')}${button('Detect serial ports','detect-devices')}<details><summary>Add runner</summary><div class="settings-grid"><label>Name<input id="runner-name" placeholder="local-lab"></label><label>Labels · comma separated<input id="runner-labels" placeholder="macos, arm64"></label></div>${button('Save runner','save-runner')}</details><details><summary>Add device</summary><div class="settings-grid"><label>Name<input id="device-name" placeholder="test-board"></label><label>Serial port<input id="device-port" placeholder="/dev/cu.usbmodem…"></label><label>Runner<select id="device-runner"><option>local</option>${Object.keys(config.runners || {}).filter(n=>n!=='local').map(n=>`<option>${esc(n)}</option>`).join('')}</select></label></div>${button('Save device','save-device')}</details><div id="serial-results"></div></div></section>${frame('Projects',state.projects.map(p=>`<div class="row"><div class="grow"><h3>${esc(p.name)}</h3><p class="mono">${esc(p.path)}</p></div>${badge(p.paused?'paused':'running')}</div>`).join('') || empty('No projects yet.'))}`;
 state.agentStatuses=agents;
}
async function addProject(el) {
 const w=state.wizard || (state.wizard={step:0,path:'',project:'',config:'',direction:'',checks:'',share:1});
 const names=['Folder','Configuration','Direction','Check','Share'];
 let body='';
 if(w.step===0)body=`<label>Full path to an existing Git repository<input id="wizard-path" placeholder="/Users/you/Projects/my-project" value="${esc(w.path)}"></label><p class="hint">Choose a clean repository on main. Holt registers it paused and commits its generated records.</p>`;
 if(w.step===1)body=`<p class="hint">Review detected check commands, dependency gates, routes and merge mode before continuing.</p><textarea id="wizard-config" aria-label="Project configuration">${esc(w.config)}</textarea>`;
 if(w.step===2)body=`<p class="hint">Define Vision, Pillars, Now and Never. Saving asks for your direction approval in Bridge.</p><textarea id="wizard-direction" aria-label="Project direction">${esc(w.direction)}</textarea>`;
 if(w.step===3)body=`<p class="hint">Run the project’s standard checks and generated-agent-file checks. No model call is needed.</p>${button('Run standard checks','wizard-check','','primary')}<pre>${esc(w.checks || 'Not run yet')}</pre>`;
 if(w.step===4)body=`<label>Project share<input id="wizard-share" type="number" min="0.1" step="0.1" value="${w.share}"></label><p class="hint">Relative account allocation against your other projects. This project remains paused.</p>`;
 el.innerHTML=`<div class="page-intro"><span class="mono muted">${esc(w.path || 'New project')}</span><h1>${esc(w.project || 'Add project')}</h1></div><div class="wizard">${names.map((n,i)=>`<section class="wizard-step ${w.step===i?'current':''}"><div class="section-heading"><span class="k">0${i+1} · ${n}</span>${i<w.step?'<span class="quiet">✓</span>':''}</div>${w.step===i?body:''}</section>`).join('')}<div class="sticky-actions">${w.step>0?button('Back','wizard-back'):button('Cancel','go-bridge')}${button(w.step===4?'Finish · open Bridge':'Continue','wizard-next','','primary')}</div></div>`;
}
async function editor(title,text,onSave,label='Content') {
 $('#editor-save').hidden=!onSave;
 $('#editor-error').hidden=true;$('#editor-title').textContent=title;$('#editor-label').textContent=label;$('#editor-text').value=text;saveEditor=onSave;$('#editor').showModal();$('#editor-text').focus();
}
async function openItem(id) {state.itemId=id;state.view='item';await renderView();}
async function renderItem(el) {
 const version=renderVersion,id=state.itemId;
 const [data,evidence]=await Promise.all([api('item',{project:state.project,id}),api('ui_item',{project:state.project,id})]);
 if(version!==renderVersion)return;state.currentItem=data;
 const i=data.record,pending=i.steps.filter(s=>['planned','building'].includes(s.status)),body=data.text.split('\n---\n').slice(1).join('\n---\n').trim();
 const ev=evidence.evidence || [],checked=ev.some(e=>e.checks),life=['idea','considering','planned','building','built','shipped'];
 const controls=`<div class="actions wrap">${['idea','considering'].includes(i.status)?button('Approve and plan','approve-idea','','primary')+button('Plan manually','plan-item'):''}${button('Edit details','edit-item')}${pending.some(s=>s.owner)?button('Submit your branch','submit-owner'):''}${pending.length?button(pending.every(s=>s.owner)?'Return to workers':'Take ownership',pending.every(s=>s.owner)?'give-item':'take-item'):''}${!['shipped','rejected','parked'].includes(i.status)?button('Park','park-item'):''}${button('Back to Board','go-board')}</div>`;
 el.innerHTML=`<div class="item-heading"><div class="section-heading"><span class="mono">${esc(i.id)}</span>${badge(i.status)}</div><h1>${esc(i.title)}</h1>${controls}<div class="item-magnitudes">${[['Impact',i.impact],['Effort',i.effort],['Value',value(i).toFixed(2)]].map(([k,v])=>`<div><strong>${v}</strong><span class="k">${k}</span></div>`).join('')}</div><div class="lifecycle">${life.map((st,n)=>`${n?'<span class="edge"></span>':''}<div class="${i.status===st?'current':''}">${glyph(st)}${st}</div>`).join('')}</div><div class="item-layout"><section>${frame('Context',`<p style="white-space:pre-wrap">${esc(body || 'Add the goal and context to this idea.')}</p>`)}${frame('Steps',i.steps.length?i.steps.map(st=>`<div class="row"><span class="mono">${st.n}</span><div class="grow"><h3>${esc(st.title)}</h3><p class="mono">${st.owner?'owner · ':''}${esc(st.effort)}${st.irreversible?' · irreversible: '+esc(st.irreversible):''}</p></div>${badge(st.status)}</div>`).join(''):empty('No plan yet.'))}${frame('Done when',i.done_when.length?i.done_when.map(o=>`<div class="outcome"><span>○</span><div>${esc(o)}<p class="evidence-badge">${checked?'Verification output recorded below; inspect it against this outcome.':'No verification evidence recorded yet.'}</p></div></div>`).join(''):empty('Define a verifiable outcome when planning.'))}${frame('Report',`<pre>${esc(evidence.report || 'No report yet.')}</pre>`)}</section><aside class="item-evidence">${frame('Checks & diff',ev.length?ev.map(e=>`<details><summary>Run #${e.run} · step ${e.step}</summary><pre>${esc(e.checks || 'No recorded standard-check output.')}</pre><pre>${esc(e.diff?.trim() || 'No unmerged diff against main.')}</pre></details>`).join(''):empty('No worker evidence yet.'))}${frame('Work log',ev.some(e=>e.work_log)?ev.filter(e=>e.work_log).map(e=>`<details open><summary>Run #${e.run}</summary><pre>${esc(e.work_log)}</pre></details>`).join(''):empty('Work logs appear when a worker records progress.'))}${frame('Record history',`<pre>${esc(evidence.history || 'No commits recorded.')}</pre>`)}</aside></div><p class="mono muted">${esc(i.source)} · .factory/items/${esc(i.id)}.md</p>`;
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
 case 'open-main':await invoke('open_main',{project:el.dataset.project || null,item:el.dataset.id || null});break;
 case 'pause-everything':await api('pause');await refresh();break;
 case 'help':state.guide=!state.guide;nav();$('#guide').innerHTML=state.guide?guide():'';break;
 case 'go-decisions':state.view='bridge';await renderView();$('.decisions')?.scrollIntoView?.({block:'start',behavior:'instant'});break;
 case 'run':state.runId=Number(el.dataset.id);state.view='run';await renderView();break;
 case 'select-item':state.selected=el.dataset.id;board($('#content'));break;
 case 'board-filter':state.boardReady=el.dataset.filter==='ready';board($('#content'));break;
 case 'choose-option':state.choices[el.dataset.id]=Number(el.dataset.index);await renderView();break;
 case 'vote-idea':{const d=el.dataset;state.ideaVotes[d.question] ||= {};state.ideaVotes[d.question][d.id]=d.vote;await renderView();break;}
 case 'submit-ideas':{const n=state.needs.find(n=>String(n.id)===el.dataset.id),votes=state.ideaVotes[n.id] || {},ideas=n.payload.ideas || [];if(ideas.some(i=>!votes[i.id]))throw Error('Choose approve or reject for each idea.');const rejected=ideas.filter(i=>votes[i.id]==='reject');let reason='';if(rejected.length){reason=await ask('Reason for rejecting '+rejected.map(i=>i.id).join(', '));if(!reason)return;}for(const i of rejected)await api('move_item',{project:n.project,id:i.id,status:'rejected',reason});await api('answer',{id:n.id,answer:'approve',approved:ideas.filter(i=>votes[i.id]==='approve').map(i=>i.id)});delete state.ideaVotes[n.id];await refresh();break;}
 case 'discard-direction':delete state.drafts[state.project+':direction'];direction($('#content'));break;
 case 'select-doc':state.docPath=el.dataset.path;await renderView();break;
 case 'discard-doc':delete state.drafts[state.project+':doc:'+state.docPath];await renderView();break;
 case 'save-doc':{const text=collectDoc();await api('write_doc',{project:state.project,path:state.docPath,text});delete state.drafts[state.project+':doc:'+state.docPath];await refresh();break;}
 case 'agent-login':{const a=state.agentStatuses[el.dataset.name];await editor('Sign in through '+el.dataset.name,(a.login_argv || []).join(' '),null,'Run this command in your Terminal. Credentials stay with the agent CLI.');break;}
 case 'detect-devices':{const ports=await api('serial_ports');$('#serial-results').innerHTML=ports.length?ports.map(p=>`<div class="row mono">${esc(p)}</div>`).join(''):empty('No serial test devices detected.');break;}
 case 'save-runner':{const name=$('#runner-name').value.trim(),labels=$('#runner-labels').value.split(',').map(s=>s.trim()).filter(Boolean);if(!name||!labels.length)throw Error('Give the runner a name and at least one label.');const c=await api('machine_config');c.runners ||= {};if(c.runners[name])throw Error('That runner already exists. Edit it through Advanced settings.');c.runners[name]={labels};await api('write_machine_config',c);await refresh();break;}
 case 'save-device':{const name=$('#device-name').value.trim(),port=$('#device-port').value.trim(),runner=$('#device-runner').value;if(!name||!port)throw Error('Give the device a name and serial port.');const c=await api('machine_config');c.devices ||= {};if(c.devices[name])throw Error('That device already exists. Edit it through Advanced settings.');c.devices[name]={runner,port};await api('write_machine_config',c);await refresh();break;}
 case 'save-account':{const c=await api('machine_config'),name=el.dataset.name;for(const node of document.querySelectorAll('[data-account]'))if(node.dataset.account===name){const k=node.dataset.field;c.accounts[name][k]=k==='reserve'?Number(node.value)/100:k==='monthly_cap_usd'?(node.value?Number(node.value):null):(node.value || null);}await api('write_machine_config',c);await refresh();break;}
 case 'wizard-back':captureWizard();state.wizard.step=Math.max(0,state.wizard.step-1);await renderView();break;
 case 'wizard-check':{el.disabled=true;el.textContent='Checking…';try{const r=await api('check_project',{project:state.wizard.project});state.wizard.checks=r.output;state.wizard.checked=true;}catch(e){state.wizard.checks=String(e);state.wizard.checked=false;}await renderView();break;}
 case 'wizard-next':{const w=state.wizard;captureWizard();if(w.step===0){if(!w.path)throw Error('Choose a repository path.');const known=state.projects.find(p=>p.path===w.path);const result=known || await api('add_project',{path:w.path});w.project=result.name;state.project=result.name;const [c,d]=await Promise.all([api('project_config',{project:w.project}),api('direction',{project:w.project})]);w.config=c.text;w.direction=d;}else if(w.step===1){await api('write_project_config',{project:w.project,text:w.config});w.checked=false;}else if(w.step===2){await api('write_direction',{project:w.project,text:w.direction});}else if(w.step===3){if(!w.checked)throw Error('Run standard checks successfully before continuing.');}else {const c=await api('machine_config');c.projects[w.project].share=w.share;await api('write_machine_config',c);state.view='bridge';state.wizard=null;await refresh();break;}w.step++;await refresh();break;}

 case 'view':state.view=el.dataset.view;await renderView();break;
 case 'now-mode':state.nowMode=el.dataset.mode;await renderView();break;
 case 'go-bridge':state.view='bridge';await renderView();break;
 case 'go-board':state.view='board';await renderView();break;
 case 'go-direction':state.view='direction';await renderView();break;
 case 'start-foreman':el.disabled=true;el.textContent='Starting…';await invoke('start_foreman');await refresh();break;
 case 'add-project':state.view='addproject';state.wizard=null;await renderView();break;
 case 'toggle-project':{const p=state.projects.find(p=>p.name===state.project);await api(p?.paused?'resume':'pause',{project:state.project});await refresh();break;}
 case 'save-direction':{const key=state.project+':direction';await api('write_direction',{project:state.project,text:state.drafts[key]??$('#direction-text').value});delete state.drafts[key];state.view='bridge';await refresh();break;}
 case 'answer':{const n=state.needs.find(n=>String(n.id)===el.dataset.id);const params={id:n.id,answer:el.dataset.answer};if(state.choices[n.id]!==undefined)params.note='Owner selected: '+JSON.stringify(n.payload.options[state.choices[n.id]]);if(n.kind==='failed'&&n.payload.owner&&params.answer==='approve'){state.project=n.project;await openItem(n.item);break;}if(n.kind==='failed'&&params.answer==='approve')params.answer='retry';if(el.dataset.note){const note=await ask('Note for the retry');if(note===null)return;params.note=note;}if(n.kind==='audit'&&params.answer==='missed'){const note=await ask('What did the checks miss?');if(!note)return;params.note=note;}if(n.kind==='release'){const version=await ask('Release version (local Git tag):',n.payload.version || 'v0.1.0');if(!version)return;params.version=version;}await api('answer',params);await refresh();break;}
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
 case 'retry-review':await api('retry_review',{id:Number(el.dataset.id)});state.view='now';await refresh();break;
 case 'review-run':state.reviewRunId=Number(el.dataset.id);state.view='review';await renderView();break;
 case 'approve-review':await api('approve_review',{id:state.reviewRunId,note:$('#review-note').value,diff:state.reviewDiff});state.view='now';await refresh();break;
 case 'start-run':await api('start_run',{id:Number(el.dataset.id)});await refresh();break;
case 'cancel-stage':await api('cancel_stage',{id:Number(el.dataset.id)});await refresh();break;
 case 'stop-run':await api('stop_run',{id:Number(el.dataset.id)});await refresh();break;
 case 'configure':{await editor('Machine configuration',JSON.stringify(await api('machine_config'),null,2),text=>api('write_machine_config',JSON.parse(text)),'Agents, accounts, runners, devices and project shares');break;}
 case 'edit-doc':{const d=state.docs[Number(el.dataset.index)];await editor(d.path,d.text,text=>api('write_doc',{project:state.project,path:d.path,text}));break;}
 case 'new-doc':{const name=await ask('Document name (without .md):');if(!name || !/^[a-zA-Z0-9_-]+$/.test(name))return;const path=`docs/${name}.md`;await editor(path,'---\nkind: research\n---\n# '+name+'\n',text=>api('write_doc',{project:state.project,path,text}));break;}
 }
}

function collectDoc(){const kind=$('#doc-kind').value,paths=$('#doc-paths').value.split(',').map(s=>s.trim()).filter(Boolean);return `---\nkind: ${kind}\n${kind==='reference'?'paths: '+JSON.stringify(paths)+'\n':''}---\n${$('#doc-body').value}`;}
function captureWizard(){const w=state.wizard;if(!w)return;if(w.step===0)w.path=$('#wizard-path').value.trim();if(w.step===1)w.config=$('#wizard-config').value;if(w.step===2)w.direction=$('#wizard-direction').value;if(w.step===4)w.share=Number($('#wizard-share').value);}
document.addEventListener('input',e=>{
 const node=e.target;
 if(node.id==='board-search'){const pos=node.selectionStart;state.search=node.value;board($('#content'));$('#board-search').focus();$('#board-search').setSelectionRange(pos,pos);return;}
 if(node.dataset.directionSection){const key=state.project+':direction',text=state.drafts[key]??state.telemetry.direction,s=sections(text);s[node.dataset.directionSection]=node.value+'\n';state.drafts[key]=(s.preamble || '# Direction\n')+Object.entries(s).filter(([k])=>k!=='preamble').map(([k,v])=>'## '+k+'\n'+v).join('\n');$('#direction-text').value=state.drafts[key];$('#draft-status').textContent='Unsaved direction draft';}
 if(node.id==='direction-text'){state.drafts[state.project+':direction']=node.value;$('#draft-status').textContent='Unsaved direction draft';}
 if(['doc-body','doc-paths','doc-kind'].includes(node.id)){state.drafts[state.project+':doc:'+state.docPath]=collectDoc();$('#draft-status').textContent='Unsaved document draft';if(node.id==='doc-kind')$('#doc-paths').disabled=node.value!=='reference';}
});
document.addEventListener('click',e=>{const el=e.target.closest('[data-action]');if(el){e.preventDefault?.();act(el.dataset.action,el).catch(error);}});
$('#project').onchange=async e=>{state.project=e.target.value;await refresh();};$('#refresh').onclick=()=>refresh();
$('#pause-all').onclick=async()=>{try{await api('pause');await refresh();}catch(e){error(e);}};
$('#new-idea').onclick=()=>editor('New idea','',async text=>{const [title,...rest]=text.trim().split('\n');if(!title)throw Error('Give the idea a title.');await api('new_item',{project:state.project,title,body:rest.join('\n')});state.view='board';},'First line: title. Remaining lines: goal and context.');
document.addEventListener('keydown',e=>{const control=e.target?.closest?.('[role=button][data-action]');if(control&&['Enter',' '].includes(e.key)){e.preventDefault();act(control.dataset.action,control).catch(error);return;}if(e.key==='Escape'&&state.guide){state.guide=false;$('#guide').innerHTML='';nav();return;}if(e.key==='?'&&!['INPUT','TEXTAREA'].includes(e.target?.tagName)){act('help',{});return;}if(!e.metaKey || $('#editor').open || $('#question').open)return;if(e.key==='n'){e.preventDefault();if(e.shiftKey)act('add-project',{});else $('#new-idea').click();}if(e.key===','){e.preventDefault();state.view='setup';renderView().catch(error);}if(e.key==='p'){e.preventDefault();$('#pause-all').click();}const i=Number(e.key)-1;if(i>=0&&i<views.length){e.preventDefault();state.view=views[i][0];renderView().catch(error);}});
await refresh();
let updateTimer;
await window.__TAURI__.event.listen('holt://event',()=>{clearTimeout(updateTimer);updateTimer=setTimeout(()=>{if(!$('#editor').open && !$('#question').open && !['direction','docs','review','addproject','setup'].includes(state.view))refresh();},200);});
await invoke('subscribe');

await window.__TAURI__.event.listen('holt://error',e=>error(e.payload));

// Dials keep local clock/reset labels fresh, without replacing focused fields or editor drafts.
if(typeof window.setInterval==='function')window.setInterval(()=>{if(!$('#editor').open&&!$('#question').open&&!['INPUT','TEXTAREA','SELECT'].includes(document.activeElement?.tagName)&&!['direction','docs','review','setup','addproject'].includes(state.view))refresh().catch(error);},30000);

await window.__TAURI__.event.listen('holt://refresh',()=>refresh());
await window.__TAURI__.event.listen('holt://navigate',async e=>{if(e.payload.project)state.project=e.payload.project;await refresh(false);if(e.payload.item)await openItem(e.payload.item);else {state.view='bridge';await renderView();}});
