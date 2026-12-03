export const esc = s => String(s ?? '').replace(/[&<>"']/g, c => ({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
export const fmt = n => Number(n || 0).toLocaleString(undefined,{maximumFractionDigits:1});
export const compact = n => new Intl.NumberFormat(undefined,{notation:'compact',maximumFractionDigits:1}).format(n || 0);
export const active = s => ['starting','running','checking','merging'].includes(s);
export const waiting = s => ['waiting_owner','needs_owner','failed'].includes(s);
export const button = (label,action,extra='',cls='small') => `<button class="${cls}" data-action="${action}" ${extra}>${label}</button>`;
export const badge = s => `<span class="badge ${esc(s)}">${esc((s || 'unknown').replaceAll('_',' '))}</span>`;
export const empty = text => `<div class="empty">${esc(text)}</div>`;
export const frame = (title,body,action='') => `<section class="fr"><div class="section-heading"><h2>${title}</h2>${action}</div>${body}</section>`;
export const time = t => t ? new Date(t).toLocaleTimeString([],{hour:'2-digit',minute:'2-digit'}) : '—';
export const date = t => t ? new Date(t).toLocaleDateString([],{month:'short',day:'numeric'}) : '—';
export const value = i => ({H:3,M:2,L:1}[i.impact] || 1)/({S:1,'S–M':1.5,M:2,'M–L':2.5,L:3}[i.effort] || 2);
export const percent = (used,cap) => cap>0 ? Math.max(0,Math.min(100,used/cap*100)) : 0;
export function glyph(status) {
 const pct={idea:0,considering:0,planned:25,building:50,built:75,shipped:100}[status] || 0;
 return `<span class="status-glyph ${esc(status)}" style="--progress:${pct}%" aria-label="${esc(status)}"></span>`;
}
export function ring(used,capacity,label='',size=64) {
 const p=percent(used,capacity),c=2*Math.PI*27;
 return `<svg width="${size}" height="${size}" viewBox="0 0 64 64" role="img" aria-label="${esc(label)} ${capacity ? p.toFixed(1)+'%' : 'not measured'}"><circle cx="32" cy="32" r="27" class="track"/><circle cx="32" cy="32" r="27" class="ring-value" stroke-dasharray="${p*c/100} ${c}" transform="rotate(-90 32 32)"/></svg>`;
}
export function spark(points,{limit=null,label='Recorded history',width=400,height=48}={}) {
 const good=points.filter(p=>Number.isFinite(Number(p.value)));
 if (!good.length) return `<div class="chart-empty">No samples yet</div>`;
 const max=Math.max(1,limit || 0,...good.map(p=>+p.value))*1.15;
 const first=Date.parse(good[0].at),last=Date.parse(good.at(-1).at);
 const xy=good.map((p,i)=>[last>first ? 4+(Date.parse(p.at)-first)/(last-first)*(width-8) : width/2,height-4-(+p.value/max)*(height-8)]);
 const line=xy.map(p=>p.join(',')).join(' '), y=height-4-(limit/max)*(height-8);
 return `<svg class="spark" viewBox="0 0 ${width} ${height}" preserveAspectRatio="none" role="img" aria-label="${esc(label)} · ${good.length} recorded sample${good.length===1?'':'s'}"><title>${esc(good.map(p=>`${date(p.at)} ${time(p.at)}: ${fmt(p.value)}`).join('\n'))}</title>${limit!==null?`<rect width="${width}" height="${Math.max(0,y)}" fill="#da702c0b"/><path d="M0 ${y}H${width}" class="limit-line"/>`:''}<path d="M0 ${height-1}H${width}" class="grid-line"/><polyline points="${line}" fill="none" stroke="currentColor" vector-effect="non-scaling-stroke" stroke-width="1.5"/>${xy.map(p=>`<circle cx="${p[0]}" cy="${p[1]}" r="${good.length===1?3:1.7}" fill="currentColor"/>`).join('')}</svg>`;
}
export function stageRing(samples,budget=.15) {
 const parts=['build','review','research','plan','prioritise','direction'].map((name,i)=>({name,color:['#cecdc3','#9f9d96','#66a0c8','#6f6e69','#4d4c49','#da702c'][i],units:samples.filter(s=>s.stage===name).reduce((s,p)=>s+(p.input || 0)+(p.output || 0),0)}));
 const total=parts.reduce((s,p)=>s+p.units,0),over=total?100*(total-parts[0].units)/total:null;let offset=0;
 const paths=parts.filter(p=>p.units>0).map(p=>{const len=p.units/total*578;const s=`<circle class="seg" cx="110" cy="110" r="92" fill="none" stroke="${p.color}" stroke-width="14" stroke-dasharray="${Math.max(0,len-2)} 578" stroke-dashoffset="${-offset}" transform="rotate(-90 110 110)"><title>${p.name}: ${compact(p.units)} tokens</title></circle>`;offset+=len;return s;}).join('');
 return `<div class="stage-breakdown"><svg class="stage-ring" width="220" height="220" viewBox="0 0 220 220" role="img" aria-label="Recorded tokens by stage"><circle cx="110" cy="110" r="92" fill="none" stroke="var(--rule)" stroke-width="14"/>${paths}<line x1="110" y1="8" x2="110" y2="28" stroke="#da702c" stroke-width="1.5" transform="rotate(${(1-budget)*360} 110 110)"><title>Process budget ${fmt(budget*100)}%</title></line><text x="110" y="114" text-anchor="middle" class="ring-number">${over===null?'—':over.toFixed(0)+'%'}</text><text x="110" y="139" text-anchor="middle" class="svg-label">PROCESS</text></svg><div class="stage-legend">${parts.map(p=>`<div><i style="background:${p.color}"></i><strong>${total?(p.units/total*100).toFixed(1)+'%':'—'}</strong><span class="k">${p.name}</span></div>`).join('')}</div></div>`;
}
const radial = (h,r,c=130) => {const a=h/24*Math.PI*2-Math.PI/2;return [c+r*Math.cos(a),c+r*Math.sin(a)];};
function arc(h1,h2,r=96) {
 const span=Math.max(0,Math.min(23.9999,h2-h1)),[x,y]=radial(h1,r),[ex,ey]=radial(h1+span,r);
 return `M${x} ${y} A${r} ${r} 0 ${span>12?1:0} 1 ${ex} ${ey}`;
}
const hour = t => {const d=new Date(t);return d.getHours()+d.getMinutes()/60+d.getSeconds()/3600;};
export function dial(account,sessions,now=Date.now()) {
 const windows=[...(account.windows || [])].sort((a,b)=>a.seconds-b.seconds),week=windows.at(-1);
 const provider=week?.source==='provider',cap=account.monthly_cap_usd || week?.capacity,used=account.monthly_cap_usd ? account.month_used : week?.used;
 const p=provider?week.used:(cap ? used/cap*100 : null),res=percent(account.reserved,cap),usedp=provider?week.used:percent(used,cap);
 let owner='';
 if(account.owner_hours){const [a,b]=account.owner_hours.split('-').map(t=>{const [h,m]=t.split(':').map(Number);return h+m/60;});owner=`<path d="${arc(a,b<=a?b+24:b)}" class="owner-band"/>`;}
 const ticks=Array.from({length:24},(_,h)=>{const [x,y]=radial(h,106),[ex,ey]=radial(h,h%6===0?116:110);return `<path d="M${x} ${y}L${ex} ${ey}" stroke="${h%6===0?'#6f6e69':'#403e3c'}"/>`;}).join('');
 const labels=[0,6,12,18].map(h=>{const [x,y]=radial(h,125);return `<text x="${x}" y="${y+3}" text-anchor="middle" class="svg-label">${String(h).padStart(2,'0')}</text>`;}).join('');
 const resetTicks=windows.filter(w=>w.seconds<=86400).flatMap(w=>{const reset=Date.parse(w.reset);const out=[];for(let at=reset;at>now-86400000;at-=w.seconds*1000){if(at>now+86400000)break;const h=hour(at),[x,y]=radial(h,84),[ex,ey]=radial(h,108);out.push(`<path d="M${x} ${y}L${ex} ${ey}" stroke="#878580" stroke-width="1.5"><title>${esc(w.name)} reset ${time(at)}</title></path>`);}return out;}).join('');
 const midnight=new Date(now);midnight.setHours(0,0,0,0);
 const sessionArcs=sessions.filter(r=>r.account===account.name && r.started).flatMap(r=>{
  const start=Math.max(Date.parse(r.started),+midnight),end=Math.min(r.ended?Date.parse(r.ended):now,now);
  if(end<=start)return [];
  return `<path class="arc ${active(r.status)?'running':''}" d="${arc(hour(start),hour(start)+(end-start)/3600000)}" fill="none" stroke="${active(r.status)?'#66a0c8':'#cecdc3'}" stroke-width="8"><title>Run #${r.id} · ${esc(r.stage)} · ${time(start)}–${time(end)}</title></path>`;
 }).join('');
 const [hx,hy]=radial(hour(now),118),next=windows[0],mins=next?Math.max(0,Math.ceil((Date.parse(next.reset)-now)/60000)):null;
 return `<section class="fr dial" aria-label="${esc(account.name)}"><div class="dial-heading"><span class="mono">${esc(account.name)}</span><span class="quiet mono">${esc((account.agents || []).join(' · '))}</span></div><svg viewBox="0 0 260 260" role="img" aria-label="${esc(account.name)} ${p===null?'capacity unknown':p.toFixed(1)+'% of '+(account.monthly_cap_usd?'monthly cap':'longest window')+' used'}"><circle cx="130" cy="130" r="112" class="outer-ring"/>${owner}<circle cx="130" cy="130" r="96" fill="none" stroke="#2a2927" stroke-width="8"/>${ticks}${labels}${resetTicks}${sessionArcs}<path d="M130 130L${hx} ${hy}" stroke="#66a0c8" stroke-width="1.25"/><circle cx="130" cy="130" r="3" fill="#66a0c8"/><text x="130" y="172" text-anchor="middle" class="dial-number">${p===null?'—':p.toFixed(0)+'%'}</text><text x="130" y="194" text-anchor="middle" class="svg-label">${account.monthly_cap_usd?'MONTH':esc(week?.name || 'NO WINDOW')} · ${provider?(account.limit_stale?'LAST READING':'PROVIDER'):week?.learned?'LEARNED':'ESTIMATE'}</text></svg><div class="reserve-bar" role="img" aria-label="${usedp.toFixed(1)}% used, ${res.toFixed(1)}% in flight, ${account.reserve*100}% owner reserve"><i style="width:${usedp}%"></i><i class="booked" style="width:${Math.min(res,100-usedp)}%"></i><i class="owner-reserve" style="width:${account.reserve*100}%"></i></div><div class="dial-foot mono"><span>${provider&&account.limit_stale?'Refresh needed':mins===null?'No rolling reset':`reset ${Math.floor(mins/60)}h ${mins%60}m`}</span><span class="amber-text">reserve ${fmt(account.reserve*100)}%</span></div><p class="hint">${provider?`${used.toFixed(0)}% reported by provider · Holt recorded ${compact(account.samples_30d||0)} CLI usage sample${account.samples_30d===1?'':'s'}`:`${compact(used)} / ${compact(cap)} ${account.monthly_cap_usd?'USD':'tokens'} · Holt budget estimate · ${compact(account.reserved)} reserved in flight`}</p>${account.empty_until?`<p class="amber-text mono">Provider cooldown until ${date(account.empty_until)} ${time(account.empty_until)}</p>`:''}</section>`;
}
export function engine(runs,needs,paused,mini=false) {
 const names=['research','prioritise','plan','schedule','build','verify','merge','release'];
 const stageOf=r=>r.stage==='build'?(['checking','passed','waiting_review'].includes(r.status)?'verify':r.status==='merging'?'merge':'build'):r.stage==='review'?'verify':r.stage;
 const w=1040,x=i=>65+i*130,y=120;
 const nodes=names.map((n,i)=>{
  const live=runs.filter(r=>active(r.status)&&stageOf(r)===n),wait=n==='release'?needs.filter(q=>q.kind==='release').length:n==='plan'?needs.filter(q=>q.kind==='ideas'||q.kind==='direction').length:0;
  const cls=live.length&&!paused?'live':wait?'warn':'';
  const shape=['plan','release'].includes(n)?`<rect x="${x(i)-9}" y="${y-9}" width="18" height="18" transform="rotate(45 ${x(i)} ${y})"/>`:['research','prioritise','build'].includes(n)?`<circle cx="${x(i)}" cy="${y}" r="11"/>`:`<rect x="${x(i)-9}" y="${y-9}" width="18" height="18"/>`;
  const target=live.length===1?`data-action="run" data-id="${live[0].id}"`:(['plan','release'].includes(n)?'data-action="go-decisions"':`data-action="view" data-view="${['research','prioritise'].includes(n)?'board':'now'}"`);
  return `<g class="engine-node ${cls}" ${mini?'':`tabindex="0" role="button" ${target} aria-label="${n} · Open details"`}><rect class="engine-hit" x="${x(i)-34}" y="${y-24}" width="68" height="83" style="fill:transparent;stroke:none"/><title>${n}: ${live.length} active workers${wait?', '+wait+' decisions':''}${paused?' · paused':''}</title>${live.length&&!paused?`<circle class="engine-orbit" cx="${x(i)}" cy="${y}" r="22"/>`:''}${shape}<text x="${x(i)}" y="${y+42}" text-anchor="middle" class="svg-label">${n.toUpperCase()}</text>${live.slice(0,3).map((r,j)=>`<text x="${x(i)}" y="${y+64+j*17}" text-anchor="middle" class="svg-run">${esc(r.item)}${r.step?'·'+r.step:''}</text>`).join('')}${wait?`<text x="${x(i)}" y="${y-30}" text-anchor="middle" class="svg-run amber-fill">${wait} waiting</text>`:''}</g>`;
 }).join('');
 const owner=needs.filter(q=>q.kind==='irreversible'||q.kind==='failed').length;
 const packets=paused?'':runs.filter(r=>active(r.status)).slice(0,6).map((r,i)=>{const at=names.indexOf(stageOf(r));if(at<1)return '';return `<rect class="engine-packet" x="${x(at-1)+28}" y="${y-3}" width="6" height="6" fill="#66a0c8" style="animation-delay:${-i*.7}s"><title>${esc(r.item)} · ${esc(r.stage)} worker active</title></rect>`;}).join('');
 return `<svg class="engine ${paused?'paused':''} ${mini?'mini':''}" viewBox="0 0 ${w} 295" role="${mini?'img':'group'}" aria-label="Live factory engine${paused?' paused':''}: ${runs.filter(r=>active(r.status)).length} workers, ${needs.length} owner decisions"><defs><marker id="${mini?'mini-':''}arrow" markerWidth="5" markerHeight="5" refX="4" refY="2.5" orient="auto"><path d="M0 0L5 2.5L0 5" fill="none" stroke="#6f6e69"/></marker></defs>${names.slice(1).map((n,i)=>`<path class="engine-link ${!paused&&runs.some(r=>active(r.status)&&stageOf(r)===n)?'flowing':''}" d="M${x(i)+24} ${y}H${x(i+1)-25}"/>`).join('')}<path class="engine-link loop" d="M${x(5)} 95V55Q${x(5)} 40 ${x(5)-15} 40H${x(4)+15}Q${x(4)} 40 ${x(4)} 55V95"/><text x="${(x(4)+x(5))/2}" y="28" text-anchor="middle" class="svg-label">RETRY</text><path class="engine-link owner-link" d="M${x(4)} 155V250H${x(2)}V155"/><g class="engine-node ${owner?'warn':''}" ${mini?'':'tabindex="0" role="button" data-action="go-decisions" aria-label="Open owner decisions"'}><rect x="${x(3)-8}" y="242" width="16" height="16" transform="rotate(45 ${x(3)} 250)"/><text x="${x(3)}" y="283" text-anchor="middle" class="svg-label">YOU${owner?' · '+owner:''}</text></g><path class="engine-link learn" d="M${x(7)} 205V225H${x(0)}V150"/><text x="820" y="218" class="svg-label">LEARN / NEXT CYCLE</text>${packets}${nodes}</svg>`;
}
