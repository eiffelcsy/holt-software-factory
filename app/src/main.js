const invoke = (...args) => window.__TAURI__.core.invoke(...args);
const api = (method, params = {}) => invoke('api', {method, params});
const $ = s => document.querySelector(s);
const esc = s => String(s ?? '').replace(/[&<>"']/g, c => ({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const state = {view:'bridge',project:'',projects:[],items:[],runs:[],needs:[],usage:[],events:[],online:false,dirty:false};
const views = [['bridge','Bridge'],['board','Board'],['now','Now'],['usage','Usage'],['direction','Direction'],['docs','Docs'],['setup','Setup']];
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
 $('#title').textContent = views.find(([id])=>id===state.view)?.[1] || 'Item';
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
  [state.runs,state.needs,state.usage]=await Promise.all([api('runs'),api('needs_you'),api('usage')]);
  state.items=state.project ? await api('items',{project:state.project}) : [];
  $('#updated').textContent=`UPDATED ${new Date().toLocaleTimeString([], {hour:'2-digit',minute:'2-digit'})}`;
 } catch(e) {state.online=false;if(state.view!=='setup')state.view='setup';}
 finally {refreshing=false;nav();if(render)await renderView();}
}
async function renderView() {
 nav();const el=$('#content');
 if (state.view==='setup') return setup(el);
 if (!state.project) {el.innerHTML=frame('Give Holt a project', '<p class="quiet">Add a Git repository, brief its direction, then choose work for the factory.</p>'+button('Add a project','add-project','','primary'));return;}
 if (state.view==='bridge') return bridge(el);
 if (state.view==='board') return board(el);
 if (state.view==='item') return renderItem(el);
 if (state.view==='now') return now(el);
 if (state.view==='usage') return usage(el);
 if (state.view==='direction') {const text=await api('direction',{project:state.project});el.innerHTML=frame('The direction that steers your factory',`<p class="hint">Write your vision, pillars, priorities and no-go list. Saving pauses the project until you approve the new direction.</p><textarea id="direction-text" aria-label="Project direction">${esc(text)}</textarea>`+button('Save direction','save-direction','','primary'));return;}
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
 const p=n.payload || {}; const label = p.choice || p.item || n.item || 'Project direction';
 const content=n.kind==='direction'?p.draft : p.report || (p.findings?.length ? p.findings.map(f=>`${f.kind}: ${f.path} · ${f.name}`).join('\n') : p.branch || 'Review this decision before continuing.');
 return `<div class="row"><div class="grow"><div class="queue-kind">◇ ${esc(n.kind)}</div><h3>${esc(label)}</h3><details><summary class="quiet">Read details</summary><pre>${esc(content)}</pre></details><div class="actions" style="margin-top:14px">${button(n.kind==='release'?'Approve release':n.kind==='failed'?'Retry task':'Approve','answer',`data-id="${n.id}" data-answer="approve"`,'small amber')}${n.kind==='direction'?button('Edit direction','go-direction'):''}</div></div></div>`;
}
function board(el) {
 const groups=[['Ideas',['idea','considering']],['Approved work',['planned','building']],['Delivered',['built','shipped']],['Set aside',['parked','rejected']]];
 el.innerHTML=`<p class="hint">Select an item to read or edit its plan. A one-step plan lets you try a contained task; the worker commits and verifies it in its own worktree.</p><div class="columns">${groups.map(([label,statuses])=>{const rows=state.items.filter(i=>statuses.includes(i.status)).sort((a,b)=>value(b)-value(a));return `<div class="column"><h3>${label} / ${rows.length}</h3>${rows.map(i=>`<button class="item-card" data-action="item" data-id="${esc(i.id)}"><span class="mono">${esc(i.id)} · ${esc(i.status)}</span><strong>${esc(i.title)}</strong><span class="meta">${esc(i.impact)} IMPACT · ${esc(i.effort)} EFFORT · ${value(i).toFixed(2)} VALUE</span></button>`).join('') || '<div class="empty">—</div>'}</div>`;}).join('')}</div>`;
}
function value(i) {return ({H:3,M:2,L:1}[i.impact] || 1)/({S:1,'S–M':1.5,M:2,'M–L':2.5,L:3}[i.effort] || 2);}
function runRow(r) {return `<div class="row"><span class="bullet"></span><div class="grow"><span class="mono">${esc(r.item)}/${r.step}</span> <span class="quiet">${esc(r.agent || 'Waiting for a worker')}</span><p>${esc(r.summary || r.branch || 'Queued')}</p></div>${badge(r.status)}${['running','starting'].includes(r.status)?button('Stop','stop-run',`data-id="${r.id}"`):''}</div>`;}
function now(el) {const rows=state.runs.filter(r=>r.project===state.project);el.innerHTML=frame('Runs',rows.length?rows.map(runRow).join(''):empty('No runs yet. Approve a plan and start the project.'));}
function usage(el) {el.innerHTML=frame('Recorded account usage',state.usage.length?state.usage.map(u=>`<div class="row"><div class="grow"><h3>${esc(u.account)}</h3><p>${Number(u.input).toLocaleString()} input · ${Number(u.output).toLocaleString()} output</p></div><span class="mono">${Number(u.units).toLocaleString()} tokens</span></div>`).join(''):empty('Usage will appear after a worker reports it.'));el.innerHTML+=frame('Usage is an estimate','<p class="hint">Holt records what the agent CLI reports. Subscription limits are learned from limit errors; these counters do not include your other sessions. The preview enforces per-run caps and account windows. Weekly allocation and owner-hour reserves are still in development.</p>');}
async function setup(el) {
 el.innerHTML=frame('Your local foreman',`<p class="quiet">${state.online?'The foreman is running on your machine.':'Start the foreman to add projects and run workers.'}</p>${!state.online?button('Start foreman','start-foreman','','primary'):button('Add a project','add-project','','primary')}`);
 if (!state.online) return;
 const config=await api('machine_config'); state.config=config;
 const agents=await api('agents_status');
 el.innerHTML+=frame('Coding agents',Object.entries(agents).map(([name,a])=>`<div class="row"><div class="grow"><h3>${esc(name)}</h3><p>${a.installed ? (a.signed_in===true?'Installed and signed in':a.signed_in===false?'Sign in through the agent CLI':'Installed · sign-in checked on first run'):'Not available on PATH'}${a.version?` · ${esc(a.version)}`:''}</p></div>${badge(a.installed?'available':'offline')}</div>`).join('') || '<p class="quiet">Connect an installed agent to begin.</p>',`<div class="actions">${button('Connect Codex','connect-codex')}${button('Advanced settings','configure')}</div>`);
 el.innerHTML+=frame('Projects',state.projects.length?state.projects.map(p=>`<div class="row"><div class="grow"><h3>${esc(p.name)}</h3><p class="mono">${esc(p.path)}</p></div>${badge(p.paused?'paused':'running')}</div>`).join(''):empty('Add a clean Git repository on its main branch.'));
 el.innerHTML+=frame('Local preview','<p class="hint">The core loop is available for a trial: owner-written ideas and plans, isolated worker runs, deterministic checks, local merge, and release approval. Cross-vendor acceptance, automatic research and planning, advanced usage balancing, health actions, host PR integration and device runners are not ready yet.</p>');
}
async function editor(title,text,onSave,label='Content') {
 $('#editor-error').hidden=true;$('#editor-title').textContent=title;$('#editor-label').textContent=label;$('#editor-text').value=text;saveEditor=onSave;$('#editor').showModal();$('#editor-text').focus();
}
async function openItem(id) {state.itemId=id;state.view='item';await renderView();}
async function renderItem(el) {
 const data=await api('item',{project:state.project,id:state.itemId});state.currentItem=data;
 const i=data.record;const body=data.text.split('\n---\n').slice(1).join('\n---\n').trim();
 el.innerHTML=`<div class="section-heading" style="margin-bottom:22px"><span class="mono">${esc(i.id)}</span><div class="actions">${badge(i.status)}${button('Back to Board','go-board')}</div></div>`;
 el.innerHTML+=frame(esc(i.title),`<p class="quiet" style="white-space:pre-wrap">${esc(body || 'Add the goal and context to this idea.')}</p><div class="actions">${['idea','considering'].includes(i.status)?button('Plan a contained task','plan-item','','primary'):''}${button('Edit details','edit-item')}${!['shipped','rejected','parked'].includes(i.status)?button('Park','park-item'):''}</div>`);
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
 case 'go-board':state.view='board';await renderView();break;
 case 'go-direction':state.view='direction';await renderView();break;
 case 'start-foreman':el.disabled=true;el.textContent='Starting…';await invoke('start_foreman');await refresh();break;
 case 'add-project':{const path=await ask('Full path to a clean Git repository on main:');if(path){await api('add_project',{path});state.view='direction';state.project='';await refresh();}break;}
 case 'toggle-project':{const p=state.projects.find(p=>p.name===state.project);await api(p?.paused?'resume':'pause',{project:state.project});await refresh();break;}
 case 'save-direction':await api('write_direction',{project:state.project,text:$('#direction-text').value});state.view='bridge';await refresh();break;
 case 'answer':{const n=state.needs.find(n=>String(n.id)===el.dataset.id);const params={id:n.id,answer:el.dataset.answer};if(n.kind==='failed'&&params.answer==='approve')params.answer='retry';if(n.kind==='release'){const version=await ask('Release version (local Git tag):','v0.1.0');if(!version)return;params.version=version;}await api('answer',params);await refresh();break;}
 case 'item':await openItem(el.dataset.id);break;
 case 'plan-item':await planItem();break;
 case 'edit-item':{const d=state.currentItem;await editor(`${d.record.id} · edit details`,d.text,text=>api('write_item',{project:state.project,id:d.record.id,text}),'Advanced item record');break;}
 case 'park-item':{const reason=await ask('Why are you parking this item?');if(reason){await api('move_item',{project:state.project,id:state.itemId,status:'parked',reason});await refresh();}break;}
 case 'connect-codex':{const c=await api('machine_config');c.agents.codex={adapter:'holt-agent-codex',accounts:['subscription']};c.accounts.subscription={windows:['5h','7d'],reserve:.3,guess:{'5h':2000000,'7d':20000000}};await api('write_machine_config',c);await refresh();break;}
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
await window.__TAURI__.event.listen('holt://event',()=>{clearTimeout(updateTimer);updateTimer=setTimeout(()=>{if(!$('#editor').open && !$('#question').open && state.view!=='direction')refresh();},200);});
await invoke('subscribe');
