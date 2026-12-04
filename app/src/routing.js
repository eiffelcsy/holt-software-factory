import {esc,badge,empty} from './visuals.js';
const icon='<svg viewBox="0 0 64 64" aria-hidden="true"><path class="holt-icon" d="M10 54V28a22 22 0 0 1 44 0v26M22 54V33a10 10 0 0 1 20 0v21M2 54h60" fill="none" stroke="currentColor" stroke-width="3"/></svg>';
// API accounts have no allowance; their month's dollar cost stands in for it.
export const spent=accounts=>accounts.some(a=>a.cost_month!=null)?` · $${accounts.reduce((n,a)=>n+(a.cost_month||0),0).toFixed(2)} this month`:'';
export function routingVisual(state,stages,stage,models) {
 const config=state.config,t=state.telemetry,project=state.projects.find(p=>p.name===state.project),route=state.routes?.[stage];
 const names=Array.isArray(route)?route:Object.entries(config.agents||{}).filter(([,a])=>a.enabled!==false&&(!a.stages||a.stages.includes(stage))).map(([name])=>name);
 const jobs=state.runs.filter(r=>r.project===state.project&&r.stage===stage&&['starting','running','queued','checking'].includes(r.status));
 const dispatched=jobs.filter(r=>['starting','running'].includes(r.status)&&r.agent),moving=project?.paused!==true&&dispatched.length>0;
 const height=Math.max(220,names.length*80-10),mid=height/2,top=(height-(names.length*80-10))/2;
 const wire=(path,live)=>`<path d="${path}" class="routing-wire ${live?'flowing':''}"/>${live?`<g class="routing-traveller"><circle r="9"/><path d="M-5 5V-1a5 5 0 0 1 10 0v6M-2 5V0a2 2 0 0 1 4 0v5M-7 5H7"/><animateMotion dur="2.4s" repeatCount="indefinite" path="${path}"/></g>`:''}`;
 const wires=wire(`M180 ${mid}H260`,moving)+names.map((worker,i)=>{
  const name=String(worker).split(':')[0],live=moving&&dispatched.some(r=>r.agent===name);
  return wire(`M440 ${mid}C480 ${mid} 480 ${top+35+i*80} 520 ${top+35+i*80}`,live);
 }).join('');
 const nodes=names.map(worker=>{
  const [name,...parts]=String(worker).split(':'),model=parts.join(':')||'CLI default',connection=config.agents?.[name],entry=models.find(m=>m.id===name);
  const job=jobs.find(r=>r.agent===name),live=moving&&dispatched.some(r=>r.agent===name);
  const accounts=(connection?.accounts||[]).map(name=>(t.accounts||[]).find(a=>a.name===name)).filter(Boolean);
  // No token guess is presented as a provider subscription allowance.
  const quota=accounts.map(a=>a.provider_usage).find(q=>q?.available&&q.windows?.length),weekly=quota?.windows.find(w=>w.name==='7d')||quota?.windows[0];
  return `<div class="routing-node ${connection?.enabled===false?'off':''} ${live?'live':''}"><span class="route-state-dot"></span><div><button class="routing-name" data-action="pick-model-provider" data-provider="${esc(entry?.provider||'Custom')}">${esc(entry?.name||name)}</button><span class="mono route-model-name">${esc(model)}</span></div><div class="route-account"><span class="mono">${esc((connection?.accounts||[]).join(', ')||'No account')}</span><span class="quiet">${weekly?`${weekly.used_percent}% used · ${esc(weekly.name)}${weekly.expired?' · stale':''}`:accounts.some(a=>a.billing==='api')?'Pay-as-you-go'+spent(accounts):'Limits not read yet'}</span></div>${job?badge(job.status):`<span class="route-idle">${connection?.enabled===false?'Off':'Ready'}</span>`}</div>`;
 }).join('');
 return `<section class="fr routing-stage" aria-label="Routing visualisation"><div class="routing-top"><div><h2>Live routing</h2></div><span class="mono quiet">${project?.paused?'PAUSED':moving?'RUNNING':jobs.length?'WAITING':'IDLE'}</span></div><div class="stage-pills" role="group" aria-label="Routing stage">${stages.map(s=>`<button data-action="model-stage" data-stage="${s}" aria-pressed="${s===stage}" class="${s===stage?'selected':''}">${s}</button>`).join('')}</div><div class="routing-visual ${moving?'moving':''}" style="--routing-height:${height}px"><svg class="routing-wires" viewBox="0 0 1000 ${height}" preserveAspectRatio="none" aria-hidden="true">${wires}</svg><div class="routing-source"><span class="k">${esc(stage)}</span><strong>${esc(state.project||'Project')}</strong><span class="mono">${jobs.length?jobs.length+' in progress':'No active work'}</span></div><div class="routing-holt ${moving?'live':''}" role="img" aria-label="Holt foreman ${moving?'routing work':'idle'}">${icon}<strong>Holt</strong><span class="mono">foreman</span></div><div class="routing-column">${nodes||empty('No eligible models.')}</div></div>${route&&!Array.isArray(route)?'<p class="hint">Reviewer must differ from the builder.</p>':''}</section>`;
}
