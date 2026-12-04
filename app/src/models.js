import {esc,fmt,button,badge,empty} from './visuals.js';

export const STAGES=['build','plan','direction','research','prioritise','review','status'];

const catalog=[
 {id:'codex',name:'OpenAI Codex',provider:'OpenAI',adapter:'holt-agent-codex',account:'subscription',summary:'Connect through the Codex CLI.',windows:['5h','7d']},
 {id:'antigravity',name:'Antigravity',provider:'Google',adapter:'holt-agent-antigravity',account:'antigravity-subscription',summary:'Connect through the Antigravity CLI.',windows:['5h','7d']},
 {id:'gemini',name:'Gemini CLI',provider:'Google',adapter:'holt-agent-gemini',account:'gemini-subscription',summary:'Connect through the Gemini CLI.',windows:['1d']},
 {id:'claude',name:'Claude Code',provider:'Anthropic',adapter:'holt-agent-claude',account:'claude-subscription',summary:'Connect through the Claude Code CLI.',windows:['5h','7d']}
];

export function modelDirectory(config) {
 const configured=Object.entries(config.agents || {}).map(([id,connection])=>{
  const known=catalog.find(model=>model.id===id)||catalog.find(model=>model.adapter===connection.adapter||connection.adapter.endsWith('/'+model.adapter));
  return {...known,id,name:known?.id===id?known.name:id,provider:known?.provider || 'Custom connection',summary:known?.summary || connection.secret_ref?'Your OpenAI-compatible API provider.':'Your configured coding agent.',...connection,connected:true,enabled:connection.enabled!==false};
 });
 const rows=[...configured,...catalog.filter(model=>!configured.some(connection=>connection.id===model.id)).map(model=>({...model,connected:false,enabled:false}))];
 const providerOrder=['OpenAI','Google','Anthropic','Custom connection'];
 return rows.sort((a,b)=>(a.connected===b.connected?0:a.connected?-1:1)||(providerOrder.indexOf(a.provider)-providerOrder.indexOf(b.provider))||a.name.localeCompare(b.name));
}

function routeDetails(model,routes) {
 const configured=Object.entries(routes).filter(([,route])=>Array.isArray(route)&&route.some(worker=>worker.split(':')[0]===model.id));
 const named=configured.map(([stage,workers])=>`${stage}: ${workers.filter(worker=>worker.split(':')[0]===model.id).map(worker=>worker.includes(':')?worker.slice(worker.indexOf(':')+1):'CLI default').join(', ')}`);
 const fallback=STAGES.filter(stage=>!Object.hasOwn(routes,stage)||!Array.isArray(routes[stage]));
 return named.length?named.join(' · ')+(fallback.length?' · default routes available':''):fallback.length?'CLI default · available to default project routes':'Not selected by this project’s routes';
}

function connectionForm(model,status,busy) {
 const allowed=model.stages||STAGES,name=`data-name="${esc(model.id)}" ${busy?'disabled':''}`,login=(status?.login_argv||[]).join(' ');
 const facts=[model.secret_ref?'API key in macOS Keychain · never shown':'',status?.error||'',login?'Sign in: '+login:'',`${model.adapter} · ${(model.accounts||[]).join(', ')||'no account'}`].filter(Boolean);
 return `<div class="connection-form"><fieldset><legend class="k">Stages</legend><div class="stage-checks">${STAGES.map(stage=>`<label><input type="checkbox" id="conn-stage-${stage}" ${allowed.includes(stage)?'checked':''}>${stage}</label>`).join('')}</div></fieldset>${model.secret_ref?`<fieldset><legend class="k">USD per million tokens</legend><div class="price-fields"><label>Input<input id="conn-price-input" type="number" min="0" step="any" value="${esc(model.price?.input??'')}"></label><label>Output<input id="conn-price-output" type="number" min="0" step="any" value="${esc(model.price?.output??'')}"></label></div></fieldset>`:''}${facts.map(fact=>`<p class="hint mono">${esc(fact)}</p>`).join('')}<div class="actions">${model.secret_ref?button('Test','test-custom-model',name)+button('Remove','remove-custom-model',name,'amber'):''}${button('Save','save-connection',name,'primary')}</div></div>`;
}

