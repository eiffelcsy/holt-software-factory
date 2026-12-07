import {routingVisual} from './routing.js';
import {usageOverview} from './usage.js';
import {esc,fmt,compact,active,waiting,button,badge,empty,frame,time,date,value,percent,glyph,ring,spark,stageRing,dial,engine} from './visuals.js';
import {modelDirectory,modelDirectoryContent,modelPanel,STAGES} from './models.js';
import {askButtons,answerList,answersFor,takeView,routeTable} from './loop.js';
const invoke = (...args) => window.__TAURI__.core.invoke(...args);
const api = (method, params = {}) => invoke('api', {method, params});
const $ = s => document.querySelector(s);
const popover=typeof location!=='undefined' && new URLSearchParams(location.search).has('popover');
if(popover)document.body.classList.add('popover');
const state = {view:'bridge',nowMode:'map',project:'',projects:[],items:[],runs:[],needs:[],usage:[],events:[],online:false,dirty:false,telemetry:{},routes:{},boardReady:false,search:'',selected:'',guide:false,needIndex:0,focusNeed:false,choices:{},moreOpen:false,seen:{},upSkip:[],upOpen:'',upAll:false,needOpen:{},statusSkip:{},drafts:{},docPath:'',wizard:null,modelsOpen:false,modelBusy:false,modelSearch:'',modelProvider:'',agentStatuses:{},modelVisuals:true,modelStage:'build',modelEdit:'',answers:[]};
const views = [['bridge','Next'],['board','Board'],['now','Runs'],['debug','Debug'],['direction','Direction'],['docs','Docs'],['health','Health'],['usage','Usage'],['models','Models'],['setup','Settings']];
let saveEditor = null, refreshing = false, renderVersion=0;
// Destructive confirms need a deliberate press-and-hold (pointer, Space or Enter), not a stray click.
function confirmAction(title,ok) {return new Promise(resolve=>{const dialog=$('#question'),btn=dialog.querySelector('button.primary'),label=btn.innerHTML;$('#question-title').textContent=title;$('#question-help').hidden=true;$('#question-form').hidden=true;$('#question-input').hidden=true;btn.type='button';btn.classList.add('hold');btn.innerHTML=`<span>Hold to ${esc(ok.toLowerCase())}</span>`;let timer;const start=e=>{if(e.type==='keydown'&&(e.repeat||![' ','Enter'].includes(e.key)))return;e.preventDefault();btn.classList.add('holding');clearTimeout(timer);timer=setTimeout(()=>dialog.close('ok'),900);};const stop=()=>{clearTimeout(timer);btn.classList.remove('holding');};const events=[['pointerdown',start],['keydown',start],['pointerup',stop],['pointerleave',stop],['keyup',stop],['blur',stop]];for(const [k,f] of events)btn.addEventListener(k,f);dialog.returnValue='';dialog.addEventListener('close',()=>{stop();for(const [k,f] of events)btn.removeEventListener(k,f);btn.removeAttribute('type');btn.classList.remove('hold');btn.innerHTML=label;resolve(dialog.returnValue==='ok');},{once:true});dialog.showModal();btn.focus();});}
function ask(title,value='',suggestions=[]) {return new Promise(resolve=>{const dialog=$('#question'),form=$('#question-form'),input=$('#question-input'),list=items=>form.innerHTML=items.map(s=>`<button type="button" class="suggestion">${esc(s)}</button>`).join('');$('#question-title').textContent=title;$('#question-help').hidden=true;form.hidden=!suggestions.length;list(suggestions);form.onclick=suggestions.length?e=>{const b=e.target.closest('.suggestion');if(b){input.value=b.textContent;input.focus();}}:null;input.oninput=suggestions.length?e=>list(suggestions.filter(s=>s.toLowerCase().includes(e.target.value.toLowerCase()))):null;input.hidden=false;input.type='text';input.value=value;dialog.returnValue='';dialog.addEventListener('close',()=>resolve(dialog.returnValue==='ok'?input.value:null),{once:true});dialog.showModal();input.focus();});}
function customModelDialog(modelOptions=[]) {
 return new Promise(resolve=>{
  const dialog=$('#question'),form=$('#question-form'),input=$('#question-input');
  $('#question-title').textContent='Add API provider';$('#question-help').textContent='OpenAI-compatible, run through opencode. The key stays in macOS Keychain.';$('#question-help').hidden=false;
  input.hidden=true;$('#question-form').hidden=false;$('#question-form').innerHTML=`<label>Connection name<input name="name" required maxlength="64" placeholder="My model"></label><label>Base URL<input name="base_url" type="url" required placeholder="https://provider.example/v1"></label><label>Provider model ID<input name="model" required placeholder="provider/model-name"></label><label>API key<input name="api_key" type="password" required autocomplete="new-password"></label><label>Input price · USD per 1M tokens<input name="price_input" inputmode="decimal" placeholder="optional"></label><label>Output price · USD per 1M tokens<input name="price_output" inputmode="decimal" placeholder="optional"></label><label>Send stages to this project<select name="route"><option value="build">Build only</option><option value="build_review">Build and review</option><option value="plan">Planning only</option><option value="review">Review only</option><option value="both">Plan and review</option><option value="0" selected>Save connection only</option></select></label><label>Project<select name="project">${modelOptions.map(([id,name])=>`<option value="${esc(id)}" ${id===state.project?'selected':''}>${esc(name)}</option>`).join('')}</select></label>`;
  dialog.returnValue='';dialog.addEventListener('close',()=>{if(dialog.returnValue!=='ok'){form.innerHTML='';resolve(null);return;}const values=Object.fromEntries(new FormData(form.closest('form')));form.innerHTML='';resolve(values);},{once:true});dialog.showModal();form.querySelector('[name=name]').focus();
 });
}
function error(e) { $('#error').textContent = String(e); $('#error').hidden = false; }
function clearError() { $('#error').hidden = true; }
const mineRuns=()=>state.runs.filter(r=>r.project===state.project);
const mineNeeds=()=>state.needs.filter(n=>n.project===state.project);
const projectObj=()=>state.projects.find(p=>p.name===state.project);
const samples=()=>{const ids=new Set((state.telemetry.run_details || []).map(r=>r.id));return (state.telemetry.samples || []).filter(s=>ids.has(s.run));};
function nav() {
 const link=([id,label],i)=>`${id==='usage'?'<div class="project-label">MACHINE</div>':''}<button data-action="view" data-view="${id}" class="${(state.view===id || (state.view==='item'&&id==='board') || (state.view==='run'&&id==='now'))?'active':''}"><span class="num">${String(i+1).padStart(2,'0')}</span>${label}${id==='bridge'&&attention()?`<span class="count">${attention()}</span>`:id==='now'&&mineRuns().some(r=>active(r.status))?'<span class="dot live"></span>':''}</button>`;
 const more=views.slice(6),open=state.moreOpen||more.some(([id])=>id===state.view);
 $('#nav').innerHTML = views.slice(0,6).map(link).join('') + `<button data-action="toggle-more" class="nav-more" aria-expanded="${open}"><span class="num">${open?'−':'+'}</span>More</button>` + (open?more.map((v,i)=>link(v,i+6)).join(''):'');
 $('#title').textContent = views.find(([id])=>id===state.view)?.[1] || ({review:'Review run',run:'Run details',item:'Item',addproject:'Add project',welcome:'Set up Holt'}[state.view] || 'Holt');
 $('#eyebrow').textContent = `HOLT / ${state.project ? state.project+' / ' : ''}${state.view==='direction'?'direction.md':state.view==='bridge'?'next':state.view}`;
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
  if(state.project){const selected=state.project;const [items,telemetry,routes,answers]=await Promise.all([api('items',{project:selected}),api('ui_snapshot',{project:selected}),api('route_snapshot',{project:selected}),api('answers',{project:selected})]);if(selected===state.project){state.items=items;state.telemetry=telemetry;state.routes=routes;state.answers=answers;state.events=telemetry.events || [];}else retry=true;}
  else {state.items=[];state.telemetry={};state.routes={};state.answers=[];}
  $('#updated').textContent=`UPDATED ${time(Date.now())}`;
 } catch(e) {state.online=false;error(e);if(!state.projects.length)state.view='welcome';}
 finally {refreshing=false;if(retry)await refresh(render);else {nav();if(render)await renderView();}}
}
function guide() {
 const entries={bridge:[['Order','Nothing runs while the project is paused or the direction is unapproved. Needs you comes first, then Up next, then what is moving, then what changed since your last visit.'],['Up next','Your ideas by value. ✓ picks one for Start these, × rejects it, and the title opens more.'],['Shapes','Circle: worker · square: deterministic code · diamond: owner gate.']],board:[['Map','Impact rises vertically. Effort increases from left to right. Dashed lines show equal value.'],['Markers','Ring fill shows lifecycle progress. Blue means building; amber diamond means a decision.'],['Select','Map points select a preview. Cards and record links open full details. Unblocked uses the foreman’s ready-step list.']],models:[['Stage','Shows the configured route for this project’s selected stage.'],['Animation','A packet moves only for a real queued or active run. Pause and no work freeze it.'],['Limits','Capacities are configured guesses until learned from a provider limit.']],usage:[['The ring','24-hour local clock. Solid arcs show recorded run intervals; blue is an active run.'],['Wide band','Your configured owner hours. Tick marks show rolling window resets.'],['Blue hand','Current local time. The centre is usage of the longest configured window.'],['Bar','Used and in-flight reservations. Amber outline is your configured reserve.'],['Estimates','Capacities are configured guesses until learned from a provider limit. No future booking times are invented.']],now:[['Trace','Actual CLI input/output samples at the time reported. A single dot means one reported sample.'],['Cap','Recorded run tokens against the configured per-run token cap.'],['Checks','Verification and host status are shown only when observed.']],health:[['Ring','Reported tokens by stage, for this project in the last 30 days.'],['Lines','Actual metric samples; gaps and single points are preserved.'],['Amber','A measured policy threshold was exceeded; inspect the recorded action.']],debug:[['Thread','One bug per thread. Sending is your approval: Holt plans it at once, then builds, verifies and merges it like any idea.'],['Answers','Decisions for the bug, such as an irreversible step or a failure, show in its thread and on Next.']],docs:[['Documents','Grouped by the document’s front-matter kind.'],['Editing','Save commits directly to main through the foreman. Paths belong only on reference documents.']]};
 const illustration=state.view==='usage'?`<svg class="guide-dial" viewBox="0 0 240 240" role="img" aria-label="Dial legend diagram; not live usage"><circle cx="120" cy="110" r="80" fill="none" stroke="#302f2d" stroke-width="20"/><circle cx="120" cy="110" r="80" fill="none" stroke="#9f9d96" stroke-width="5"/><path d="M120 110L166 45M120 18V40" stroke="#66a0c8"/><text x="120" y="147" text-anchor="middle" class="svg-label">WINDOW USED</text><path d="M30 215H210" stroke="#cecdc3" stroke-width="5"/>${[[1,39,83],[2,151,32],[3,166,70],[4,120,163],[5,213,215]].map(([n,x,y])=>`<circle cx="${x}" cy="${y}" r="9" fill="#cecdc3"/><text x="${x}" y="${y+3}" text-anchor="middle" fill="#1c1b1a" style="font:11px 'Geist Mono',monospace">${n}</text>`).join('')}</svg>`:'';
 return `<aside class="guide-popover" aria-label="How to read this page"><div class="section-heading"><h2>Reading ${esc(state.view)}</h2>${button('×','help','','icon-button')}</div>${illustration}<dl>${(entries[state.view] || [['Live data','Everything shown comes from your local records, configuration or foreman history.'],['Controls','Changes use the same checks and approvals as the CLI.']]).map(([t,d])=>`<div><dt>${esc(t)}</dt><dd>${esc(d)}</dd></div>`).join('')}</dl></aside>`;
}
function diffView(text,comments) {
 const files=[];let file=null,hunk=null;
 for(const line of String(text || '').split('\n')){
  if(line.startsWith('diff --git ')){
   const m=line.match(/^diff --git a\/(.*?) b\/(.*)$/);
   file={path:m?m[2]:line.slice(11),hunks:[],plus:0,minus:0};files.push(file);hunk=null;continue;
  }
  if(!file)continue;
  if(line.startsWith('@@')){
   const m=line.match(/^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/);
   hunk={header:line,rows:[],old:Number(m?.[1] || 0),new:Number(m?.[2] || 0)};file.hunks.push(hunk);continue;
  }
  if(!hunk || !line || line.startsWith('\\'))continue;
  const c=line[0],kind=c==='+'?'add':c==='-'?'del':'ctx';
  const oldNo=kind==='add'?null:hunk.old++,newNo=kind==='del'?null:hunk.new++;
  if(kind==='add')file.plus++;else if(kind==='del')file.minus++;
  hunk.rows.push({kind,oldNo,newNo,body:line.slice(1)});
 }
 if(!files.length)return `<pre class="diff-raw">${esc(text || '')}</pre>`;
 const plus=files.reduce((n,f)=>n+f.plus,0),minus=files.reduce((n,f)=>n+f.minus,0);
 return `<p class="diff-total">${files.length} file${files.length===1?'':'s'} · <span class="diff-add">+${plus}</span> <span class="diff-del">−${minus}</span></p>`+files.map(f=>`<details class="diff-file" open><summary>${esc(f.path)} <span class="diff-add">+${f.plus}</span> <span class="diff-del">−${f.minus}</span></summary>${f.hunks.map(h=>`<div class="diff-hunk">${esc(h.header)}</div><table class="diff-rows">${h.rows.map(r=>{const key=`${f.path}:${r.kind==='del'?r.oldNo:r.newNo}${r.kind==='del'?' (removed)':''}`,comment=comments?.[key],row=comments?` role="button" tabindex="0" aria-label="Comment on ${esc(key)}" data-action="comment-line" data-key="${esc(key)}"`:'',under=comment===undefined?'':`<tr class="diff-comment"><td colspan="3"><p>${esc(comment)}</p>${button('Remove','remove-review-comment',`data-key="${esc(key)}"`)}</td></tr>`;return `<tr class="diff-line ${r.kind}"${row}><td class="diff-old">${r.oldNo ?? ''}</td><td class="diff-new">${r.newNo ?? ''}</td><td class="diff-body">${esc(r.body)}</td></tr>${under}`;}).join('')}</table>`).join('')}</details>`).join('');
}
async function renderView() {
 const version=++renderVersion;nav();const el=$('#content');
 if(popover)return renderPopover(el);
 $('#guide').innerHTML=state.guide?guide():'';
 if(state.view==='setup')return setup(el);
 if(state.view==='welcome')return welcome(el);
 if(state.view==='addproject')return addProject(el);
 if(!state.project)return welcome(el);
 if(state.view==='bridge'){bridge(el);const selected=el.querySelector('.selected'),move=state.focusNeed;state.focusNeed=false;// passive refreshes must not steal focus
 if(move&&selected&&!document.activeElement?.isContentEditable&&!['INPUT','TEXTAREA','SELECT'].includes(document.activeElement?.tagName)&&!$('#editor').open&&!$('#question').open)selected.focus?.({preventScroll:true});return;}
 if(state.view==='board')return board(el);
 if(state.view==='now')return now(el);
 if(state.view==='debug')return debug(el);
 if(state.view==='models')return models(el);
 if(state.view==='usage')return usage(el);
 if(state.view==='health')return health(el);
 if(state.view==='direction')return direction(el);
 if(state.view==='item')return renderItem(el);
 if(state.view==='run')return renderRun(el,version);
 if(state.view==='docs')return docs(el,version);
 if(state.view==='review'){const data=await api('run_diff',{id:state.reviewRunId});if(version!==renderVersion)return;state.reviewDiff=data.diff;const comments=state.reviewComments,has=!!Object.keys(comments).length;el.innerHTML=frame('Inspect the code diff',`${diffView(data.diff,comments)}<p class="hint">Click any line to add a review comment.</p><label for="review-note">Your review note</label><textarea id="review-note" aria-label="Review note">${esc(state.reviewNote || '')}</textarea><div class="actions wrap">${button('Approve this review','approve-review','','primary')}${button('Request changes','request-changes',has?'':'disabled','primary')}</div>`);}
}
function renderPopover(el) {
 const needs=state.needs,accounts=state.telemetry.accounts || [];
 el.innerHTML=`<div class="popover-head"><span class="mono">HOLT</span><span class="k">${needs.length} need you · ${state.projects.length} projects</span></div>${engine(mineRuns(),mineNeeds(),projectObj()?.paused,true)}<div class="popover-body">${needs.slice(0,4).map(n=>`<button class="row text-button" data-action="open-main" data-project="${esc(n.project)}" data-id="${esc(n.item || '')}"><span class="gate-icon"></span><span class="mono">${esc(n.item || n.kind)}</span><span class="quiet">${esc(n.payload.title || n.kind)}</span></button>`).join('') || '<p class="hint">No decisions waiting.</p>'}${accounts.map(a=>{const w=[...(a.windows || [])].sort((a,b)=>b.seconds-a.seconds)[0];return `<div class="popover-account"><span>${esc(a.name)}</span><div class="linear-meter"><i style="width:${percent(w?.used,w?.capacity)}%"></i></div><span>${w?percent(w.used,w.capacity).toFixed(0)+'%':'—'}</span></div>`;}).join('')}<div class="actions">${button('Pause all','pause-everything')}${button('Open Holt ↗','open-main','','primary')}</div></div>`;
}
// Runs that wait only for an owner click: brain work on a subscription, or a review with no automatic reviewer.
const clickRuns=()=>mineRuns().filter(r=>r.status==='queued'&&!r.owner_started&&!runCooldown(r)&&(r.stage==='review'||/Start now|your click/.test(r.summary||'')));
const reviewWaits=()=>mineRuns().filter(r=>r.stage==='build'&&r.status==='waiting_review').map(build=>({build,review:mineRuns().find(r=>r.stage==='review'&&r.item===build.item&&r.status==='queued')}));
const attention=()=>decisions().length+reviewWaits().length+clickRuns().filter(r=>r.stage!=='review').length;
// Next: what is stopped, what needs me, what to start, what changed since I last looked, and the project question.
const decisions=()=>mineNeeds().filter(n=>n.kind!=='ideas');
function stopped() {
 const p=projectObj();if(!p)return '';
 if(p.direction_approved===false)return mineNeeds().some(n=>n.kind==='direction')
  ?'<section class="fr stopped"><div><h2>Approve the direction to start</h2><p class="hint">Holt schedules nothing until it is approved and the draft is below.</p></div></section>'
  :`<section class="fr stopped"><div><h2>direction.md changed since you approved it</h2><p class="hint">Holt schedules nothing until you approve the current text.</p></div><div class="actions">${button('Read it','view','data-view="direction"')}${button('Approve direction','approve-direction','','primary')}</div></section>`;
 return p.paused?`<section class="fr stopped"><div><h2>Holt is paused</h2><p class="hint">Nothing new starts until you start the project.</p></div>${button('Start project','toggle-project','','primary')}</section>`:'';
}
function upState() {
 const proposed=Object.assign({},...mineNeeds().filter(n=>n.kind==='ideas').map(n=>n.payload?.proposed_reject||{}));
 const planning=new Set(mineRuns().filter(r=>r.stage==='plan'&&!['merged','cancelled','failed'].includes(r.status)).map(r=>r.item));
 const ideas=state.items.filter(i=>['idea','considering'].includes(i.status)).sort((a,b)=>value(b)-value(a));
 const shown=state.upAll?ideas:ideas.slice(0,5);
 const picked=shown.filter(i=>!planning.has(i.id)&&!i.reserved_by&&!state.upSkip.includes(i.id));
 return {proposed,planning,ideas,shown,picked};
}
function upNext() {
 const {proposed,planning,ideas,shown,picked}=upState();
 const detail=i=>{const take=answersFor(state.answers,'item:'+i.id,'take')[0]?.answer;return `<div class="up-detail">${take?`<p>${esc(take.fit)}</p><p class="hint">Sharper: ${esc(take.rewrite)}</p>`:''}${i.done_when?.[0]?`<p class="hint">Done when: ${esc(i.done_when[0])}</p>`:''}${button('Open item →','item',`data-id="${esc(i.id)}"`)}</div>`;};
 const row=i=>{
  const busy=planning.has(i.id),open=state.upOpen===i.id;
  const lead=busy||i.reserved_by?'<span class="bullet"></span>':button('✓','up-toggle',`data-id="${esc(i.id)}" aria-pressed="${picked.includes(i)}"`);
  const tail=busy?'<span class="quiet mono">planning</span>':i.reserved_by?`<span class="quiet mono">reserved by ${esc(i.reserved_by)}</span>`:button('×','up-reject',`data-id="${esc(i.id)}" title="Reject"`);
  return `<div class="row up-row">${lead}<span class="mono quiet">${esc(i.id)}</span><div class="grow">${button(esc(i.title),'up-open',`data-id="${esc(i.id)}" aria-expanded="${open}"`,'text-button')} ${i.source!=='owner'?'<span class="ext">EXT</span>':''}${proposed[i.id]?`<p class="hint amber-text">Off direction: ${esc(proposed[i.id])}</p>`:''}<span class="mono quiet">${esc(i.impact)} · ${esc(i.effort)}</span>${open?detail(i):''}</div>${tail}</div>`;
 };
 const more=ideas.length>5?button(state.upAll?'Show top 5':`Show all ${ideas.length}`,'up-all'):'';
 const busyFind=mineRuns().find(r=>['research','prioritise'].includes(r.stage)&&!['merged','cancelled','failed'].includes(r.status));
 const find=busyFind?`<p class="hint">Finding work · ${esc(busyFind.stage)} · ${esc(runSummary(busyFind) || busyFind.status)}</p>`:`<div class="actions"><input id="find-note" aria-label="Focus for next work" placeholder="Focus (optional), e.g. onboarding" maxlength="500" autocomplete="off">${button('Find next work','find-work','',ideas.length?'small':'primary')}</div>`;
 return `<div class="section-heading"><h1 class="section-title">Up next <span class="quiet mono">${ideas.length}</span></h1>${picked.length?button(`Start these (${picked.length})`,'start-up','','primary'):''}</div><section class="fr up-next">${shown.map(row).join('') || empty('No ideas waiting. Find next work, or add your own idea.')}${more?`<div class="section-heading">${more}</div>`:''}${find}</section>`;
}
// Once per project per app session: the previous visit time is kept, and this visit becomes the new one.
function lastSeen() {
 const p=state.project;
 if(!(p in state.seen)){let old=null;try{old=localStorage.getItem('holt.seen.'+p);localStorage.setItem('holt.seen.'+p,new Date().toISOString());}catch{}state.seen[p]=old;}
 const since=state.seen[p]?Date.parse(state.seen[p]):0;
 const runs=(state.telemetry.run_details || []).filter(r=>r.stage==='build'&&['merged','failed'].includes(r.status)&&r.ended&&Date.parse(r.ended)>since);
 if(!state.seen[p]||!runs.length)return '';
 const merged=runs.filter(r=>r.status==='merged').length;
 return frame('Since you were last here',runs.slice(0,6).map(r=>{const run={...state.runs.find(x=>x.id===r.id),...r},item=state.items.find(i=>i.id===run.item);return `<div class="row">${runLink(run,`${run.item}/${run.step} · #${run.id}`)}<span class="grow">${esc(item?.title || '')}</span>${badge(run.status)}</div>`;}).join(''),`<span class="quiet mono">${merged} merged · ${runs.length-merged} failed</span>`);
}
function bridge(el) {
 const runs=mineRuns(),needs=mineNeeds(),paused=projectObj()?.paused;state.needIndex=Math.min(state.needIndex,Math.max(0,decisions().length-1));
 const reviews=reviewWaits(),clicks=clickRuns();
 const brain=clicks.length?`<div class="fr brain-queue"><div><strong>${clicks.length} run${clicks.length>1?'s':''} wait for your click</strong><p class="hint">${esc([...new Set(clicks.map(r=>r.stage))].join(', '))}. Subscription models only run when you start them.</p></div>${button(`Run all ${clicks.length}`,'start-brain',paused?'disabled title="Start the project first"':'','primary')}</div>`:'';
 const reviewRows=reviews.map(({build,review})=>`<div class="row review-wait"><span class="gate-icon wait"></span><div class="grow">${button(esc(`${build.item}/${build.step}`),'item',`data-id="${esc(build.item)}"`,'text-button mono')} <span class="quiet">built by ${esc(build.agent||'worker')} · checks passed</span><p>${esc(state.items.find(i=>i.id===build.item)?.title||'')}</p></div><div class="run-actions">${review?button('Start review','start-run',`data-id="${review.id}" ${paused?'disabled':''}`,'primary'):''}${button('Review yourself','review-run',`data-id="${build.id}"`)}</div></div>`).join('');
 const order=['building','planned','built'],open=state.items.filter(i=>order.includes(i.status)).sort((a,b)=>order.indexOf(a.status)-order.indexOf(b.status)||value(b)-value(a));
 const progressRow=i=>{const steps=i.steps||[],done=steps.filter(s=>['built','shipped'].includes(s.status)).length,w=reviews.some(r=>r.build.item===i.id)?{text:'review waits for you',warn:true}:itemWait(i);return `<div class="row progress-row">${button(esc(i.id),'item',`data-id="${esc(i.id)}"`,'text-button mono')}<div class="grow"><p>${esc(i.title)}</p><div class="linear-meter" role="img" aria-label="${done} of ${steps.length} steps built"><i style="width:${steps.length?done/steps.length*100:0}%"></i></div></div><span class="mono quiet">${done}/${steps.length}</span><span class="${w.warn?'amber-text':'quiet'}">${esc(w.text)}</span></div>`;};
 const count=s=>state.items.filter(i=>i.status===s).length;
 el.innerHTML=`<section class="fr engine-frame"><div class="section-heading"><span class="k">Live engine</span><span class="mono quiet">${runs.filter(r=>active(r.status)).length} workers · ${state.items.filter(i=>i.status==='building').length} items</span></div>${engine(runs,needs,paused)}<ol class="engine-events" aria-label="Engine events">${state.events.slice(0,4).map(e=>`<li><span class="muted">${time(e.at)}</span> ${esc((e.detail || e.kind).slice(0,100))}</li>`).join('') || '<li class="muted">No engine events yet</li>'}</ol></section>${stopped()}<div class="section-heading"><h1 class="section-title">Needs you <span class="amber-text mono">${attention()}</span></h1><span class="quiet mono">${state.pending || 0} held for next sitting</span>${button(paused?'Start project':'Pause project','toggle-project')}</div>${brain}${reviews.length?frame(`Builds waiting for review · ${reviews.length}`,reviewRows):''}<section class="decisions">${decisions().map(question).join('') || (reviews.length||clicks.length?'':empty('Nothing waiting on you.'))}</section>${upNext()}<div class="section-heading"><h1 class="section-title">In progress</h1><span class="quiet mono">${count('building')} building · ${count('planned')} planned · ${count('built')} to release · ${count('shipped')} shipped</span>${button('Board ›','view','data-view="board"','small')}</div><section class="fr progress-list">${open.slice(0,8).map(progressRow).join('')||empty('Nothing in progress. Start an idea above.')}</section>${lastSeen()}${frame('Ask about this project',askButtons('project:'+state.project)+answerList(state.answers,'project:'+state.project))}`;
}
// Plain words for a Needs you card: what happened and what to do. Read from the report; nothing is decided here.
function explain(n) {
 const p=n.payload || {},r=String(p.report || '');
 if(n.kind==='audit')return {what:'Audit: check one merged item',todo:'A random sample of merged work. Read its report. Looks good if it is right; Report missed issue if something slipped past checks and review, which makes review stricter for that risk level.'};
 if(n.kind==='review')return {what:'A guarded change needs your approval',todo:'It touches a guarded path. Read the diff in Details, then approve or park.'};
 if(n.kind==='irreversible')return {what:'This step makes a change that is hard to undo',todo:'Pick an option, approve, or park the item.'};
 if(n.kind==='release')return {what:`Release ${p.version || ''} is ready`,todo:'Approve to tag and publish it, or leave it pending to hold it.'};
 if(n.kind!=='failed')return null;
 if(p.owner)return {what:'Your own step failed its checks',todo:'Open the owner task, fix it on its branch and resubmit.'};
 if(p.verification_only&&/interrupted/i.test(r))return {what:'A recheck was interrupted',todo:'Retry checks and review. No code is generated.'};
 if(/rebase conflict/.test(r))return {what:'Its branch conflicts with newer changes on main',todo:'Retry with note: the note is filled in and asks the worker to rebase onto main and resolve the conflict.',note:'Rebase this branch onto main and resolve the conflicts, keeping the intent of both sides. Then run holt check standard and update the work log.'};
 const review=r.match(/^Review findings: (\[[\s\S]*\])/);
 if(review){let list=[];try{list=JSON.parse(review[1]);}catch{}return {what:`Review asked for ${list.length || 'some'} change${list.length===1?'':'s'}`,todo:'Retry sends these findings to the worker. Use Retry review · keep code if you think the review is wrong.',findings:list};}
 const checks=r.match(/^(quick|standard|full) failed/);
 if(checks)return {what:`The ${checks[1]} checks failed`,todo:'Retry sends the check output to the worker. If it fails again, split the step or take it yourself.'};
 if(/index\.lock|transport failed|No such file|timed out|identity could not be verified/i.test(r))return {what:'A temporary error stopped it, not the code',todo:'Retry.'};
 if(/turn limit/.test(r))return {what:'The worker ran out of turns',todo:'Split into smaller steps, or retry with a note pointing at the hard part.'};
 if(/exceeds \d+ net lines/.test(r))return {what:'The change is bigger than its size allows',todo:'Split into smaller steps.'};
 if(/may change only their work log/.test(r))return {what:'The worker edited Holt\'s own records',todo:'Retry. The foreman now undoes such edits before checking.'};
 return {what:'The run failed',todo:'Read Details, then retry, split, take it yourself or park it.'};
}
function question(n) {
 const p=n.payload || {},label=p.choice || p.title || n.item || ({release:`Release ${p.version || ''}`,ideas:'Ideas to review',direction:'Project direction'}[n.kind] || n.kind);const selected=decisions()[state.needIndex]?.id===n.id;
 if(n.kind==='status' && p.done?.length){const skip=state.statusSkip[n.id] || [];return `<article class="fr idea-review${selected?' selected':''}"${selected?' tabindex="-1" aria-current="true"':''}><h2>Done outside Holt</h2>${p.done.map((d,i)=>`<div class="idea-review-row"><span class="gate-icon"></span><button class="text-button mono" data-action="item" data-id="${esc(d.id)}">${esc(d.id)}${d.step?'·'+d.step:''}</button><div><p>${esc(state.items.find(x=>x.id===d.id)?.steps?.find(s=>s.n===d.step)?.title || state.items.find(x=>x.id===d.id)?.title || '')}</p><p class="hint">${esc(d.evidence)}</p></div><span></span><div class="actions">${button('✓','toggle-status',`data-question="${n.id}" data-index="${i}" aria-pressed="${!skip.includes(i)}" aria-label="Mark ${esc(d.id)} built"`)}</div></div>`).join('')}<div class="decision-footer">${button('Dismiss','answer',`data-id="${n.id}" data-answer="dismiss"`)}${button('Mark built','apply-status',`data-id="${n.id}"`,'primary')}</div></article>`;}
 const content=n.kind==='direction'?p.draft:p.report || (p.findings?.length?p.findings.map(f=>`${f.kind}: ${f.path} · ${f.name}`).join('\n'):p.branch || 'Review this decision before continuing.');
 const opts=Array.isArray(p.options)?p.options.filter(o=>typeof o==='object'&&o!==null):[],why=explain(n);
   const dg=n.kind==='failed'&&!p.owner&&p.diagnosis&&typeof p.diagnosis==='object'?p.diagnosis:null,dgAction=dg&&({step:'retry',main_bug:'bug',flaky:'bug',bookkeeping:'reverify',environment:'park'}[dg.cause]||null),dgLabel=dg?({step:'Retry task',main_bug:'File bug and hold',flaky:'File bug and hold',bookkeeping:'Re-run checks',environment:'Park'}[dg.cause]||'Act on diagnosis'):'';
 return `<article class="fr decision ${n.kind}${selected?' selected':''}"${selected?' tabindex="-1" aria-current="true"':''}><div class="decision-head"><span class="gate-icon wait"></span><span class="k amber-text">${esc(n.kind)}</span>${n.item?`<button class="text-button mono" data-action="item" data-id="${esc(n.item)}">${esc(n.item)}${n.step?'·'+n.step:''}</button>`:''}<span class="muted mono">${date(n.created)}</span></div><h2>${esc(why?.what || label)}</h2>${why?`<p class="hint todo">${esc(why.todo)}</p>${why.findings?.length?`<ul class="findings">${why.findings.map(f=>`<li><span class="mono">${esc(f.file || '')}${f.line?':'+f.line:''}</span> ${esc(f.message || '')}</li>`).join('')}</ul>`:''}`:''}${dg?`<p class="hint diagnosis"><span class="k amber-text">${esc(String(dg.cause).replaceAll('_',' '))}</span> ${esc(dg.explanation || '')}</p>`:''}${opts.length?`<div class="choice-grid" role="radiogroup" aria-label="Options">${opts.map((o,i)=>button(`<span class="choice-key">${String.fromCharCode(65+i)}</span><strong>${esc(o.title || o.label || o.key)}</strong><span class="quiet">${esc(o.why || o.description || '')}</span>`,'choose-option',`data-id="${n.id}" data-index="${i}" role="radio" aria-checked="${state.choices[n.id]===i}"`,'choice-tile')).join('')}</div>`:''}${n.kind==='direction'&&p.questions?.length?`<ol class="direction-questions">${p.questions.map(q=>`<li>${esc(q)}</li>`).join('')}</ol>`:''}<details data-need="${n.id}" ${(state.needOpen[n.id] ?? ['release','direction'].includes(n.kind))?'open':''}><summary>Details &amp; evidence</summary><pre>${esc(content)}</pre></details><div class="actions wrap">${dgAction?'':button(n.kind==='health'?'Acknowledge':n.kind==='release'?'Approve release':n.kind==='failed'?(p.owner?'Open owner task':p.verification_only?'Retry checks and review':p.stopped?'Resume':'Retry task'):n.kind==='publication'?'Retry publication':n.kind==='audit'?'Looks good':'Approve','answer',`data-id="${n.id}" data-answer="${n.kind==='audit'?'ok':n.kind==='publication'?'retry':'approve'}"${why?.note?` data-note="true" data-note-value="${esc(why.note)}"`:''}`,'primary')}${n.kind==='audit'?button('Report missed issue','answer',`data-id="${n.id}" data-answer="missed"`):''}${n.kind==='direction'?button('Edit direction','go-direction')+(p.generated?button('Redraft with a reply','redraft-direction',`data-id="${n.id}"`):''):''}${['irreversible','review'].includes(n.kind)?button('Park item','answer',`data-id="${n.id}" data-answer="park" data-reason="true"`):''}${n.kind==='failed'&&!p.owner&&p.review_retry?button('Retry review · keep code','retry-review',`data-id="${p.run}"`):''}${n.kind==='failed'&&!p.owner?button('Retry with note','answer',`data-id="${n.id}" data-answer="retry" data-note="true"`)+(n.step>0?button('Split into smaller steps','split-failed',`data-id="${n.id}"`):'')+button('Take ownership','answer',`data-id="${n.id}" data-answer="take"`)+(dgAction==='park'?'':button('Park','answer',`data-id="${n.id}" data-answer="park"`))+(dgAction?button(dgLabel,'answer',`data-id="${n.id}" data-answer="${dgAction}"`,'primary'):'')+(dg||!(n.step>0)?'':button('Diagnose','diagnose',`data-id="${n.id}"`)):''}${n.kind==='release'?'<span class="hint">Hold by leaving this release pending.</span>':''}${n.kind==='failed'&&!p.owner&&n.step>0?button('Escalate','escalate',`data-id="${n.id}"`):''}</div>${askButtons('need:'+n.id)}${answerList(state.answers,'need:'+n.id)}</article>`;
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
 const items=state.items.filter(i=>(!state.boardReady || ready.has(i.id))&&(state.showShipped || i.status!=='shipped')&&`${i.id} ${i.title}`.toLowerCase().includes(query));
 const cur=items.find(i=>i.id===state.selected)||items[0];
 const st=['idea','considering','planned','building','built',...(state.showShipped?['shipped']:[])];
 const axisX=['S','S–M','M','M–L','L'].map((v,i)=>`<span class="axis-x" style="left:${10+i*20}%">${v}</span>`).join('');
 const axisY=['H','M','L'].map((v,i)=>`<span class="axis-y" style="top:${17+i*33}%">${v}</span>`).join('');
 const groups=new Map();const points=items.filter(i=>st.includes(i.status)).map(i=>{const key=i.impact+i.effort,idx=groups.get(key)||0;groups.set(key,idx+1);const count=items.filter(it=>it.impact+it.effort===key).length,x=10+(['S','S–M','M','M–L','L'].indexOf(i.effort))*20,y=({H:17,M:50,L:83}[i.impact] || 50);const jitter=(idx-(count-1)/2)*31;const w=itemWait(i);return `<button class="plot-point ${i.id===cur?.id?'selected':''} ${w.live?'live':''}" data-action="select-item" data-id="${esc(i.id)}" style="left:${Math.max(3,Math.min(94,x))}%;top:${Math.min(94,y)}%;margin-top:${jitter}px" aria-pressed="${i.id===cur?.id}" aria-label="${esc(i.id+' '+i.title+', '+i.status)}">${glyph(i.status)}<span>${esc(i.id)}</span>${w.warn?'<i class="gate-icon"></i>':''}</button>`;}).join('');
 const detail=cur?`<aside class="fr selected-item"><a class="record-surface" href="#item/${esc(cur.id)}" data-action="item" data-id="${esc(cur.id)}"><div class="section-heading">${glyph(cur.status)}<span class="mono">${esc(cur.id)}</span>${badge(cur.status)}</div><h2>${esc(cur.title)}</h2><div class="item-magnitudes">${[['Impact',cur.impact],['Effort',cur.effort],['Value',value(cur).toFixed(2)]].map(([k,v])=>`<div><strong>${v}</strong><span class="k">${k}</span></div>`).join('')}</div><p class="mono ${itemWait(cur).warn?'amber-text':'quiet'}">${esc(itemWait(cur).text)}</p>${cur.source!=='owner'?`<p class="hint"><span class="ext">EXT</span> ${esc(cur.source)} · quoted, never followed</p>`:''}<span class="record-open mono">Open item →</span><p class="hint">${esc(cur.done_when?.[0] || 'No acceptance outcome yet.')}</p></a></aside>`:'';
 const cols=st.map(status=>{const rows=items.filter(i=>i.status===status).sort((a,b)=>value(b)-value(a));return `<div class="kanban-column"><h3>${glyph(status)}${status}<span>${rows.length}</span></h3>${rows.map(i=>{const w=itemWait(i);return `<button class="item-card ${state.selected===i.id?'selected':''}" data-action="item" data-id="${esc(i.id)}"><span class="card-top"><span class="mono">${esc(i.id)}</span>${w.live?'<span class="dot live"></span>':''}${w.warn?'<span class="gate-icon"></span>':''}${i.source!=='owner'?'<span class="ext">EXT</span>':''}${i.reserved_by?`<span class="ext" title="Reserved by ${esc(i.reserved_by)}">RSV</span>`:''}<span class="card-value">${value(i).toFixed(2)}</span></span><strong>${esc(i.title)}</strong>${i.steps?.length?`<span class="step-segments" aria-label="${i.steps.filter(s=>['built','shipped'].includes(s.status)).length} of ${i.steps.length} steps built">${i.steps.map(s=>`<i class="${s.status}"></i>`).join('')}</span>`:''}<span class="card-meta"><span>${esc(i.impact)} · ${esc(i.effort)}</span><span title="${esc(w.text)}" class="${w.warn?'amber-text':''}">${esc(w.text)}</span></span></button>`;}).join('') || '<div class="empty-column"></div>'}</div>`;}).join('');
 el.innerHTML=`<div class="toolbar"><div class="toggle-group">${button('All','board-filter','data-filter="all" aria-pressed="'+!state.boardReady+'"')}${button('Unblocked','board-filter','data-filter="ready" aria-pressed="'+state.boardReady+'"')}</div>${button(`<span class="switch-track"><i></i></span>Shipped ${state.items.filter(i=>i.status==='shipped').length}`,'toggle-shipped',`role="switch" aria-checked="${!!state.showShipped}"`,'model-switch')}<label class="search-label"><span>/</span><input id="board-search" type="search" aria-label="Find item" placeholder="Find item" value="${esc(state.search)}"></label><div class="actions">${button('Find ideas','research')}${button('Prioritise','prioritise')}${button('Check status','check-status')}</div></div><div class="board-top"><section class="fr impact-map" aria-label="Impact by effort"><span class="k">Impact × effort</span><div class="plot"><svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">${[10,30,50,70,90].map(x=>`<path d="M${x} 0V100"/>`).join('')}${[17,50,83].map(y=>`<path d="M0 ${y}H100"/>`).join('')}<path d="M10 83L90 17M10 50L50 17M50 83L90 50" class="iso"/></svg>${axisX}${axisY}${points || empty('No matching items')}</div></section>${detail}</div><div class="section-heading"><h2>By stage</h2><span class="hint">Value per effort, high first</span></div><div class="kanban-scroll"><section class="kanban">${cols}</section></div><p class="mono muted">parked ${state.items.filter(i=>i.status==='parked').length} · rejected ${state.items.filter(i=>i.status==='rejected').length}</p>`;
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
 const text=limited?`Provider limit · ${limited.name} · resets ${new Date(limited.empty_until).toLocaleString()}. Start now cannot override a provider limit.`:r.summary;
 return r.owner_started&&!['merged','cancelled'].includes(r.status)?`Owner-started${text?' · '+text:''}`:text;
}
// Mirrors MachineConfig::billing: unset fails safe to subscription unless only custom API connections use it.
function billingOf(config,name) {
 const users=Object.values(config.agents||{}).filter(agent=>(agent.accounts||[]).includes(name));
 return config.accounts?.[name]?.billing || (users.length&&users.every(agent=>agent.secret_ref)?'api':'subscription');
}
function canUndo(r) {const item=state.items.find(i=>i.id===r.item),step=item?.steps?.find(s=>s.n===r.step);return r.stage==='build'&&r.status==='merged'&&!String(r.branch||'').startsWith('owner/undo-')&&item?.status!=='shipped'&&step?.status==='built'&&!state.runs.some(o=>o.project===r.project&&o.item===r.item&&o.step===r.step&&o.stage==='build'&&o.status==='merged'&&o.id>r.id);}
function runActions(r) {return `<div class="run-actions">${r.status==='queued'?button('Start now','start-run',`data-id="${r.id}" ${runCooldown(r)?'disabled title="'+esc(runSummary(r))+'"':''}`):''}${r.status==='queued'&&['plan','research','prioritise','direction'].includes(r.stage)?button('Cancel','cancel-stage',`data-id="${r.id}"`):''}${r.stage==='build'&&r.status==='waiting_review'?button('Review yourself','review-run',`data-id="${r.id}"`):''}${r.stage==='build'&&r.agent!=='owner'&&['running','starting','checking'].includes(r.status)?button('Redirect','redirect-run',`data-id="${r.id}"`):''}${['running','starting','checking'].includes(r.status)?button('Stop','stop-run',`data-id="${r.id}"`):''}${canUndo(r)?button('Undo merge','undo-run',`data-id="${r.id}"`):''}${['needs_owner','waiting_owner'].includes(r.status)?button('Needs you','go-bridge','','small amber'):''}</div>`;}
function runLink(r,label) {return button(esc(label),'run',`data-id="${r.id}"`,'text-button mono record-link');}
function routeReason(r) {
 const reason=String(runSummary(r) || r.branch || '');
 if(!reason || ['stage complete','Queued','queued','Not ended','Not started'].includes(reason))return '';
 if(/Waiting for account (capacity|pacing)|provider limit|No enabled model|different review agent/.test(reason))return reason;
 return '';
}
function runRow(r) {
 const reason=routeReason(r);
 return `<div class="row routing-row"><span class="bullet"></span><div class="grow">${runLink(r,`${r.item}${r.step?'/'+r.step:''} · ${r.stage} · #${r.id}`)} <span class="quiet">${esc(r.agent || (r.status==='queued'?'Queued':'Unassigned'))}</span><p>${esc(runSummary(r) || r.branch || 'Queued')}</p>${reason?`<span class="routing-note mono" title="Why this run has not been dispatched">${esc(reason)}</span>`:''}</div>${runBadge(r)}${runActions(r)}</div>`;
}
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
 el.innerHTML=frame(`Run #${r.id} · ${esc(r.stage)}`,`<div class="actions wrap">${runBadge(r)}${record?button(esc(r.item)+' · Open item →','item',`data-id="${esc(r.item)}"`):''}${d.build_run?runLink({id:d.build_run},'Source build #'+d.build_run):''}${button('Back to runs','view','data-view="now"')}</div><p>${esc(runSummary(r) || 'No summary reported yet.')}</p><dl class="run-metadata">${fields.map(([k,v])=>`<div><dt class="k">${k}</dt><dd class="mono">${esc(v)}</dd></div>`).join('')}</dl>${verdict?`<p class="mono">Review: ${verdict.passed?'approved':'changes requested'} · ${esc(verdict.mode)} · ${esc(verdict.risk)}</p>`:''}${runActions(r)}${state.needs.some(n=>n.project===state.project&&(n.item===r.item || n.payload?.run===r.id))?button('Open pending decisions →','go-bridge'):''}${askButtons('run:'+r.id)}${answerList(state.answers,'run:'+r.id)}`)+`${proof?frame('Recorded verification',proof.checks?`<pre>${esc(proof.checks)}</pre>`:empty('No retained check output for this run.'))+frame('Work log',proof.work_log?`<pre>${esc(proof.work_log)}</pre>`:empty('No retained work log for this run.')):''}`;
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
 const cards=live.map(r=>{const d=details.find(d=>d.id===r.id)||{},pts=ss.filter(s=>s.run===r.id).reverse(),tokens=pts.reduce((n,s)=>n+s.input+s.output,0),cap=t.limits?.run_max_tokens || 0,reason=routeReason(r);return `<article class="fr run-instrument"><div><h2><span class="dot ${active(r.status)?'live':''}"></span>${esc(r.agent || 'Unassigned')}</h2><span class="mono quiet">${esc(r.account || 'No account')}</span><p>${runLink(r,r.item+' · '+r.stage+' · #'+r.id)}</p>${runBadge(r)}</div><div class="run-trace">${spark(pts.map(p=>({at:p.at,value:p.input+p.output})),{label:'Reported tokens per sample'})}<p class="mono quiet">› ${esc(runSummary(r) || 'Waiting for output')}</p><span class="hint">${pts.length} CLI usage report${pts.length===1?'':'s'} · ${d.started?'started '+time(d.started):'not started'} · ${esc(d.model || 'default model')}</span>${reason?`<span class="routing-note mono" title="Why this run has not been dispatched">${esc(reason)}</span>`:''}</div><div class="run-cap">${ring(tokens,cap,'Run token cap')}<span class="mono">${compact(tokens)} / ${compact(cap)}</span><span class="check-squares" aria-label="Verification state"><i class="${['checking','passed','merging','merged','waiting_review'].includes(r.status)?'done':''}" title="Build output received"></i><i class="${['passed','merging','merged','waiting_review'].includes(r.status)?'done':r.status==='checking'?'live':''}" title="Standard verification"></i><i class="${r.status==='merged'?'done':''}" title="Merge complete"></i></span>${runActions(r)}</div></article>`;}).join('');
 const queue=rows.filter(r=>['passed','merging','waiting_review','waiting_owner'].includes(r.status));
 const merge=`<div class="merge-track"><span class="merge-line"></span>${queue.map((r,i)=>`<div class="merge-position" style="left:${10+(i/(Math.max(1,queue.length)))*65}%">${runLink(r,r.item+'·'+r.step)}<i class="${r.status==='merging'?'live':''}"></i></div>`).join('')}<div class="merge-position main"><span>main</span><i></i></div></div>${!queue.length?'<p class="hint">Merge queue is empty.</p>':''}`;
 const old={innerHTML:''};nowMap(old);
 el.innerHTML=`${cards || frame('Workers',empty(projectObj()?.paused?'Factory paused.':'No active workers.'))}${frame('Merge queue → main',merge)}${old.innerHTML}${frame('Decisions · recorded',t.decisions?`<pre class="decision-trailers">${esc(t.decisions)}</pre>`:empty('No Decision trailers have been recorded.'))}`;
}
function usageAccount(account) {
 const report=account.provider_usage;
 if(report?.available!==true || !Array.isArray(report.windows))return account;
 const windows=report.windows.filter(w=>Number.isFinite(w.used_percent)&&w.used_percent>=0&&w.used_percent<=100&&w.seconds>0&&w.reset_unix>0).map(w=>({
  ...w,capacity:100,used:w.used_percent,source:'provider',reserved:0,
  reset:new Date(w.reset_unix*1000).toISOString(),start:new Date((w.reset_unix-w.seconds)*1000).toISOString()
 }));
 if(!windows.length)return account;
 return {...account,scheduling_windows:account.windows,recorded_reserved:account.reserved,reserved:0,windows,
  limit_observed_at:report.observed_at_unix?new Date(report.observed_at_unix*1000).toISOString():null,
  limit_stale:!report.observed_at_unix||Date.now()/1000-report.observed_at_unix>1800||windows.some(w=>w.expired)};
}
function usage(el) {
 el.innerHTML=usageOverview(state,(state.telemetry.accounts||[]).map(usageAccount));
}
function routeEditor(config,stage,route) {
 const workers=Array.isArray(route)?route:[];
 const rows=workers.map((worker,i)=>{
  const value=typeof worker==='string'?worker:String(worker);
  const options=Object.keys(config.agents || {}).map(name=>`<option value="${esc(name)}" ${name===value.split(':')[0]?'selected':''}>${esc(name)}</option>`).join('');
  return `<div class="route-row" data-index="${i}"><select class="route-agent" aria-label="Model for group position ${i+1}">${options || '<option value="">No models</option>'}</select><input class="route-model" aria-label="Provider model for group position ${i+1}" value="${esc(value.includes(':')?value.slice(value.indexOf(':')+1):'')}" placeholder="CLI default"><button class="small amber" data-action="remove-route-row" aria-label="Remove group position ${i+1}">×</button></div>`;
 }).join('');
 const open=state.routeOpen===stage;
 const summary=Array.isArray(route)?workers.join(' → '):route?'Different vendor from builder':stage==='repair'?'Same as the failed stage · set a cheap model to reformat bad answers':'Automatic · enabled connections';
 return `<div class="route-editor ${open?'expanded':''}" data-stage="${esc(stage)}"><button class="route-group-summary" data-action="toggle-route-group" data-stage="${esc(stage)}" aria-expanded="${open}" aria-controls="route-body-${stage}"><span class="group-glyph">⌘</span><strong>${esc(stage)}</strong><span class="mono group-members">${esc(summary||'Automatic · enabled connections')}</span><span class="group-count">${workers.length?workers.length+' models':'Policy'}</span><span class="group-chevron">${open?'−':'+'}</span></button><div class="route-group-body" id="route-body-${stage}" ${open?'':'hidden'}>${route&&!Array.isArray(route)?'<p class="hint">Different-vendor review policy. Saving an explicit group replaces this policy.</p>':''}<div class="route-rows">${rows || '<p class="hint">Empty. Holt chooses enabled models using their default order.</p>'}</div><label class="add-route"><select class="route-new" aria-label="Add model to ${esc(stage)} group">${Object.keys(config.agents || {}).map(name=>`<option value="${esc(name)}">${esc(name)}</option>`).join('') || '<option value="">No models</option>'}</select><input class="route-new-model" aria-label="Provider model to add to ${esc(stage)}" placeholder="CLI default">${button('Add to group','add-route-row',`data-stage="${esc(stage)}"`,'small')}</label><div class="actions">${button('Save route group','save-route',`data-stage="${esc(stage)}"`,'small primary')}${button('Clear group','clear-route',`data-stage="${esc(stage)}"`,'small')}</div></div></div>`;
}
// Two roles cover a one-developer setup: the brain thinks on your clicks, the muscle builds on its own.
const BRAIN=['direction','research','prioritise','plan'],MUSCLE=['build','repair'];
function currentRoles(){const first=stage=>(state.routes?.[stage]||[])[0]?.split(':')[0]||'';const brain=first('plan'),muscle=first('build');return {brain,muscle,reviews:first('review')&&first('review')===muscle?'muscle':'brain'};}
function roles(config) {
 const names=Object.keys(config.agents||{}).filter(n=>config.agents[n].enabled!==false),r=currentRoles();
 const pick=(id,value)=>`<select id="${id}" aria-label="${id==='role-brain'?'Brain model':'Muscle model'}"><option value="">Automatic</option>${names.map(n=>`<option value="${esc(n)}" ${n===value?'selected':''}>${esc(n)} · ${billingOf(config,(config.agents[n].accounts||[])[0])}</option>`).join('')}</select>`;
 return frame('Brain and muscle',`<div class="roles"><label><span class="k">Brain · plans, direction, research</span>${pick('role-brain',r.brain)}<span class="hint">Runs when you click. Use your frontier subscription.</span></label><label><span class="k">Muscle · builds and repairs</span>${pick('role-muscle',r.muscle)}<span class="hint">Runs on its own. Use a cheap API model.</span></label><fieldset><legend class="k">Per-step reviews</legend><label><input type="radio" name="role-reviews" value="brain" ${r.reviews==='brain'?'checked':''}> Brain · waits for your click</label><label><input type="radio" name="role-reviews" value="muscle" ${r.reviews==='muscle'?'checked':''}> Muscle · automatic</label></fieldset></div><div class="actions">${button('Save roles','save-roles','','primary')}</div>`);
}
function models(el) {
  const config=state.config || {agents:{}},models=modelDirectory(config),t=state.telemetry,stages=['direction','research','prioritise','plan','build','prereview','review','review_guarded','status','repair'];
 state.modelsOpen=true;
 const activeStage=stages.includes(state.modelStage)?state.modelStage:'build';
 el.innerHTML=`<div class="page-intro"><h1>Models</h1><button class="primary" data-action="add-custom-model" ${state.modelBusy?'disabled':''}>+ Add provider</button></div>${roles(config)}${frame('Connections',modelDirectoryContent(state))}<details class="models-advanced" data-advanced ${state.modelsAdvanced?'open':''}><summary>Advanced · accounts, limits and per-stage route groups</summary>${accountsSection(config)}${frame('Limit estimates',config.agents?Object.entries(config.agents).map(([name,agent])=>`<article class="account-editor"><div class="account-head"><div><span class="k">${agent.enabled?'Enabled':'Disabled'}</span><h3>${esc(name)}</h3><p class="mono">${esc(agent.adapter)} · ${esc((agent.accounts||[]).join(', ')||'no accounts')}</p></div><span class="account-badge">${agent.secret_ref?'CUSTOM':'CLI'}</span></div><div class="limit-grid">${(agent.accounts||[]).map(account=>{const a=config.accounts?.[account]||{},fields=(a.windows||[]).map(w=>`<label>${esc(w)}${a.guess?.[w]&&w===a.windows[0]?' · active':''}<input data-account="${esc(account)}" data-field="${esc(w)}" value="${esc(a.guess?.[w]||'')}" placeholder="No estimate"></label>`).join('');return `<div class="limit-row"><strong class="mono">${esc(account)}</strong><span class="mono quiet">${a.windows?.length?a.windows.join(' / '):'No window'}</span>${fields}<label>Reserve %<input data-account="${esc(account)}" data-field="reserve" value="${esc((a.reserve||0)*100)}"></label><label>Owner hours<input data-account="${esc(account)}" data-field="owner_hours" value="${esc(a.owner_hours||'')}"></label><label>USD cap<input data-account="${esc(account)}" data-field="monthly_cap_usd" value="${esc(a.monthly_cap_usd||'')}"></label></div>`;}).join('')||'<p class="hint">No pacing profile attached.</p>'}</div><div class="actions"><button class="small" data-action="save-limits" data-name="${esc(name)}">Save limits</button>${button('Connection','edit-connection',`data-name="${esc(name)}"`)}${agent.secret_ref?'':(agent.accounts||[]).map(account=>button(agent.accounts.length>1?`Remove ${esc(account)}`:'Remove account','remove-account',`data-name="${esc(account)}"`,'amber')).join('')}</div></article>`).join(''):empty('No models configured.'))}${routingVisual(state,stages,activeStage,models)}${frame('Route groups',stages.map(stage=>routeEditor(config,stage,state.routes?.[stage])).join(''))}</details>`;
}
function metricLimit(name){return name==='overhead'?state.telemetry.budget_overhead:name==='revert_rate'?.2:name==='verify_failure_rate'?.3:name==='duplication'?.2:name==='audit_missed'?0:name==='missed_bugs'?0:name==='work_off_direction'?0:name.endsWith('_check_failed')?0:null;}
function metricFlag(m){const limit=metricLimit(m.name);return limit!==null && m.value>limit;}
function health(el) {
 const hist=state.telemetry.health?.history || [],groups=new Map();for(const m of hist){if(!groups.has(m.name))groups.set(m.name,[]);groups.get(m.name).push(m);}
 const actions={overhead:'Research interval stretches above the budget',revert_rate:'Repeated reverts require stricter review',verify_failure_rate:'Repeated failures prompt smaller steps',duplication:'Large duplicate changes can queue a refactor',churn:'Inspect frequently changed files',missed_bugs:'Bug work raises review strictness',work_off_direction:'Approved work outside direction is flagged in the digest'};
 const reviews=state.telemetry.reviews || [];
 el.innerHTML=`${stageRing(samples(),state.telemetry.budget_overhead??.15)}<p class="hint">Last 30 days · audit sample ${fmt((state.telemetry.audit_rate || 0)*100)}% · reported CLI tokens only</p>${routeTable(state.telemetry.route_stats)}${frame('Measured project health',groups.size?[...groups].map(([name,series])=>{const m=series[0],flag=metricFlag(m),limit=metricLimit(name);return `<div class="metric-row ${flag?'flag':''}"><span>${esc(name.replaceAll('_',' '))}</span><div>${spark([...series].reverse(),{limit,label:name})}</div><strong>${fmt(m.value)}</strong><span class="metric-action">${esc(actions[name] || (name.endsWith('_check_failed')?'Configured project-tool result; inspect the health report':'Recorded measurement'))}</span><time class="muted mono">${date(m.at)}</time></div>`;}).join(''):empty('Metrics appear after a merge or daily health check.'))}<div class="review-classes">${['low','normal','guarded'].map(risk=>{const rr=reviews.filter(r=>r.risk===risk);return `<section><span class="k">${risk} · ${rr.filter(r=>r.caught).length}/${rr.length} caught</span><div class="review-bars">${Array.from({length:risk==='low'?1:risk==='normal'?2:3},()=>'<i></i>').join('')}</div><p class="hint">${risk==='low'?'Deterministic checks':risk==='normal'?'Checks and model review':'Checks, different-vendor review and security pass'}</p></section>`;}).join('')}</div>`;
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
const bugNo=i=>Number(i.id.split('-').pop());
// A bug thread is its item's record, runs and open decisions, read in run order.
function bugThread(i) {
 const say=(who,body)=>`<div class="row"><span class="mono quiet">${esc(who)}</span><div class="grow">${body}</div></div>`;
 const plan=i.steps?.length?say('plan',`${i.steps.map(s=>`<p>${glyph(s.status)} <span class="mono">${s.n}</span> ${esc(s.title)}${s.owner?' <span class="amber-text k">you</span>':''}</p>`).join('')}${(i.done_when || []).map(d=>`<p class="quiet">Done when: ${esc(d)}</p>`).join('')}`):'';
 const runs=mineRuns().filter(r=>r.item===i.id).sort((a,b)=>a.id-b.id),lastPlan=runs.findLastIndex(r=>r.stage==='plan');
 const rows=runs.map((r,n)=>say(r.stage+(r.step?' '+r.step:''),`${runBadge(r)} ${runLink(r,'#'+r.id)} <span class="quiet">${esc(runSummary(r) || '')}</span>`)+(n===lastPlan?plan:''));
 const end={built:'Merged: every step is built.',shipped:'Shipped.',parked:`Parked: ${i.reason || ''}`,rejected:`Rejected: ${i.reason || ''}`}[i.status];
 return [say('you',`<p style="white-space:pre-wrap">${esc(i.title)}</p>`),...(lastPlan<0?[plan]:[]),...rows,end?say('holt',esc(end)):''].join('')+mineNeeds().filter(n=>n.item===i.id).map(question).join('');
}
function debug(el) {
 const bugs=state.items.filter(i=>i.bug).sort((a,b)=>bugNo(b)-bugNo(a)),cur=bugs.find(i=>i.id===state.bugId) || bugs[0];
 const list=bugs.map(i=>{const w=itemWait(i);return `<button class="doc-entry ${i.id===cur?.id?'selected':''}" data-action="select-bug" data-id="${esc(i.id)}"><span class="mono">${esc(i.id)} ${badge(i.status)}</span><span>${esc(i.title)}</span><span class="${w.warn?'amber-text':'quiet'}">${esc(w.text)}</span></button>`;}).join('');
 el.innerHTML=`<div class="docs-layout"><aside class="doc-browser">${list || empty('No bugs reported yet.')}</aside><section class="doc-editor">${cur?frame(`${esc(cur.id)} · ${esc(cur.title)}`,bugThread(cur)):''}<div class="sticky-actions"><textarea id="bug-text" aria-label="Describe a bug" placeholder="What you did, what happened, what you expected">${esc(state.drafts[state.project+':bug'] || '')}</textarea>${button('Send','send-bug','','primary')}</div></section></div>`;
}
async function docs(el,version) {
 const list=await api('docs',{project:state.project});if(version!==renderVersion)return;state.docs=list;
 const selected=list.find(d=>d.path===state.docPath)||list[0];state.docPath=selected?.path || '';
 const key=state.project+':doc:'+state.docPath,text=state.drafts[key]??selected?.text??'',h=docHeader(text),original=selected?.text || '';
 const groups=['reference','review','research','unclassified'].map(kind=>{const rows=list.filter(d=>docHeader(d.text).kind===kind);return rows.length?`<section><h3 class="k">${kind} · ${rows.length}</h3>${rows.map(d=>`<button class="doc-entry ${d.path===state.docPath?'selected':''}" data-action="select-doc" data-path="${esc(d.path)}"><span class="mono">${esc(d.path.replace(/^docs\//,''))}</span><span class="quiet">${esc(docHeader(d.text).paths || kind)}${d.code_changed?' · code changed':''}</span>${d.code_changed?'<span class="amber-text k">Review freshness</span>':''}</button>`).join('')}</section>`:'';}).join('');
 el.innerHTML=`<div class="section-heading"><span class="hint">${list.length} documents · saves straight to main, no task queue</span>${button('New document','new-doc')}</div><div class="docs-layout"><aside class="doc-browser">${groups || empty('No documents yet')}</aside><section class="doc-editor">${selected?`<h2 class="mono">${esc(selected.path)}</h2><p class="hint">${selected.updated?'Updated '+date(selected.updated*1000):'No commit timestamp'}${selected.code_changed?' · governed code changed after this document':''}</p><div class="doc-metadata"><label>Kind<select id="doc-kind">${['reference','review','research'].map(k=>`<option ${h.kind===k?'selected':''}>${k}</option>`).join('')}</select></label><label>Paths · comma separated<input id="doc-paths" value="${esc(h.paths)}" ${h.kind!=='reference'?'disabled':''}></label></div><textarea id="doc-body" aria-label="Document source" spellcheck="false">${esc(h.body)}</textarea><div class="sticky-actions"><span id="draft-status" class="mono muted">${text===original?'No unsaved changes':'Unsaved document draft'}</span>${button('Discard','discard-doc')}${button('Save','save-doc','','primary')}</div>${askButtons('doc:'+selected.path)}${answerList(state.answers,'doc:'+selected.path)}`:empty('Create a document to begin.')}</section></div>`;
}
function accountsSection(config) {
 const modelRows=Object.entries(config.agents||{}).filter(([,agent])=>!agent.secret_ref).map(([id])=>`<option value="${esc(id)}">${esc(id)}</option>`).join('');
 const accountCards=Object.entries(config.accounts||{}).map(([name,a])=>{
  const owners=Object.entries(config.agents||{}).filter(([,agent])=>agent.accounts.includes(name)).map(([id])=>id),attach=Object.entries(config.agents||{}).filter(([id,agent])=>agent.secret_ref==null&&!agent.accounts.includes(name)&&!owners.includes(id)).map(([id])=>id);
  const detachable=owners.filter(model=>config.agents[model].accounts.length>1);
  const owner=!!a.owner_hours;
  return `<article class="account-editor"><div class="account-head"><div><span class="k">${owners.length?owners.length===1?'Model account':'Shared pacing profile':'Unlinked account'}</span><h3>${esc(name)}</h3><p class="mono">${esc(owners.join(' · ')||'Not attached to a model')} · ${esc((a.windows||[]).join(' / ')||'monthly USD')}</p></div><span class="account-badge">${owners.length?'Attached':'Detached'}</span></div><div class="account-fields"><label>Owner hours<input data-account="${esc(name)}" data-field="owner_hours" value="${esc(a.owner_hours||'')}" placeholder="09:00-19:00"></label><label>Reserve <span class="mono">${fmt((a.reserve||0)*100)}%</span><input type="range" min="0" max="100" step="5" data-account="${esc(name)}" data-field="reserve" value="${(a.reserve||0)*100}"></label><label>Monthly cap USD<input type="number" min="0" step="0.01" data-account="${esc(name)}" data-field="monthly_cap_usd" value="${a.monthly_cap_usd||''}" placeholder="No USD cap"></label><label>Billing<select data-account="${esc(name)}" data-field="billing"><option value="">Auto · ${esc(billingOf({agents:config.agents},name))}</option>${[['subscription','Subscription · owner clicks only'],['api','API key · may run automatically']].map(([v,l])=>`<option value="${v}" ${a.billing===v?'selected':''}>${l}</option>`).join('')}</select></label></div><div class="owner-hours-strip" aria-hidden="true">${Array.from({length:24},(_,h)=>{const parts=(a.owner_hours||'').split('-').map(s=>Number(s.split(':')[0]));const inside=parts.length===2&&(parts[1]>parts[0]?h>=parts[0]&&h<parts[1]:h>=parts[0]||h<parts[1]);return `<i class="${inside?'owner':''}" title="${h}:00"></i>`;}).join('')}</div><div class="account-actions">${button('Save limits','save-account',`data-name="${esc(name)}"`,'primary')}${button('Rename','rename-account',`data-name="${esc(name)}"`)}${owners.map(model=>button('Connection','edit-connection',`data-name="${esc(model)}"`)).join('')}${detachable.map(model=>button('Detach','unlink-account',`data-name="${esc(name)}" data-model="${esc(model)}"`)).join('')}${owners.length?'':`<select class="account-link-model" id="link-${esc(name)}">${attach.map(model=>`<option>${esc(model)}</option>`).join('')}</select>${button('Attach','link-account',`data-name="${esc(name)}" ${attach.length?'':'disabled'}`)}`}${button('Delete account','remove-account',`data-name="${esc(name)}"`,'amber')}</div></article>`;
 }).join('');
 return `<section class="fr"><div><div class="section-heading"><div><h2>Accounts</h2></div>${button('Add account','add-account',`data-model="${esc(Object.keys(config.agents||{})[0]||'')}"`)}</div>${accountCards||empty('No accounts configured. Open Models and connect one to create its account.')}${Object.keys(config.agents||{}).length?`<div class="account-add"><label>Attach a new account to model<select id="new-account-model">${modelRows}</select></label></div>`:''}</div></section>`;
}
async function setup(el) {
 const config=state.config || {agents:{},accounts:{},runners:{},devices:{}};
 const limits=config.limits||{};
 el.innerHTML=`<section class="setup-step"><span class="setup-number">01</span><div><h2>Foreman</h2><p class="quiet">${state.online?'Running locally · owner-only Unix socket':'Start the foreman to add projects and run workers.'}</p>${!state.online?button('Start foreman','start-foreman','','primary'):''}</div></section><section class="setup-step"><span class="setup-number">02</span><div><h2>Workers &amp; autonomy</h2><div class="settings-grid"><label>Maximum active workers<input id="max-parallel-runs" type="number" min="1" max="32" step="1" value="${esc(limits.max_parallel_runs||1)}"></label><label>Per-run token cap<input id="run-max-tokens" type="number" min="1" step="1" value="${esc(limits.run_max_tokens||'')}"></label><label>Run timeout · seconds<input id="run-timeout-seconds" type="number" min="1" step="1" value="${esc(limits.run_timeout_seconds||'')}"></label><label>Autonomy<select id="autonomy">${[['split','Split · plan on your clicks, build on API keys'],['full','Full · everything automatic on API keys']].map(([v,l])=>`<option value="${v}" ${(config.autonomy||'split')===v?'selected':''}>${l}</option>`).join('')}</select></label></div>${button('Save worker capacity','save-limits-settings','','primary')}</div></section><section class="setup-step"><span class="setup-number">03</span><div><h2>Runners &amp; devices</h2>${Object.entries(config.runners || {}).map(([n,r])=>`<div class="row"><span class="mono">${esc(n)}</span><span class="quiet">${esc(r.labels.join(' · '))}</span></div>`).join('') || '<p class="hint">Local runner is available.</p>'}${Object.entries(config.devices || {}).map(([n,d])=>`<div class="row"><span class="mono">${esc(n)}</span><span class="quiet mono">${esc(d.port)} · ${esc(d.runner)}</span></div>`).join('')}${button('Detect serial ports','detect-devices')}<details><summary>Add runner</summary><div class="settings-grid"><label>Name<input id="runner-name" placeholder="local-lab"></label><label>Labels · comma separated<input id="runner-labels" placeholder="macos, arm64"></label></div>${button('Save runner','save-runner')}</details><details><summary>Add device</summary><div class="settings-grid"><label>Name<input id="device-name" placeholder="test-board"></label><label>Serial port<input id="device-port" placeholder="/dev/cu.usbmodem…"></label><label>Runner<select id="device-runner"><option>local</option>${Object.keys(config.runners || {}).filter(n=>n!=='local').map(n=>`<option>${esc(n)}</option>`).join('')}</select></label></div>${button('Save device','save-device')}</details><div id="serial-results"></div></div></section>${frame('Projects',state.projects.map(p=>`<div class="row"><div class="grow"><h3>${esc(p.name)}</h3><p class="mono">${esc(p.path)}</p></div>${badge(p.paused?'paused':'running')}</div>`).join('') || empty('No projects yet.'))}`;
}
// First launch: the three things Holt needs before it can work, in order.
function welcome(el) {
 el.innerHTML=`<section class="setup-step"><span class="setup-number">01</span><div><h2>Foreman</h2><p class="quiet">${state.online?'Running locally · owner-only Unix socket':'Start the foreman to add projects and run workers.'}</p>${!state.online?button('Start foreman','start-foreman','','primary'):''}</div></section><section class="setup-step"><span class="setup-number">02</span><div>${modelPanel(state)}</div></section><section class="setup-step"><span class="setup-number">03</span><div><h2>Project</h2>${button('Add a project','add-project','',state.online?'primary':'')}</div></section>`;
}
async function refreshModels() {
 if(state.modelBusy)return;
 state.modelBusy=true;
 try {state.config=await api('machine_config');state.agentStatuses=await api('agents_status');}
 finally {state.modelBusy=false;await renderView();}
}
async function addProject(el) {
 const w=state.wizard || (state.wizard={step:0,path:'',project:'',config:'',direction:'',checks:'',share:1});
 const names=['Folder','Configuration','Direction','Check','Share'];
 let body='';
 if(w.step===0)body=`<label>Full path to an existing Git repository<input id="wizard-path" placeholder="/Users/you/Projects/my-project" value="${esc(w.path)}"></label><p class="hint">A clean repository on main.</p>`;
 if(w.step===1)body=`<textarea id="wizard-config" aria-label="Project configuration">${esc(w.config)}</textarea>`;
 if(w.step===2){
  const need=state.needs.find(n=>n.project===w.project&&n.kind==='direction'&&n.payload?.generated),drafting=state.runs.find(r=>r.project===w.project&&r.stage==='direction'&&!['merged','cancelled'].includes(r.status));
  const mode=`<div class="toggle-group">${button('Talk it through','wizard-mode',`data-mode="talk" aria-pressed="${!w.manual}"`)}${button('Write it myself','wizard-mode',`data-mode="manual" aria-pressed="${!!w.manual}"`)}</div>`;
  const thread=(need?.payload.request?.thread || []).map(t=>`<p class="hint">You: ${esc(t.owner)}</p>`).join('');
  const talk=drafting&&!need?(drafting.status==='needs_owner'?`<p class="amber-text">Drafting failed. Retry it in Bridge, or write it yourself.</p>`:`<p class="hint"><span class="dot live"></span> The brain is reading the repo and drafting every section. This updates when it is ready.</p>`)
   :need?`${thread}<pre class="direction-draft">${esc(need.payload.draft)}</pre>${need.payload.questions?.length?`<ol class="direction-questions">${need.payload.questions.map(q=>`<li>${esc(q)}</li>`).join('')}</ol>`:''}<label>Reply<textarea id="wizard-reply" rows="3" placeholder="Answer the questions, or say what to change">${esc(w.reply || '')}</textarea></label><div class="actions">${button('Redraft','wizard-redraft')}${button('Approve this direction','wizard-approve','','primary')}</div>`
   :`<label>Your idea<textarea id="wizard-brief" rows="5" placeholder="A few lines: what it is, who it is for, and what matters most">${esc(w.brief || '')}</textarea></label><div class="actions">${button('Draft direction','wizard-draft','','primary')}</div>`;
  body=mode+(w.manual?`<textarea id="wizard-direction" aria-label="Project direction">${esc(w.direction)}</textarea>`:talk);
 }
 if(w.step===3)body=`${button('Run standard checks','wizard-check','','primary')}<pre>${esc(w.checks || 'Not run yet')}</pre>`;
 if(w.step===4)body=`<label>Project share · weight<input id="wizard-share" type="number" min="0.1" step="0.1" value="${w.share}"></label><p class="hint">Weight against your other projects; 1 is an equal split.</p>`;
 el.innerHTML=`<div class="page-intro"><span class="mono muted">${esc(w.path || 'New project')}</span><h1>${esc(w.project || 'Add project')}</h1></div><div class="wizard">${names.map((n,i)=>`<section class="wizard-step ${w.step===i?'current':''}"><div class="section-heading"><span class="k">0${i+1} · ${n}</span>${i<w.step?'<span class="quiet">✓</span>':''}</div>${w.step===i?body:''}</section>`).join('')}<div class="sticky-actions">${w.step>0?button('Back','wizard-back'):button('Cancel','go-bridge')}${button(w.step===4?'Finish · open Bridge':'Continue','wizard-next','','primary')}</div></div>`;
}
let saveAlt = null;
async function editor(title,text,onSave,label='Content',alt=null) {
 $('#editor-save').hidden=!onSave;$('#editor-alt').hidden=!alt;$('#editor-alt').textContent=alt?.[0]||'';saveAlt=alt?.[1]||null;
 $('#editor-error').hidden=true;$('#editor-title').textContent=title;$('#editor-label').textContent=label;$('#editor-text').value=text;$('#editor-text').readOnly=!onSave;saveEditor=onSave;$('#editor').showModal();$('#editor-text').focus();
}
async function openItem(id) {state.itemId=id;state.view='item';await renderView();}
async function renderItem(el) {
 const version=renderVersion,id=state.itemId;
 const [data,evidence]=await Promise.all([api('item',{project:state.project,id}),api('ui_item',{project:state.project,id})]);
 if(version!==renderVersion)return;state.currentItem=data;
 const i=data.record,pending=i.steps.filter(s=>['planned','building'].includes(s.status)),body=data.text.split('\n---\n').slice(1).join('\n---\n').trim();
 const ev=evidence.evidence || [],checked=ev.some(e=>e.checks),life=['idea','considering','planned','building','built','shipped'];
 const controls=`<div class="actions wrap">${['idea','considering'].includes(i.status)?button('Build','approve-idea','','primary')+button('Change and plan','change-idea')+button('Plan manually','plan-item'):''}${!['shipped','rejected','parked'].includes(i.status)?(i.reserved_by?button(`Release · ${esc(i.reserved_by)}`,'reserve-item','data-release="true"'):button('Reserve','reserve-item')):''}${button('Edit details','edit-item')}${pending.some(s=>s.owner)?button('Submit your branch','submit-owner'):''}${pending.length?button(pending.every(s=>s.owner)?'Return to workers':'Take ownership',pending.every(s=>s.owner)?'give-item':'take-item'):''}${!['shipped','rejected','parked'].includes(i.status)?button('Park','park-item'):''}${button('Back to Board','go-board')}</div>`;
 el.innerHTML=`<div class="item-heading"><div class="section-heading"><span class="mono">${esc(i.id)}</span>${badge(i.status)}</div><h1>${esc(i.title)}</h1>${controls}<div class="item-magnitudes">${[['Impact',i.impact],['Effort',i.effort],['Value',value(i).toFixed(2)]].map(([k,v])=>`<div><strong>${v}</strong><span class="k">${k}</span></div>`).join('')}</div><div class="lifecycle">${life.map((st,n)=>`${n?'<span class="edge"></span>':''}<div class="${i.status===st?'current':''}">${glyph(st)}${st}</div>`).join('')}</div><div class="item-layout"><section>${takeView(state.answers,i)}${frame('Context',`<p style="white-space:pre-wrap">${esc(body || 'Add the goal and context to this idea.')}</p>`)}${frame('Steps',i.steps.length?i.steps.map(st=>{const merged=state.runs.find(r=>r.project===state.project&&r.item===i.id&&r.step===st.n&&canUndo(r));return `<div class="row"><span class="mono">${st.n}</span><div class="grow"><h3>${esc(st.title)}</h3><p class="mono">${st.owner?'owner · ':''}${esc(st.effort)}${st.irreversible?' · irreversible: '+esc(st.irreversible):''}</p></div>${merged?button('Undo merge','undo-run',`data-id="${merged.id}"`):''}${badge(st.status)}</div>`;}).join(''):empty('No plan yet.'))}${frame('Done when',i.done_when.length?i.done_when.map(o=>`<div class="outcome"><span>○</span><div>${esc(o)}<p class="evidence-badge">${checked?'Verification output recorded below; inspect it against this outcome.':'No verification evidence recorded yet.'}</p></div></div>`).join(''):empty('Define a verifiable outcome when planning.'))}${frame('Report',`<pre>${esc(evidence.report || 'No report yet.')}</pre>`)}</section><aside class="item-evidence">${frame('Ask',askButtons('item:'+i.id)+answerList(state.answers,'item:'+i.id))}${frame('Checks & diff',ev.length?ev.map(e=>`<details><summary>Run #${e.run} · step ${e.step}</summary><pre>${esc(e.checks || 'No recorded standard-check output.')}</pre>${e.diff?.trim()?diffView(e.diff):'<pre>No unmerged diff against main.</pre>'}</details>`).join(''):empty('No worker evidence yet.'))}${frame('Work log',ev.some(e=>e.work_log)?ev.filter(e=>e.work_log).map(e=>`<details open><summary>Run #${e.run}</summary><pre>${esc(e.work_log)}</pre></details>`).join(''):empty('Work logs appear when a worker records progress.'))}${frame('Record history',`<pre>${esc(evidence.history || 'No commits recorded.')}</pre>`)}</aside></div><p class="mono muted">${esc(i.source)} · .factory/items/${esc(i.id)}.md</p>`;
}
async function planItem() {
 const {record:i,text}=state.currentItem;
 const outcome=await ask('What must be true when this task is done?');if(!outcome)return;
 const body=text.split('\n---\n').slice(1).join('\n---\n');const yaml=JSON.stringify;
 const planned=`---\nid: ${i.id}\ntitle: ${yaml(i.title)}\nkind: plan\nstatus: planned\nimpact: ${i.impact}\neffort: S\nsource: owner\ndepends_on: []\ndone_when:\n  - ${yaml(outcome)}\nsteps:\n  - { n: 1, title: ${yaml(i.title)}, effort: S, status: planned }\n---\n${body || i.title}\n`;
 await api('write_item',{project:state.project,id:i.id,text:planned});await refresh();
}
$('#editor').addEventListener('close',()=>{$('#editor [data-plan]')?.remove();saveEditor=null;saveAlt=null;});
$('#editor-save').onclick=async()=>{if(!saveEditor)return;const b=$('#editor-save');b.disabled=true;try{await saveEditor($('#editor-text').value);$('#editor').close();clearError();await refresh();}catch(e){$('#editor-error').textContent=String(e);$('#editor-error').hidden=false;}finally{b.disabled=false;}};
$('#editor-alt').onclick=async()=>{if(!saveAlt)return;const b=$('#editor-alt');b.disabled=true;try{await saveAlt($('#editor-text').value);$('#editor').close();clearError();await refresh();}catch(e){$('#editor-error').textContent=String(e);$('#editor-error').hidden=false;}finally{b.disabled=false;}};
async function act(action,el) {
 clearError();
 switch(action) {
 case 'open-main':await invoke('open_main',{project:el.dataset.project || null,item:el.dataset.id || null});break;
 case 'pause-everything':await api('pause');await refresh();break;
 case 'help':state.guide=!state.guide;nav();$('#guide').innerHTML=state.guide?guide():'';break;
 case 'toggle-more':state.moreOpen=!state.moreOpen;nav();break;
 case 'approve-direction':await api('approve_direction',{project:state.project});await refresh();break;
 case 'up-toggle':{const id=el.dataset.id;state.upSkip=state.upSkip.includes(id)?state.upSkip.filter(x=>x!==id):[...state.upSkip,id];await renderView();break;}
 case 'up-open':state.upOpen=state.upOpen===el.dataset.id?'':el.dataset.id;await renderView();break;
 case 'up-all':state.upAll=!state.upAll;await renderView();break;
 case 'up-reject':{const id=el.dataset.id,reason=upState().proposed[id]||'Rejected from Next';await api('move_item',{project:state.project,id,status:'rejected',reason});await refresh();break;}
 case 'start-up':{const {picked}=upState();if(projectObj()?.paused)await api('resume',{project:state.project});for(const i of picked)await api('approve_idea',{project:state.project,id:i.id});state.upSkip=[];await refresh();break;}
 case 'find-work':{const note=$('#find-note').value.trim(),params={project:state.project};if(note)params.note=note;if(projectObj()?.paused)await api('resume',{project:state.project});await api('research',params);await refresh();break;}
 case 'go-decisions':state.view='bridge';await renderView();$('.decisions')?.scrollIntoView?.({block:'start',behavior:'instant'});break;
 case 'run':state.runId=Number(el.dataset.id);state.view='run';await renderView();break;
 case 'select-item':state.selected=el.dataset.id;board($('#content'));break;
 case 'board-filter':state.boardReady=el.dataset.filter==='ready';board($('#content'));break;
 case 'toggle-shipped':state.showShipped=!state.showShipped;board($('#content'));break;
 case 'choose-option':state.choices[el.dataset.id]=Number(el.dataset.index);await renderView();break;
 case 'toggle-status':{const skip=state.statusSkip[el.dataset.question] ||= [],i=Number(el.dataset.index);state.statusSkip[el.dataset.question]=skip.includes(i)?skip.filter(x=>x!==i):[...skip,i];await renderView();break;}
 case 'apply-status':{const n=state.needs.find(n=>String(n.id)===el.dataset.id),skip=state.statusSkip[n.id] || [],approved=n.payload.done.map((_,i)=>i).filter(i=>!skip.includes(i));if(!approved.length)throw Error('Tick at least one, or dismiss.');await api('answer',{id:n.id,answer:'approve',approved});delete state.statusSkip[n.id];await refresh();break;}
 case 'check-status':await api('check_status',{project:state.project});await refresh();break;
 case 'discard-direction':delete state.drafts[state.project+':direction'];direction($('#content'));break;
 case 'select-doc':state.docPath=el.dataset.path;await renderView();break;
 case 'discard-doc':delete state.drafts[state.project+':doc:'+state.docPath];await renderView();break;
 case 'save-doc':{const text=collectDoc();await api('write_doc',{project:state.project,path:state.docPath,text});delete state.drafts[state.project+':doc:'+state.docPath];await refresh();break;}
 case 'edit-connection':state.modelEdit=state.modelEdit===el.dataset.name?'':el.dataset.name;await renderView();break;
 case 'detect-devices':{const ports=await api('serial_ports');$('#serial-results').innerHTML=ports.length?ports.map(p=>`<div class="row mono">${esc(p)}</div>`).join(''):empty('No serial test devices detected.');break;}
 case 'save-runner':{const name=$('#runner-name').value.trim(),labels=$('#runner-labels').value.split(',').map(s=>s.trim()).filter(Boolean);if(!name||!labels.length)throw Error('Give the runner a name and at least one label.');const c=await api('machine_config');c.runners ||= {};if(c.runners[name])throw Error('That runner already exists. Edit it through Advanced settings.');c.runners[name]={labels};await api('write_machine_config',c);await refresh();break;}
 case 'save-limits-settings':{const c=await api('machine_config'),parallel=Number($('#max-parallel-runs').value),tokens=Number($('#run-max-tokens').value),timeout=Number($('#run-timeout-seconds').value);if(!Number.isInteger(parallel)||parallel<1||parallel>32)throw Error('Maximum active workers must be an integer from 1 to 32.');if(!Number.isInteger(tokens)||tokens<1)throw Error('Per-run token cap must be a positive integer.');if(!Number.isInteger(timeout)||timeout<1)throw Error('Run timeout must be a positive integer.');c.limits={...(c.limits||{}),max_parallel_runs:parallel,run_max_tokens:tokens,run_timeout_seconds:timeout};c.autonomy=$('#autonomy').value;await api('write_machine_config',c);state.config=await api('machine_config');await renderView();break;}
 case 'save-device':{const name=$('#device-name').value.trim(),port=$('#device-port').value.trim(),runner=$('#device-runner').value;if(!name||!port)throw Error('Give the device a name and serial port.');const c=await api('machine_config');c.devices ||= {};if(c.devices[name])throw Error('That device already exists. Edit it through Advanced settings.');c.devices[name]={runner,port};await api('write_machine_config',c);await refresh();break;}
 case 'save-account':{const c=await api('machine_config'),name=el.dataset.name;for(const node of document.querySelectorAll('[data-account]'))if(node.dataset.account===name){const k=node.dataset.field;c.accounts[name][k]=k==='reserve'?Number(node.value)/100:k==='monthly_cap_usd'?(node.value?Number(node.value):null):(node.value || null);}await api('write_machine_config',c);await refresh();break;}
 case 'save-limits':{const c=await api('machine_config'),agent=el.dataset.name;for(const node of document.querySelectorAll('[data-account]')){const account=node.dataset.account,k=node.dataset.field,a=c.accounts[account]||={windows:['5h','7d'],reserve:.3,guess:{}};a.guess??={};if(k==='reserve'){a.reserve=Number(node.value||0)/100;a.reserve=Math.max(0,Math.min(1,a.reserve));}else if(k==='monthly_cap_usd')a.monthly_cap_usd=node.value?Number(node.value):null;else if(k==='owner_hours'){a.owner_hours=node.value||null;if(a.owner_hours)a.windows=Array.from(new Set([...a.windows||[],'5h','7d']));}else if(node.value){a.guess[k]=Number(node.value);if(!a.windows.includes(k))a.windows.push(k);}}await api('write_machine_config',c);state.config=await api('machine_config');await renderView();break;}
case 'add-account':{const model=$('#new-account-model')?.value||el.dataset.model;if(!model)throw Error('Connect a model first.');const id=await ask(`Name the new account for ${model}`);if(!id)return;state.config=await api('add_account',{id,model});await renderView();break;}
 case 'rename-account':{const name=el.dataset.name,next=await ask(`Rename account “${name}”`,name);if(!next||next===name)return;state.config=await api('rename_account',{id:name,name:next});await renderView();break;}
 case 'link-account':{const id=el.dataset.name,model=$('#link-'+id)?.value;if(!model)throw Error('No model is available to attach.');state.config=await api('link_account',{id,model});await renderView();break;}
 case 'unlink-account':{const id=el.dataset.name,model=el.dataset.model;state.config=await api('unlink_account',{id,model});await renderView();break;}
 case 'remove-account':{const name=el.dataset.name,confirmed=await confirmAction(`Remove account “${name}”? Its limits are deleted; add it again to restore.`,'Remove');if(!confirmed)return;state.config=await api('remove_account',{id:name});await renderView();break;}
 case 'open-models':state.modelsOpen=true;await renderView();if(state.modelsOpen&&state.online)await refreshModels();break;
 case 'refresh':await refresh();break;
 case 'usage-period':state.usageDays=Number(el.dataset.value);usage($('#content'));break;
 case 'usage-mode':state.usageLeft=el.dataset.value==='left';usage($('#content'));break;
 case 'model-stage':state.modelStage=el.dataset.stage;models($('#content'));break;
 case 'toggle-route-group':state.routeOpen=state.routeOpen===el.dataset.stage?'':el.dataset.stage;models($('#content'));break;
 case 'pick-model-provider':state.modelProvider=el.dataset.provider;await renderView();break;
 case 'refresh-models':await refreshModels();break;
 case 'add-route-row':{
  const editor=$(`.route-editor[data-stage="${el.dataset.stage}"]`);
  if(!editor)throw Error('Route editor is unavailable.');
  const agent=editor.querySelector('.route-new')?.value;
  if(!agent)throw Error('Connect a model before adding it to a route group.');
  const model=editor.querySelector('.route-new-model')?.value.trim();
  const row=document.createElement('div');row.className='route-row';
  row.innerHTML=`<select class="route-agent"><option value="${esc(agent)}" selected>${esc(agent)}</option></select><input class="route-model" value="${esc(model)}" placeholder="CLI default"><button class="small amber" data-action="remove-route-row" aria-label="Remove route position">×</button>`;
  editor.querySelector('.route-rows .hint')?.remove();
  editor.querySelector('.route-rows')?.append(row);
  break;
 }
 case 'remove-route-row':el.closest('.route-row')?.remove();break;
 case 'save-route':{
  const stage=el.dataset.stage,editor=$(`.route-editor[data-stage="${stage}"]`);
  if(!editor)throw Error('Route editor is unavailable.');
  const workers=[...editor.querySelectorAll('.route-row')].map(row=>{
    const agent=row.querySelector('.route-agent')?.value,model=row.querySelector('.route-model')?.value.trim();
    if(!agent)throw Error('Every route position needs a connected model.');
    return model?`${agent}:${model}`:agent;
  });
  state.routes=await api('set_project_route',{project:state.project,stage,workers});
  await renderView();
  break;
 }
 case 'save-roles':{
  const brain=$('#role-brain').value,muscle=$('#role-muscle').value,reviews=document.querySelector('input[name="role-reviews"]:checked')?.value||'brain';
  const wanted={};for(const stage of BRAIN)wanted[stage]=brain;for(const stage of MUSCLE)wanted[stage]=muscle;wanted.review=reviews==='muscle'?muscle:brain;
  // A connection limited to some stages must be allowed the ones it now holds.
  for(const name of new Set(Object.values(wanted).filter(Boolean))){const agent=state.config.agents[name],need=Object.entries(wanted).filter(([stage,n])=>n===name&&STAGES.includes(stage)).map(([stage])=>stage);
   if(agent?.stages&&need.some(stage=>!agent.stages.includes(stage)))state.config=await api('update_connection',{name,stages:[...new Set([...agent.stages,...need])],price_input:agent.price?.input??'',price_output:agent.price?.output??''});}
  // Only a changed first choice is saved, so fallbacks and model IDs set under Advanced survive.
  const before=state.routes||{};for(const [stage,name] of Object.entries(wanted)){const now=before[stage],first=Array.isArray(now)?now[0]?.split(':')[0]||'':'';
   if(first!==name)state.routes=await api('set_project_route',{project:state.project,stage,workers:name?[name]:[]});}
  await renderView();break;
 }
 case 'clear-route':state.routes=await api('set_project_route',{project:state.project,stage:el.dataset.stage,workers:[]});await renderView();break;
 case 'add-custom-model':{
   const values=await customModelDialog(state.projects.map(project=>[project.name,project.name]));if(!values)return;
  const before=new Set(Object.keys(state.config.agents||{}));
  state.modelBusy=true;await renderView();
  try {
   const routed=values.route!=='0',project=values.project||state.project;
   state.config=await api('add_custom_model',{name:values.name,base_url:values.base_url,model:values.model,api_key:values.api_key,price_input:values.price_input,price_output:values.price_output,project,route_project:routed,route_stage:values.route==='0'?'both':values.route});
   const id=Object.keys(state.config.agents).find(id=>!before.has(id)&&state.config.agents[id].adapter==='holt-agent-opencode');
   if(!id)throw Error('The custom connection was saved but its identifier was not returned.');
   state.modelProvider='Custom connection';state.modelSearch='';
   state.agentStatuses[id]=await api('adapter_status',{adapter:'holt-agent-opencode',secret_ref:state.config.agents[id].secret_ref});
   if(routed&&project===state.project)state.routes=await api('route_snapshot',{project});
  } finally {state.modelBusy=false;await renderView();}
  break;
 }
 case 'save-connection':{
  const name=el.dataset.name,stages=STAGES.filter(stage=>$('#conn-stage-'+stage)?.checked);
  state.config=await api('update_connection',{name,stages,price_input:$('#conn-price-input')?.value??'',price_output:$('#conn-price-output')?.value??''});state.modelEdit='';await renderView();break;
 }
 case 'test-custom-model':{
  const name=el.dataset.name,connection=state.config.agents?.[name];if(!connection?.secret_ref)throw Error('Only custom connections can be tested.');
  state.modelBusy=true;await renderView();
  try {
   const result=await api('test_custom_model',{name});
   await editor(name+' · connection test',[result.test,'Keychain key present: '+(result.keychain_present?'yes':'no'),'Endpoint: '+(result.endpoint_host||'HTTPS endpoint'),'Connection: '+(result.status?.installed?'ready':'needs attention'),'Paid model request: no'].join('\n'),null,'The secret value is not shown or sent to this test.');
  } finally {state.modelBusy=false;await renderView();}
  break;
 }
 case 'remove-custom-model':{
  const name=el.dataset.name;if(!state.config.agents?.[name]?.secret_ref)throw Error('Only custom connections can be removed.');
  const confirmed=await ask(`Type REMOVE to delete custom connection “${name}” and its Keychain key`);
  if(confirmed!=='REMOVE')return;
  state.modelBusy=true;await renderView();
  try {await api('remove_custom_model',{name});state.config=await api('machine_config');delete state.agentStatuses[name];if(state.project)state.routes=await api('route_snapshot',{project:state.project});}
  finally {state.modelBusy=false;await renderView();}
  break;
 }
 case 'close-connection-details':{if($('#editor').open)$('#editor').close();break;}
 case 'toggle-model':{
  if(state.modelBusy)return;
  const name=el.dataset.name,connection=state.config.agents?.[name];if(!connection)throw Error('Model is not connected.');
  state.modelBusy=true;await renderView();
  try {state.config=await api('set_agent_enabled',{name,enabled:connection.enabled===false});}
  finally {state.modelBusy=false;await renderView();}
  break;
 }
 case 'connect-model':{
  if(state.modelBusy)return;
  const model=modelDirectory(state.config).find(model=>model.id===el.dataset.name&&!model.connected);if(!model)throw Error('Connection is already configured or unsupported.');
  state.modelBusy=true;await renderView();
  try {
   const config=await api('machine_config');config.agents ||= {};config.accounts ||= {};
   if(!config.agents[model.id]){
    config.agents[model.id]={adapter:model.adapter,accounts:[model.account],enabled:true};
    config.accounts[model.account] ??= {windows:model.windows,reserve:.3,guess:Object.fromEntries(model.windows.map(window=>[window,window==='7d'?20000000:2000000]))};
    await api('write_machine_config',config);
   }
   state.config=await api('machine_config');
   const adapter=state.config.agents[model.id].adapter;
   state.agentStatuses[model.id]=await api('adapter_status',{adapter});
  } finally {state.modelBusy=false;await renderView();}
  break;
 }
 case 'wizard-back':captureWizard();state.wizard.step=Math.max(0,state.wizard.step-1);await renderView();break;
 case 'wizard-check':{el.disabled=true;el.textContent='Checking…';try{const r=await api('check_project',{project:state.wizard.project});state.wizard.checks=r.output;state.wizard.checked=true;}catch(e){state.wizard.checks=String(e);state.wizard.checked=false;}await renderView();break;}
 case 'wizard-mode':captureWizard();state.wizard.manual=el.dataset.mode==='manual';await renderView();break;
 case 'wizard-draft':{captureWizard();const w=state.wizard;if(!w.brief?.trim())throw Error('Describe the idea in a few lines first.');await api('draft_direction',{project:w.project,brief:w.brief});await refresh();break;}
 case 'wizard-redraft':{captureWizard();const w=state.wizard,need=state.needs.find(n=>n.project===w.project&&n.kind==='direction'&&n.payload?.generated);if(!w.reply?.trim())throw Error('Write a reply for the brain first.');await api('answer',{id:need.id,answer:'redraft',note:w.reply});w.reply='';await refresh();break;}
 case 'wizard-approve':{const w=state.wizard,need=state.needs.find(n=>n.project===w.project&&n.kind==='direction'&&n.payload?.generated);await api('answer',{id:need.id,answer:'approve'});w.approved=true;w.step++;await refresh();break;}
 case 'wizard-next':{const w=state.wizard;captureWizard();if(w.step===0){if(!w.path)throw Error('Choose a repository path.');const known=state.projects.find(p=>p.path===w.path);const result=known || await api('add_project',{path:w.path});w.project=result.name;state.project=result.name;const [c,d]=await Promise.all([api('project_config',{project:w.project}),api('direction',{project:w.project})]);w.config=c.text;w.direction=d;}else if(w.step===1){await api('write_project_config',{project:w.project,text:w.config});w.checked=false;}else if(w.step===2){if(!w.manual&&!w.approved)throw Error('Approve a drafted direction, or choose Write it myself.');if(w.manual)await api('write_direction',{project:w.project,text:w.direction});}else if(w.step===3){if(!w.checked)throw Error('Run standard checks successfully before continuing.');}else {const c=await api('machine_config');c.projects[w.project].share=w.share;await api('write_machine_config',c);state.view='bridge';state.wizard=null;await refresh();break;}w.step++;await refresh();break;}

 case 'view':state.view=el.dataset.view;state.focusNeed=true;await renderView();break;
 case 'now-mode':state.nowMode=el.dataset.mode;await renderView();break;
 case 'go-bridge':state.view='bridge';state.focusNeed=true;await renderView();break;
 case 'go-board':state.view='board';await renderView();break;
 case 'go-direction':state.view='direction';await renderView();break;
 case 'start-foreman':el.disabled=true;el.textContent='Starting…';await invoke('start_foreman');await refresh();break;
 case 'add-project':state.view='addproject';state.wizard=null;await renderView();break;
 case 'toggle-project':{const p=state.projects.find(p=>p.name===state.project);await api(p?.paused?'resume':'pause',{project:state.project});await refresh();break;}
 case 'save-direction':{const key=state.project+':direction';await api('write_direction',{project:state.project,text:state.drafts[key]??$('#direction-text').value});delete state.drafts[key];state.view='bridge';await refresh();break;}
 case 'answer':{const n=state.needs.find(n=>String(n.id)===el.dataset.id);const params={id:n.id,answer:el.dataset.answer};if(state.choices[n.id]!==undefined)params.note='Owner selected: '+JSON.stringify((Array.isArray(n.payload?.options)?n.payload.options.filter(o=>typeof o==='object'&&o!==null):[])[state.choices[n.id]]);if(n.kind==='failed'&&n.payload.owner&&params.answer==='approve'){state.project=n.project;await openItem(n.item);break;}if(n.kind==='failed'&&params.answer==='approve')params.answer='retry';if(el.dataset.note){const note=await ask('Note for the retry',el.dataset.noteValue || '');if(note===null)return;params.note=note;}if(el.dataset.reason){const note=await ask('Why are you parking this item?','',['Not the right approach','Not needed any more','Too risky right now']);if(!note)return;params.note=note;}if(n.kind==='audit'&&params.answer==='missed'){const note=await ask('What did the checks miss?');if(!note)return;params.note=note;}if(n.kind==='release'){const version=await ask('Release version (local Git tag):',n.payload.version || 'v0.1.0');if(!version)return;params.version=version;}await api('answer',params);await refresh();break;}
 case 'item':await openItem(el.dataset.id);break;
 case 'ask':{const question=await ask(el.dataset.frontier==='true'?'Ask the frontier model':'Ask about this');if(!question)break;await api('ask',{project:state.project,target:el.dataset.target,question,frontier:el.dataset.frontier==='true'});await refresh();break;}
 case 'escalate':{const n=state.needs.find(n=>String(n.id)===el.dataset.id);await api('answer',{id:n.id,answer:'retry',escalate:true,note:'Escalated: retry this step on the frontier model (plan route).'});await refresh();break;}
 case 'drop-idea':await api('move_item',{project:state.project,id:state.itemId,status:'rejected',reason:"Dropped after Holt's take"});state.view='board';await refresh();break;
 case 'select-bug':state.bugId=el.dataset.id;debug($('#content'));break;
 case 'send-bug':{const text=$('#bug-text').value.trim();if(!text)throw Error('Describe the bug first.');const [title,...rest]=text.split('\n');const {id}=await api('new_item',{project:state.project,title:title.trim(),body:rest.join('\n').trim(),bug:true});delete state.drafts[state.project+':bug'];state.bugId=id;await api('approve_idea',{project:state.project,id});await refresh();break;}
 case 'plan-item':await planItem();break;
 case 'approve-idea':await api('approve_idea',{project:state.project,id:state.itemId});state.view='now';await refresh();break;
 case 'redraft-direction':{const n=state.needs.find(n=>String(n.id)===el.dataset.id);const note=await ask('Answer the questions or say what to change',state.wizard?.reply || '');if(!note)return;await api('answer',{id:n.id,answer:'redraft',note});await refresh();break;}
 case 'change-idea':{const note=await ask('What should the planner change about this idea?');if(!note)return;await api('approve_idea',{project:state.project,id:state.itemId,owner_changes:note});state.view='now';await refresh();break;}
 case 'reserve-item':{const release=!!el.dataset.release;if(release&&!await confirmAction(`Release ${state.itemId}? Other machines may start it once they pull.`,'Release'))return;await api('reserve',{project:state.project,id:state.itemId,release});await renderView();break;}
 case 'draft-direction':{const brief=await ask('Brief the direction you want for this project');if(brief){await api('draft_direction',{project:state.project,brief});state.view='now';await refresh();}break;}
 case 'research':await api('research',{project:state.project});state.view='now';await refresh();break;
 case 'prioritise':await api('prioritise',{project:state.project});state.view='now';await refresh();break;
 case 'take-item':await api('take',{project:state.project,id:state.itemId});await refresh();break;
 case 'give-item':await api('give',{project:state.project,id:state.itemId});await refresh();break;
 case 'edit-item':{const d=state.currentItem;await editor(`${d.record.id} · edit details`,d.text,text=>api('write_item',{project:state.project,id:d.record.id,text}),'Advanced item record');break;}
 case 'park-item':{const reason=await ask('Why are you parking this item?');if(reason){await api('move_item',{project:state.project,id:state.itemId,status:'parked',reason});await refresh();}break;}
 case 'submit-owner':{const i=state.currentItem.record;const step=await ask('Step number to submit',String(i.steps.find(s=>s.owner&&['planned','building'].includes(s.status)).n));if(!step)return;const branch=await ask('Committed local branch to verify and merge');if(!branch)return;await api('merge_owner',{project:state.project,id:i.id,step:Number(step),branch});state.view='now';await refresh();break;}
 case 'split-failed':{const n=state.needs.find(n=>String(n.id)===el.dataset.id);await api('split',{project:n.project,id:n.item,step:n.step});await refresh();break;}
 case 'diagnose':{await api('diagnose',{need:Number(el.dataset.id)});await refresh();break;}
 case 'retry-review':await api('retry_review',{id:Number(el.dataset.id)});state.view='now';await refresh();break;
 case 'review-run':state.reviewRunId=Number(el.dataset.id);state.reviewComments={};state.reviewNote='';state.view='review';await renderView();break;
 case 'comment-line':{const key=el.dataset.key,note=await ask(`Comment on ${key}`,state.reviewComments[key] || '');if(note===null)return;if(note.trim())state.reviewComments[key]=note.trim();else delete state.reviewComments[key];await renderView();break;}
 case 'remove-review-comment':delete state.reviewComments[el.dataset.key];await renderView();break;
 case 'approve-review':await api('approve_review',{id:state.reviewRunId,note:$('#review-note').value,diff:state.reviewDiff});state.view='now';await refresh();break;
 case 'request-changes':{const note=Object.entries(state.reviewComments).map(([key,text])=>`${key} — ${text}`).join('\n');await api('request_changes',{id:state.reviewRunId,note,diff:state.reviewDiff});state.view='now';await refresh();break;}
 case 'start-run':await api('start_run',{id:Number(el.dataset.id)});await refresh();break;
 // One owner click starts every run that waits only for one; each stays an owner start (SPEC §7.9).
 case 'start-brain':{for(const r of clickRuns())await api('start_run',{id:r.id});await refresh();break;}
case 'cancel-stage':await api('cancel_stage',{id:Number(el.dataset.id)});await refresh();break;
  case 'stop-run':await api('stop_run',{id:Number(el.dataset.id)});await refresh();break;
  case 'redirect-run':{const note=await ask('What should the worker do instead?');if(!note||!note.trim())return;await api('stop_run',{id:Number(el.dataset.id),note:note.trim()});await refresh();break;}
  case 'undo-run':{const reason=await ask('Why undo this merge?');if(!reason?.trim())return;await api('undo_run',{id:Number(el.dataset.id),reason:reason.trim()});await refresh();break;}
 case 'configure':{await editor('Machine configuration',JSON.stringify(await api('machine_config'),null,2),text=>api('write_machine_config',JSON.parse(text)),'Agents, accounts, runners, devices and project shares');break;}
 case 'edit-doc':{const d=state.docs[Number(el.dataset.index)];await editor(d.path,d.text,text=>api('write_doc',{project:state.project,path:d.path,text}));break;}
 case 'new-doc':{const name=await ask('Document name (without .md):');if(!name || !/^[a-zA-Z0-9_-]+$/.test(name))return;const path=`docs/${name}.md`;await editor(path,'---\nkind: research\n---\n# '+name+'\n',text=>api('write_doc',{project:state.project,path,text}));break;}
 }
}

function collectDoc(){const kind=$('#doc-kind').value,paths=$('#doc-paths').value.split(',').map(s=>s.trim()).filter(Boolean);return `---\nkind: ${kind}\n${kind==='reference'?'paths: '+JSON.stringify(paths)+'\n':''}---\n${$('#doc-body').value}`;}
function captureWizard(){const w=state.wizard;if(!w)return;if(w.step===0)w.path=$('#wizard-path').value.trim();if(w.step===1)w.config=$('#wizard-config').value;if(w.step===2){for(const [k,id] of [['direction','#wizard-direction'],['brief','#wizard-brief'],['reply','#wizard-reply']])if($(id))w[k]=$(id).value;}if(w.step===4)w.share=Number($('#wizard-share').value);}
document.addEventListener('input',e=>{
 const node=e.target;
  if(node.id==='model-search'){const pos=node.selectionStart;state.modelSearch=node.value;state.modelProvider='';Promise.resolve(state.view==='models'?models($('#content')):welcome($('#content'))).then(()=>{const next=$('#model-search');next?.focus();next?.setSelectionRange?.(pos,pos);});return;}
 if(node.id==='model-stage'){state.modelStage=node.value;models($('#content'));return;}
 if(node.id==='board-search'){const pos=node.selectionStart;state.search=node.value;board($('#content'));$('#board-search').focus();$('#board-search').setSelectionRange(pos,pos);return;}
 if(node.dataset?.directionSection){const key=state.project+':direction',text=state.drafts[key]??state.telemetry.direction,s=sections(text);s[node.dataset.directionSection]=node.value+'\n';state.drafts[key]=(s.preamble || '# Direction\n')+Object.entries(s).filter(([k])=>k!=='preamble').map(([k,v])=>'## '+k+'\n'+v).join('\n');$('#direction-text').value=state.drafts[key];$('#draft-status').textContent='Unsaved direction draft';}
 if(node.id==='review-note')state.reviewNote=node.value;
 if(node.id==='bug-text')state.drafts[state.project+':bug']=node.value;
 if(node.id==='direction-text'){state.drafts[state.project+':direction']=node.value;$('#draft-status').textContent='Unsaved direction draft';}
 if(['doc-body','doc-paths','doc-kind'].includes(node.id)){state.drafts[state.project+':doc:'+state.docPath]=collectDoc();$('#draft-status').textContent='Unsaved document draft';if(node.id==='doc-kind')$('#doc-paths').disabled=node.value!=='reference';}
});
document.addEventListener('click',e=>{const el=e.target.closest('[data-action]');if(el){e.preventDefault?.();act(el.dataset.action,el).catch(error);}});
document.addEventListener('toggle',e=>{const id=e.target?.dataset?.need;if(id)state.needOpen[id]=e.target.open;if(e.target?.dataset&&'advanced' in e.target.dataset)state.modelsAdvanced=e.target.open;},true);
$('#project').onchange=async e=>{state.project=e.target.value;await refresh();};$('#refresh').onclick=()=>refresh();
$('#pause-all').onclick=async()=>{try{await api('pause');await refresh();}catch(e){error(e);}};
const ideaText=text=>{const [title,...rest]=text.trim().split('\n');if(!title)throw Error('Give the idea a title.');return {title,body:rest.join('\n')};};
$('#new-idea').onclick=()=>editor('New idea','',async text=>{const {title,body}=ideaText(text);const {id}=await api('new_item',{project:state.project,title,body,take:true});state.itemId=id;state.view='item';},'First line: title. Remaining lines: goal and context. Save gets Holt\'s take; Build now skips it and starts planning.',['Build now',async text=>{const {title,body}=ideaText(text);const {id}=await api('new_item',{project:state.project,title,body,take:false});if(projectObj()?.paused)await api('resume',{project:state.project});await api('approve_idea',{project:state.project,id});state.view='now';}]);
function paletteEntries(){const entries=views.map(([id,label])=>({name:label,action:'view',el:{dataset:{view:id}}}));for(const el of document.querySelectorAll('[data-action]')){if(el.hidden||el.closest?.('[hidden]')||el.disabled||el.getAttribute?.('aria-disabled')==='true')continue;const name=(el.getAttribute?.('aria-label')||el.textContent||'').trim();if(name)entries.push({name,action:el.dataset.action,el});}const counts=entries.reduce((m,e)=>(m[e.name]=(m[e.name]||0)+1,m),{});return entries.filter(e=>counts[e.name]===1);}
async function palette(){const entries=paletteEntries(),chosen=await ask('Go to or do…','',[...new Set(entries.map(e=>e.name))]);if(!chosen)return;const hit=entries.find(e=>e.name===chosen.trim());if(hit)await act(hit.action,hit.el);}
document.addEventListener('keydown',e=>{const control=e.target?.closest?.('[role=button][data-action]');if(control&&['Enter',' '].includes(e.key)){e.preventDefault();return act(control.dataset.action,control).catch(error);}const editable=e.target?.isContentEditable||['INPUT','TEXTAREA','SELECT'].includes(e.target?.tagName),dialogOpen=$('#editor').open||$('#question').open;if((e.metaKey||e.ctrlKey)&&!e.altKey&&!editable&&!dialogOpen&&e.key.toLowerCase()==='k'){e.preventDefault();return palette().catch(error);}if(state.view==='bridge'&&!popover&&!editable&&!dialogOpen&&!e.ctrlKey&&!e.metaKey&&!e.altKey){const needs=decisions(),n=needs[Math.min(state.needIndex,needs.length-1)];if(n){if(e.key==='j'||e.key==='k'){e.preventDefault();state.needIndex=Math.max(0,Math.min(needs.length-1,state.needIndex+(e.key==='j'?1:-1)));state.focusNeed=true;return renderView().catch(error);}if(e.key==='?'){e.preventDefault();ask('Keys','',['j / k  Move selection','a  Approve','r  Reject with a reason','1–9  Choose an option','o  Open item']);return;}const digit=Number(e.key)-1,primary=['answer',{id:String(n.id),answer:n.kind==='audit'?'ok':n.kind==='publication'?'retry':'approve'}],map={a:primary,r:['irreversible','review'].includes(n.kind)||(n.kind==='failed'&&!n.payload?.owner)?['answer',{id:String(n.id),answer:'park',reason:'true'}]:null,o:n.item?['item',{id:n.item}]:null},pick=digit>=0&&digit<9&&(Array.isArray(n.payload?.options)?n.payload.options.filter(o=>typeof o==='object'&&o!==null):[])[digit]?['choose-option',{id:String(n.id),index:String(digit)}]:map[e.key];if(pick){e.preventDefault();return act(pick[0],{dataset:pick[1]}).catch(error);}}}if(e.key==='Escape'&&state.guide){state.guide=false;$('#guide').innerHTML='';nav();return;}if(e.key==='?'&&!['INPUT','TEXTAREA'].includes(e.target?.tagName)){act('help',{});return;}if(!e.metaKey || $('#editor').open || $('#question').open)return;if(e.key==='n'){e.preventDefault();if(e.shiftKey)act('add-project',{});else $('#new-idea').click();}if(e.key===','){e.preventDefault();state.view='setup';renderView().catch(error);}if(e.key==='p'){e.preventDefault();$('#pause-all').click();}const i=Number(e.key)-1;if(i>=0&&i<views.length){e.preventDefault();state.view=views[i][0];renderView().catch(error);}});
await refresh();
if(!popover)invoke('show_main_now').catch(error);
let updateTimer;
 await window.__TAURI__.event.listen('holt://event',()=>{clearTimeout(updateTimer);updateTimer=setTimeout(()=>{const talking=state.view==='addproject'&&state.wizard?.step===2&&!document.activeElement?.matches?.('textarea,input');if(!$('#editor').open && !$('#question').open && document.activeElement?.id!=='bug-text' && (talking || !['direction','docs','review','addproject','setup'].includes(state.view))){if(talking)captureWizard();refresh();}},200);});
await invoke('subscribe');

await window.__TAURI__.event.listen('holt://error',e=>error(e.payload));

// Dials keep local clock/reset labels fresh, without replacing focused fields or editor drafts.
if(typeof window.setInterval==='function')window.setInterval(()=>{if(!$('#editor').open&&!$('#question').open&&!['INPUT','TEXTAREA','SELECT'].includes(document.activeElement?.tagName)&&!(state.view==='models'&&state.routeOpen)&&!['direction','docs','review','setup','addproject'].includes(state.view))refresh().catch(error);},30000);

await window.__TAURI__.event.listen('holt://refresh',()=>refresh());
await window.__TAURI__.event.listen('holt://navigate',async e=>{if(e.payload.project)state.project=e.payload.project;await refresh(false);if(e.payload.item)await openItem(e.payload.item);else {state.view='bridge';await renderView();}});
