// The owner's loop surfaces: Holt's take on a new idea, Ask on any record, and per-route results (SPEC §13).
import {esc,button,frame,empty,compact} from './visuals.js';
export const answersFor=(answers,target,stage)=>(answers || []).filter(a=>a.target===target&&a.stage===stage);
export const askButtons=target=>`<div class="actions">${button('Ask','ask',`data-target="${esc(target)}"`)}${button('Ask frontier','ask',`data-target="${esc(target)}" data-frontier="true"`)}</div>`;
export function answerList(answers,target) {
 return answersFor(answers,target,'ask').map(a=>`<div class="row"><div class="grow"><p class="mono quiet">${esc(a.question || '')}</p>${a.answer?.answer?`<p style="white-space:pre-wrap">${esc(a.answer.answer)}</p>`:`<p class="hint">${esc(a.summary || a.status || 'Queued')}</p>`}<span class="mono quiet">${esc(a.agent || 'unassigned')}${a.frontier?' · frontier':''}</span></div></div>`).join('');
}
export function takeView(answers,item) {
 const take=answersFor(answers,'item:'+item.id,'take')[0];if(!take)return '';
 const t=take.answer,actions=['idea','considering'].includes(item.status)?`<div class="actions wrap">${button('Build','approve-idea','','primary')}${button('Keep as idea','go-board')}${button('Drop','drop-idea')}</div>`:'';
 if(!t)return frame("Holt's take",`<p class="hint">Reading your idea · ${esc(take.summary || take.status || 'queued')}</p>${actions}`);
 return frame("Holt's take",`<p>${esc(t.fit)}</p><p class="mono">Effort ${esc(t.effort)}${t.overlaps?.length?' · overlaps ':''}${(t.overlaps || []).map(id=>button(esc(id),'item',`data-id="${esc(id)}"`,'text-button mono')).join(' ')}</p>${t.risks?.length?`<ul>${t.risks.map(r=>`<li>${esc(r)}</li>`).join('')}</ul>`:''}<p class="hint">Sharper: ${esc(t.rewrite)}</p>${actions}`);
}
export function routeTable(rows) {
 if(!rows?.length)return frame('Routes',empty('Per-route results appear after runs finish.'));
 return frame('Routes',`<table class="route-stats"><thead><tr><th>Stage</th><th>Agent</th><th>Runs</th><th>Merged</th><th>First pass</th><th>Tokens</th><th>Cost</th></tr></thead><tbody>${rows.map(r=>`<tr><td class="mono">${esc(r.stage)}</td><td class="mono">${esc(r.agent)}</td><td>${r.runs}</td><td>${r.merged}</td><td>${r.merged?Math.round(r.first_pass/r.merged*100)+'%':'–'}</td><td>${compact(r.input+r.output)}</td><td>${r.cost_usd==null?'–':'$'+r.cost_usd.toFixed(2)}</td></tr>`).join('')}</tbody></table>`);
}