export function modelDirectoryContent(state) {
 const config=state.config || {},models=modelDirectory(config),connected=models.filter(model=>model.connected);
 const busy=state.modelBusy||!state.online,groups=new Map;for(const model of models){const key=model.provider||'Custom';if(!groups.has(key))groups.set(key,[]);groups.get(key).push(model);}
 const query=String(state.modelSearch||'').toLowerCase(),visible=[...groups].map(([provider,rows])=>[provider,rows.filter(row=>!query||(`${row.name} ${provider} ${row.adapter}`).toLowerCase().includes(query))]).filter(([,rows])=>rows.length).sort(([aProvider,aRows],[bProvider,bRows])=>Number(bRows.some(row=>row.connected))-Number(aRows.some(row=>row.connected))||aProvider.localeCompare(bProvider));
 const rail=visible.map(([provider,rows])=>`<button class="model-rail-row ${state.modelProvider===provider?'active':''}" data-action="pick-model-provider" data-provider="${esc(provider)}"><span>${esc(provider)}</span><b>${rows.length}</b></button>`).join('');
 const active=visible.find(([provider])=>provider===state.modelProvider)?.[0] || visible[0]?.[0] || '',rows=visible.find(([provider])=>provider===active)?.[1] || [];
 const row=model=>{
  const status=state.agentStatuses[model.id],statusText=!model.connected?'Not connected':!status?'Status not checked':status.installed?(status.signed_in===true?(model.secret_ref?'API key in Keychain':'Signed in'):status.signed_in===false?'Needs sign-in':'Sign-in checked on first run'):'CLI unavailable';
  const accounts=(model.accounts||[]).map(account=>config.accounts?.[account]).filter(Boolean);
  const owner=accounts.find(account=>account.owner_hours),reserve=accounts.length?Math.max(...accounts.map(account=>account.reserve||0)):null;
  return `<article class="model-row ${model.connected?'connected':'available'} ${model.enabled?'on':'off'}"><span class="model-mark"><span>${esc(model.name[0])}</span></span><div class="model-row-main"><div><strong>${esc(model.name)}</strong> ${model.connected?badge(model.enabled?'on':'off'):badge('available')}</div><p>${esc(statusText)} <span class="mono">${esc(status?.version||'')}</span></p></div><div class="model-row-meta"><span class="mono">${esc(routeDetails(model,state.routes||{}))}</span><span class="hint">${accounts.length?`${accounts.length} account${accounts.length===1?'':'s'}${owner?' · owner hours '+esc(owner.owner_hours):''}${reserve!==null?' · '+fmt(reserve*100)+'% reserve':''}${model.price?` · $${model.price.input} / $${model.price.output} per 1M`:''}`:model.summary}</span></div><div class="model-row-actions">${model.connected?`${button(state.modelEdit===model.id?'Close':'Edit','edit-connection',`data-name="${esc(model.id)}" aria-expanded="${state.modelEdit===model.id}"`)}${button(model.enabled?'On':'Off','toggle-model',`data-name="${esc(model.id)}" role="switch" aria-checked="${model.enabled}" aria-label="${esc(model.name)}" ${busy?'disabled':''}`,'model-switch')}`:button('Add','connect-model',`data-name="${esc(model.id)}" ${busy?'disabled':''}`)}</div></article>`;
 };
 return `<div class="model-picker"><div class="model-picker-head"><strong>Choose models</strong><span class="hint">${connected.filter(m=>m.enabled).length}/${connected.length} enabled</span></div><label class="model-search"><span>/</span><input id="model-search" type="search" placeholder="Search models" value="${esc(state.modelSearch||'')}"></label><div class="model-picker-body"><nav class="model-rail" aria-label="Model providers">${rail || empty('No matches')}</nav><div class="model-group"><div class="model-group-head"><span class="k">${esc(active||'No provider')}</span><span class="hint">Models and credentials stay on this machine</span></div><div class="model-rows">${rows.map(model=>row(model)+(model.connected&&state.modelEdit===model.id?connectionForm(model,state.agentStatuses[model.id],busy):'')).join('') || empty('No matching models')}</div></div></div><div class="model-picker-foot">${button('Add API provider','add-custom-model',busy?'disabled':'','primary')}${button(state.modelBusy?'Checking…':'Refresh status','refresh-models',busy?'disabled':'')}${button('Advanced','configure',busy?'disabled':'')}</div></div>`;
}

export function modelPanel(state) {
 const config=state.config || {},models=modelDirectory(config),connected=models.filter(model=>model.connected),enabled=connected.filter(model=>model.enabled).length;
 const open=state.view==='models'||state.modelsOpen;
 if(open)state.modelsOpen=true;else state.modelsOpen=false;
 const summary=button(`<span><strong>Models</strong><span class="hint">${enabled} enabled · ${connected.length} connected</span></span><span aria-hidden="true">${open?'−':'→'}</span>`,'open-models',`aria-expanded="${open}" aria-controls="model-directory"`,'models-entry');
 if(!open)return summary;
 return `${summary}<div id="model-directory" class="models-setup">${modelDirectoryContent(state)}</div>`;
}
