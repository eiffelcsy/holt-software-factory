// Exercise the shipped frontend against the native bridge contract without calling a model.
import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import vm from 'node:vm';

async function app({search=''}={}) {
 const nodes=new Map(),listeners=new Map();
 const node=selector=>{if(!nodes.has(selector))nodes.set(selector,{innerHTML:'',textContent:'',value:'',hidden:false,disabled:false,open:false,returnValue:'',dataset:{},listeners:{},addEventListener(type,fn){this.listeners[type]=fn;},removeEventListener(type){delete this.listeners[type];},setAttribute(){},querySelector(){return null;},showModal(){this.open=true;},close(value){this.open=false;if(value!==undefined)this.returnValue=value;this.listeners.close?.({target:this});},focus(){}});return nodes.get(selector);};
 const record={id:'D-1',title:'Add an About section <img src=x>',kind:'plan',status:'planned',source:'owner',impact:'H',effort:'S',done_when:['Tests pass'],steps:[{n:1,title:'Build and verify',effort:'S',status:'planned'}]};
 const calls=[];
 const responses={status:{projects:[{name:'demo',paused:true}],runs:[]},runs:[],needs_you:[],usage:[],pending_needs:0,items:[record],answers:[],item:{record,text:'---\nid: D-1\n---\nUser context'},machine_config:{agents:{},accounts:{},runners:{},devices:{}},ui_snapshot:{at:"2026-12-01T10:00Z",accounts:[],samples:[],run_details:[],events:[],health:{history:[]},ready:[],reviews:[],direction:"# Direction\n\n## Vision\nTest\n## Pillars\n- **Clarity**: test\n## Now\nTest\n## Never\nNone\n"},ui_item:{evidence:[],history:"",report:""},docs:[],agents_status:{},route_snapshot:{},adapter_status:{installed:true,signed_in:true,version:"1.2.3"},resume:true};
 const context=vm.createContext({console,setTimeout,clearTimeout,URLSearchParams,location:{search},document:{body:{classList:{add(){}}},querySelector:node,querySelectorAll:selector=>{const all=[...nodes.values()];if(selector==='[data-action]')return all.filter(n=>n.dataset?.action);const core=selector.replace('[data-account=','').split(']')[0].replaceAll('"','');if(selector==='[data-account]')return all.filter(n=>n.dataset?.account);const m=selector.match(/\[data-account="?([^\]"=]+)\"?\]\[data-field="?([^\]"=]+)\"?\]/);if(m)return all.filter(n=>n.dataset?.account===m[1]&&n.dataset?.field===m[2]);return all.filter(n=>n.dataset?.account===core);},addEventListener(type,fn){listeners.set(type,fn);}},window:{__TAURI__:{core:{invoke:async(command,args)=>{
  calls.push([command,structuredClone(args)]);if(command!=='api')return;
  if(args.method==='set_agent_enabled'){
   responses.machine_config=structuredClone(responses.machine_config);
   responses.machine_config.agents[args.params.name].enabled=args.params.enabled;
   return structuredClone(responses.machine_config);
  }
  if(args.method==='write_machine_config'){responses.machine_config=structuredClone(args.params);return true;}
  assert.ok(Object.hasOwn(responses,args.method),`missing mock ${args.method}`);
  if(responses[args.method] instanceof Error)throw responses[args.method];
  return structuredClone(responses[args.method]);
 }},event:{listen:async()=>()=>{}}}},FormData:class{constructor(){}},
});
 const source=readFileSync(new URL('../src/main.js',import.meta.url),'utf8')+'\nglobalThis.testHooks={state,act,openItem};';
 const modules=new Map();
 const load=specifier=>{
  if(!modules.has(specifier)){const dep=new vm.SourceTextModule(readFileSync(new URL("../src/"+specifier.replace("./",""),import.meta.url),"utf8"),{context});modules.set(specifier,dep.link(load).then(()=>dep));}
  return modules.get(specifier);
 };
 const module=new vm.SourceTextModule(source,{context});await module.link(load);await module.evaluate();
 return {node,calls,hooks:context.testHooks,responses, emit:(type,event)=>listeners.get(type)?.(event?.target?{preventDefault(){},stopPropagation(){},...event}:{target:event})};
}
test('opens a live Bridge and sends project controls over the native API',async()=>{
 const {node,hooks,calls}=await app();assert.match(node('#content').innerHTML,/Start project/);assert.match(node('#connection').innerHTML,/Foreman online/);
 await hooks.act('toggle-project',{});assert.ok(calls.some(([command,args])=>command==='api'&&args.method==='resume'&&args.params.project==='demo'));
});
test('Board and Item render real records while escaping outside HTML',async()=>{
 const {node,hooks}=await app();await hooks.act('go-board',{});assert.match(node('#content').innerHTML,/D-1/);assert.match(node('#content').innerHTML,/&lt;img src=x&gt;/);assert.doesNotMatch(node('#content').innerHTML,/<img src=x>/);
 await hooks.openItem('D-1');assert.match(node('#content').innerHTML,/Done when/);assert.match(node('#content').innerHTML,/Tests pass/);assert.match(node('#content').innerHTML,/Build and verify/);
});

test('Health follows the native history contract and keeps the latest metric',async()=>{
 const {node,hooks,responses}=await app();hooks.state.telemetry.health={history:[{name:'net_lines',value:42,at:'2026-12-01T00:00:00Z'},{name:'net_lines',value:12,at:'2026-11-30T00:00:00Z'}]};
 await hooks.act('view',{dataset:{view:'health'}});assert.match(node('#content').innerHTML,/net lines/);assert.match(node('#content').innerHTML,/>42</);assert.doesNotMatch(node('#content').innerHTML,/>12</);
});

test('owner review displays escaped code and submits the exact opened diff',async()=>{
 const {node,hooks,responses,calls}=await app();responses.run_diff={run:{id:4},diff:'<script>outside</script>'};responses.approve_review=true;
 await hooks.act('review-run',{dataset:{id:'4'}});assert.match(node('#content').innerHTML,/&lt;script&gt;/);
 node('#review-note').value='Checked the code and tests';await hooks.act('approve-review',{});
 const approval=calls.find(([,a])=>a?.method==='approve_review')[1].params;assert.equal(approval.diff,responses.run_diff.diff);assert.equal(approval.note,'Checked the code and tests');
});

test('Review yourself renders files, hunks, stats and new-side line numbers with escaped script text',async()=>{
 const {node,hooks,responses}=await app();
 const diff=[
  'diff --git a/src/app.js b/src/app.js',
  'index 111..222 100644',
  '--- a/src/app.js',
  '+++ b/src/app.js',
  '@@ -1,3 +1,4 @@',
  ' const a = 1;',
  '-const old = 2;',
  '+const add = 2;',
  '+const extra = 3;',
  '@@ -10,2 +11,2 @@',
  ' context line',
  '-removed line',
  '+added <script>alert(1)</script>',
  'diff --git a/README.md b/README.md',
  'index 333..444 100644',
  '--- a/README.md',
  '+++ b/README.md',
  '@@ -1,1 +1,1 @@',
  '-# Old title',
  '+# New title'
 ].join('\n');
 responses.run_diff={run:{id:4},diff};await hooks.act('review-run',{dataset:{id:'4'}});
 const review=node('#content').innerHTML;
 assert.equal((review.match(/class="diff-file"/g)||[]).length,2);
 assert.equal((review.match(/class="diff-hunk"/g)||[]).length,3);
 assert.match(review,/src\/app\.js <span class="diff-add">\+3<\/span> <span class="diff-del">−2<\/span>/);
 assert.match(review,/README\.md <span class="diff-add">\+1<\/span> <span class="diff-del">−1<\/span>/);
 assert.match(review,/2 files · <span class="diff-add">\+4<\/span> <span class="diff-del">−3<\/span>/);
 assert.match(review,/class="diff-new">12<\/td>/);assert.match(review,/class="diff-old">11<\/td>/);
 assert.match(review,/&lt;script&gt;alert\(1\)&lt;\/script&gt;/);assert.doesNotMatch(review,/<script>alert/);
 responses.ui_item={evidence:[{run:4,step:1,checks:'ok',diff}],history:'',report:''};
 await hooks.openItem('D-1');const item=node('#content').innerHTML;
 assert.equal((item.match(/class="diff-file"/g)||[]).length,2);
 assert.equal((item.match(/class="diff-hunk"/g)||[]).length,3);
 assert.match(item,/class="diff-new">12<\/td>/);
});
test('Review yourself collects line comments and sends them as request_changes',async()=>{
 const {node,hooks,responses,calls}=await app();
 const diff=[
  'diff --git a/src/app.js b/src/app.js',
  '--- a/src/app.js',
  '+++ b/src/app.js',
  '@@ -10,2 +11,2 @@',
  ' context line',
  '-removed line',
  '+added line'
 ].join('\n');
 responses.run_diff={run:{id:4},diff};responses.request_changes=true;
 await hooks.act('review-run',{dataset:{id:'4'}});
 assert.match(node('#content').innerHTML,/data-action="request-changes" disabled/);
 let pending=hooks.act('comment-line',{dataset:{key:'src/app.js:12'}});
 node('#question-input').value='rename this';node('#question').close('ok');await pending;
 pending=hooks.act('comment-line',{dataset:{key:'src/app.js:11 (removed)'}});
 node('#question-input').value='restore this';node('#question').close('ok');await pending;
 const review=node('#content').innerHTML;
 assert.match(review,/rename this/);assert.match(review,/restore this/);
 assert.doesNotMatch(review,/data-action="request-changes" disabled/);
 assert.match(review,/data-action="remove-review-comment" data-key="src\/app\.js:12"/);
 await hooks.act('request-changes',{});
 const request=calls.find(([,a])=>a?.method==='request_changes')[1].params;
 assert.equal(request.id,4);assert.equal(request.diff,diff);
 assert.equal(request.note,'src/app.js:12 — rename this\nsrc/app.js:11 (removed) — restore this');
});
test('Review yourself keeps the approval note and comments from the keyboard',async()=>{
 const {node,hooks,responses,emit}=await app();
 const diff=['diff --git a/src/app.js b/src/app.js','--- a/src/app.js','+++ b/src/app.js','@@ -1,1 +1,1 @@','-removed line','+added line'].join('\n');
 responses.run_diff={run:{id:4},diff};responses.request_changes=true;
 await hooks.act('review-run',{dataset:{id:'4'}});
 emit('input',{id:'review-note',value:'Looks fine'});
 let pending=hooks.act('comment-line',{dataset:{key:'src/app.js:1'}});
 node('#question-input').value='rename this';node('#question').close('ok');await pending;
 const review=node('#content').innerHTML;
 assert.match(review,/<textarea id="review-note"[^>]*>Looks fine<\/textarea>/);
 assert.match(review,/role="button" tabindex="0" aria-label="Comment on src\/app\.js:1" data-action="comment-line"/);
 const row={dataset:{action:'comment-line',key:'src/app.js:1'}};
 pending=emit('keydown',{key:'Enter',target:{tagName:'TR',closest:s=>s==='[role=button][data-action]'?row:null}});
 node('#question-input').value='keyboard note';node('#question').close('ok');await pending;
 const after=node('#content').innerHTML;
 assert.match(after,/keyboard note/);assert.match(after,/>Looks fine<\/textarea>/);
});
test('a queued review shows its blocking reason instead of claiming no worker exists',async()=>{
 const {node,hooks}=await app();hooks.state.runs=[{id:8,item:'D-3',stage:'review',status:'queued',project:'demo',summary:'Waiting for account capacity or an account reset'}];
 await hooks.act('view',{dataset:{view:'now'}});assert.match(node('#content').innerHTML,/Waiting for account capacity/);assert.doesNotMatch(node('#content').innerHTML,/Waiting for a worker/);
});

test('Models reads the existing model status without replacing its account limits',async()=>{
 const {hooks,responses,calls}=await app();responses.machine_config={agents:{codex:{adapter:'/custom/adapter',accounts:['personal']}},accounts:{personal:{reserve:0.7,windows:['5h'],guess:{'5h':12345}}}};responses.write_machine_config=true;
 hooks.state.config=responses.machine_config;responses.agents_status={codex:{installed:true,signed_in:true,version:'1.2.3'}};await hooks.act('view',{dataset:{view:'models'}});await hooks.act('open-models',{});assert.equal(hooks.state.agentStatuses.codex.version,'1.2.3');assert.ok(!calls.some(([,a])=>a?.method==='write_machine_config'));
});
test('Models lists connected models first and preserves configuration when switched off',async()=>{
 const {node,hooks,calls,responses}=await app();responses.machine_config={agents:{codex:{adapter:'/custom/adapter',accounts:['personal'],enabled:true}},accounts:{personal:{reserve:0.7,windows:['5h'],guess:{'5h':12345}}},runners:{},devices:{}};hooks.state.config=structuredClone(responses.machine_config);responses.agents_status={codex:{installed:true,signed_in:true,version:'9.9.9'}};hooks.state.routes={build:['codex:configured-model'],review:{vendor:'different_from_builder'}};
 await hooks.act('view',{dataset:{view:'models'}});await hooks.act('open-models',{});const html=node('#content').innerHTML;
 assert.match(html,/Choose models/);assert.match(html,/model-rail/);assert.match(html,/OpenAI Codex/);assert.match(html,/Signed in/);assert.match(html,/9\.9\.9/);assert.match(html,/configured-model/);assert.match(html,/role="switch" aria-checked="true"/);
 await hooks.act('toggle-model',{dataset:{name:'codex'}});
 assert.match(node('#content').innerHTML,/role="switch" aria-checked="false"/);assert.match(node('#content').innerHTML,/0\/1 enabled/);
 assert.equal(responses.machine_config.agents.codex.enabled,false);assert.equal(responses.machine_config.agents.codex.adapter,'/custom/adapter');assert.equal(responses.machine_config.accounts.personal.reserve,0.7);
 await hooks.act('go-board',{});await hooks.act('view',{dataset:{view:'models'}});assert.match(node('#content').innerHTML,/role="switch" aria-checked="false"/);
 await hooks.act('toggle-model',{dataset:{name:'codex'}});assert.match(node('#content').innerHTML,/role="switch" aria-checked="true"/);assert.equal(calls.filter(([,args])=>args?.method==='set_agent_enabled').length,2);
});
test('connecting an available model adds its adapter and account without a second button cluster',async()=>{
 const {node,hooks,calls,responses}=await app();responses.write_machine_config=true;await hooks.act('view',{dataset:{view:'models'}});assert.doesNotMatch(node('#content').innerHTML,/Connect Codex/);assert.doesNotMatch(node('#content').innerHTML,/Connect Antigravity/);
 await hooks.act('open-models',{});await hooks.act('connect-model',{dataset:{name:'antigravity'}});const saved=calls.find(([,a])=>a?.method==='write_machine_config')[1].params;
 assert.equal(saved.agents.antigravity.adapter,'holt-agent-antigravity');assert.equal(saved.agents.antigravity.enabled,true);assert.ok(saved.accounts['antigravity-subscription']);
 assert.match(node('#content').innerHTML,/1\/1 enabled/);assert.match(node('#content').innerHTML,/role="switch" aria-checked="true"/);
});
test('Models page renders routing, limits and editable route groups without recursion',async()=>{
 const {node,hooks,responses}=await app();
 responses.machine_config={agents:{codex:{adapter:'/codex',accounts:['personal'],enabled:true}},accounts:{personal:{windows:['5h','7d'],reserve:.3,guess:{'5h':1000,'7d':10000}}},runners:{},devices:{}};
 hooks.state.config=structuredClone(responses.machine_config);
 hooks.state.routes={build:['codex:configured-model','antigravity'],review:{vendor:'different_from_builder'}};
 hooks.state.telemetry.accounts=[{name:'personal',windows:[{name:'5h',capacity:1000,used:250}]}];
 hooks.state.runs=[{id:9,project:'demo',item:'D-1',stage:'build',status:'running',agent:'codex',summary:'worker started'}];
 responses.set_project_route={build:['antigravity']};
 hooks.state.view='models';
 await hooks.act('view',{dataset:{view:'models'}});
 const html=node('#content').innerHTML;
 assert.match(html,/Live routing/);assert.match(html,/routing-holt/);assert.match(html,/OpenAI Codex/);assert.match(html,/configured-model/);
 assert.match(html,/model-picker/);assert.match(html,/5h/);assert.match(html,/7d/);assert.match(html,/Route groups/);
 assert.match(html,/route-editor/);

});
test('Routing records use real run timestamps instead of em dashes',async()=>{
 const {node,hooks}=await app();
 hooks.state.telemetry.routing_log=[{id:23,project:'demo',item:'D-1',stage:'build',status:'running',started:'2026-12-02T10:20:00Z',ended:null,requested:'codex',selected:true,agent:'codex',account:'personal',route:['codex'],reason:'worker started'}];
 await hooks.act('view',{dataset:{view:'usage'}});
 assert.match(node('#content').innerHTML,/build #23/);
 assert.doesNotMatch(node('#content').innerHTML,/<span class="mono">—<\/span><span class="mono">build #23/);
});
test('Models includes custom connections and ordinary refresh does not probe CLIs',async()=>{
 const {node,hooks,calls,responses}=await app();assert.ok(!calls.some(([,args])=>args?.method==='agents_status'));
 responses.machine_config={agents:{'personal <unsafe>':{adapter:'/custom/worker',accounts:[],enabled:false,secret_ref:'dev.holt.custom.68747470733a2f2f6578616d706c652e636f6d2f76312f636861742f636f6d706c6574696f6e73/personal-model'}},accounts:{}};
 await hooks.act('view',{dataset:{view:'models'}});await hooks.act('open-models',{});
 assert.match(node('#content').innerHTML,/personal &lt;unsafe&gt;/);assert.doesNotMatch(node('#content').innerHTML,/<unsafe>/);assert.match(node('#content').innerHTML,/CLI unavailable|Status not checked/);await hooks.act('edit-connection',{dataset:{name:'personal <unsafe>'}});assert.match(node('#content').innerHTML,/data-action="remove-custom-model" data-name="personal &lt;unsafe&gt;"/);
 responses.agents_status=new Error('status check failed');await assert.rejects(hooks.act('refresh-models',{}),/status check failed/);assert.equal(hooks.state.modelBusy,false);
});
test('Accounts can be created, renamed, attached and removed through explicit controls',async()=>{
 const {node,hooks,responses}=await app();
 responses.machine_config={agents:{codex:{adapter:'/codex',accounts:['personal'],enabled:true}},accounts:{personal:{reserve:.3,windows:['5h'],guess:{'5h':1000}}},runners:{},devices:{}};
 hooks.state.config=structuredClone(responses.machine_config);await hooks.act('view',{dataset:{view:'models'}});
 const html=node('#content').innerHTML;
 assert.match(html,/<h2>Accounts<\/h2>/);assert.match(html,/data-action="add-account"/);assert.match(html,/data-action="rename-account"/);assert.match(html,/data-action="remove-account"/);assert.match(html,/data-action="edit-connection" data-name="codex"/);
 assert.doesNotMatch(html,/data-action="unlink-account"/);
 responses.machine_config={agents:{codex:{adapter:'/codex',accounts:['fallback'],enabled:true},antigravity:{adapter:'/agy',accounts:['personal','fallback'],enabled:true}},accounts:{personal:{reserve:.3,windows:['5h'],guess:{'5h':1000}},fallback:{reserve:.3,windows:['5h'],guess:{'5h':1000}}},runners:{},devices:{}};
 hooks.state.config=structuredClone(responses.machine_config);responses.unlink_account=structuredClone(responses.machine_config);responses.unlink_account.agents.antigravity.accounts=['fallback'];
 await hooks.act('view',{dataset:{view:'models'}});assert.match(node('#content').innerHTML,/data-action="unlink-account" data-name="personal" data-model="antigravity"/);
 await hooks.act('unlink-account',{dataset:{name:'personal',model:'antigravity'}});assert.deepEqual([...hooks.state.config.agents.antigravity.accounts],['fallback']);
});
test('queued runs offer Start now and invoke start_run',async()=>{
 const {node,hooks,responses,calls}=await app();responses.start_run=true;hooks.state.runs=[{id:13,item:'D-4',step:1,stage:'build',status:'queued',project:'demo',summary:'Waiting for account pacing or reset'}];
 await hooks.act('view',{dataset:{view:'now'}});assert.match(node('#content').innerHTML,/Start now/);assert.match(node('#content').innerHTML,/data-action="start-run" data-id="13"/);
 await hooks.act('start-run',{dataset:{id:'13'}});assert.ok(calls.some(([m,a])=>m==='api'&&a?.method==='start_run'&&a?.params?.id===13));
});
test('Redirect asks for a note, sends it to stop_run and ignores an empty note',async()=>{
 const {node,hooks,responses,calls}=await app();responses.stop_run=true;
 hooks.state.runs=[{id:21,item:'D-4',step:1,stage:'build',status:'running',agent:'codex',project:'demo',summary:'worker started'},{id:22,item:'D-4',step:2,stage:'build',status:'running',agent:'owner',project:'demo'}];
 await hooks.act('view',{dataset:{view:'now'}});
 const html=node('#content').innerHTML;
 assert.match(html,/data-action="redirect-run" data-id="21"/);assert.match(html,/data-action="stop-run" data-id="21"/);
 assert.doesNotMatch(html,/data-action="redirect-run" data-id="22"/);
 let pending=hooks.act('redirect-run',{dataset:{id:'21'}});node('#question-input').value='Use the shared helper';node('#question').close('ok');await pending;
 const call=calls.find(([,a])=>a?.method==='stop_run');assert.deepEqual(call[1].params,{id:21,note:'Use the shared helper'});
 pending=hooks.act('redirect-run',{dataset:{id:'21'}});node('#question-input').value='   ';node('#question').close('ok');await pending;
 assert.equal(calls.filter(([,a])=>a?.method==='stop_run').length,1);
});
test('Now renders branching factory mind map with step phase rails and toggles to list',async()=>{
 const {node,hooks}=await app();
 hooks.state.items=[{id:'D-4',title:'Add <H> icon',status:'building',impact:'M',effort:'S',steps:[{n:1,title:'Build SVG icon',effort:'S',status:'building',owner:false}]}];
 hooks.state.runs=[
  {id:14,item:'D-4',step:0,stage:'review',status:'running',agent:'antigravity',project:'demo',summary:'worker started'},
  {id:13,item:'D-4',step:1,stage:'build',status:'waiting_review',agent:'antigravity',project:'demo',summary:'waiting for model review'},
  {id:11,item:'D-4',step:0,stage:'plan',status:'merged',agent:'antigravity',project:'demo',summary:'stage complete'}
 ];
 await hooks.act('view',{dataset:{view:'now'}});
 const html=node('#content').innerHTML;
 assert.match(html,/Factory map/);assert.match(html,/D-4-plan/);assert.match(html,/D-4-1/);assert.match(html,/D-4-review #14/);
 assert.match(html,/Review \(1\)/);assert.doesNotMatch(html,/<H>/);assert.match(html,/&lt;H&gt;/);
 await hooks.act('now-mode',{dataset:{mode:'list'}});
 assert.match(node('#content').innerHTML,/<h2>Runs<\/h2>/);assert.match(node('#content').innerHTML,/D-4\/1 · build/);
});

test('Usage renders only configured real account dials, resets and explicit estimates',async()=>{
 const {node,hooks}=await app();hooks.state.telemetry.accounts=[{name:'personal <unsafe>',agents:['worker'],reserve:.3,reserved:100,windows:[{name:'5h',seconds:18000,capacity:1000,used:250,reset:'2026-12-02T01:00Z',learned:false}]}];
 hooks.state.telemetry.stages=[{stage:'build',units:60,runs:2},{stage:'review',units:40,runs:1}];hooks.state.telemetry.projects_usage=[{project:'demo <unsafe>',units_7d:75,runs:2},{project:'other',units_7d:25,runs:1}];
 await hooks.act('view',{dataset:{view:'usage'}});const html=node('#content').innerHTML;
 assert.match(html,/class="fr dial"/);assert.match(html,/25%/);assert.match(html,/ESTIMATE/);assert.match(html,/personal &lt;unsafe&gt;/);assert.match(html,/Allowances/);assert.match(html,/usage-stats/);assert.match(html,/Limits not read yet/);assert.doesNotMatch(html,/<unsafe>/);assert.doesNotMatch(html,/claude-sub|44%|18.40/);
});
test('Usage and Now expose the routing queue and reported request ledger',async()=>{
 const {node,hooks}=await app();
 hooks.state.runs=[{id:23,item:'D-4',step:1,stage:'build',status:'queued',project:'demo',summary:'Waiting for account pacing or reset; scheduler retries in 3600 seconds'},{id:24,item:'D-4',step:1,stage:'review',status:'merged',project:'demo',agent:'antigravity',account:'subscription'}];
 hooks.state.telemetry.run_details=[{id:23,stage:'build',status:'queued',eligible_accounts:['personal']},{id:24,stage:'review',status:'merged',account:'subscription'}];
 hooks.state.telemetry.accounts=[{name:'personal <safe>',agents:['codex'],reserve:.3,reserved:0,windows:[{name:'5h',seconds:18000,capacity:1000,used:250,reset:'2026-12-02T01:00Z',learned:false}]}];
 hooks.state.telemetry.samples=[{id:1,at:'2026-12-02T05:10:00Z',run:24,account:'subscription',stage:'review',input:200,output:80,units:280},{id:2,at:'2026-12-02T05:12:00Z',run:23,account:'personal',stage:'build',input:300,output:50,units:350}];
 hooks.state.telemetry.routing_log=[{id:23,at:'2026-12-02T05:15:00Z',project:'demo',item:'D-4',stage:'build',status:'queued',requested:'foreman',selected:false,agent:null,account:null,model:null,route:['codex:configured-model','antigravity'],reason:'Waiting for account pacing or reset; scheduler retries in 3600 seconds'},{id:24,at:'2026-12-02T05:10:00Z',project:'demo',item:'D-4',stage:'review',status:'merged',requested:'antigravity',selected:true,agent:'antigravity',account:'subscription',model:'gemini-flash',route:['antigravity'],reason:'stage complete'}];
 await hooks.act('view',{dataset:{view:'usage'}});
 let html=node('#content').innerHTML;
 assert.match(html,/Routing · live and recent/);assert.match(html,/Requests · reported usage/);assert.match(html,/build #23/);assert.match(html,/Waiting for account pacing/);assert.match(html,/review #24/);assert.doesNotMatch(html,/<safe>/);
 hooks.state.nowMode='list';await hooks.act('view',{dataset:{view:'now'}});
 html=node('#content').innerHTML;
 assert.match(html,/Waiting for account pacing/);assert.match(html,/routing-note/);assert.doesNotMatch(html,/<safe>/);
});
test('Board uses foreman readiness and synchronises selected item detail',async()=>{
 const {node,hooks}=await app();hooks.state.items.push({id:'D-2',title:'Second task',status:'planned',impact:'M',effort:'M',steps:[],depends_on:['D-1']});hooks.state.telemetry.ready=[{item:'D-1',step:1}];
 await hooks.act('go-board',{});assert.match(node('#content').innerHTML,/Impact by effort/);assert.match(node('#content').innerHTML,/Find item/);
 await hooks.act('select-item',{dataset:{id:'D-2'}});assert.match(node('#content').innerHTML,/blocked · D-1/);
 await hooks.act('board-filter',{dataset:{filter:'ready'}});assert.doesNotMatch(node('#content').innerHTML,/Second task/);
});
test('Direction sections keep unsaved text and unedited sections across navigation',async()=>{
 const {node,hooks,emit}=await app();await hooks.act('view',{dataset:{view:'direction'}});
 emit('input',{dataset:{directionSection:'Vision'},value:'An unsaved vision <safe>'});
 await hooks.act('go-board',{});await hooks.act('view',{dataset:{view:'direction'}});
 assert.match(node('#content').innerHTML,/An unsaved vision &lt;safe&gt;/);assert.match(node('#content').innerHTML,/Clarity/);assert.match(node('#content').innerHTML,/Unsaved direction draft/);
});
test('Documents preserve drafts when another document is selected',async()=>{
 const {node,hooks,responses,emit}=await app();responses.docs=[{path:'docs/a.md',text:'---\nkind: research\n---\nFirst'},{path:'docs/b.md',text:'---\nkind: research\n---\nSecond'}];
 await hooks.act('view',{dataset:{view:'docs'}});node('#doc-kind').value='research';node('#doc-paths').value='';node('#doc-body').value='Unsaved document';emit('input',{id:'doc-body',dataset:{}});
 await hooks.act('select-doc',{dataset:{path:'docs/b.md'}});await hooks.act('select-doc',{dataset:{path:'docs/a.md'}});assert.match(node('#content').innerHTML,/Unsaved document/);
});
test('Guarded reviews attach to the actual build step in a multi-step item',async()=>{
 const {node,hooks}=await app();hooks.state.items=[{id:'D-1',title:'Two steps',status:'building',steps:[{n:1,title:'First',status:'built'},{n:2,title:'Second',status:'building'}]}];hooks.state.runs=[{id:4,item:'D-1',project:'demo',step:0,stage:'review',status:'running'},{id:3,item:'D-1',project:'demo',step:2,stage:'build',status:'waiting_review'},{id:1,item:'D-1',project:'demo',step:1,stage:'build',status:'merged'}];hooks.state.telemetry.run_details=[{id:4,build_run:3}];
 await hooks.act('view',{dataset:{view:'now'}});const html=node('#content').innerHTML;assert.match(html,/D-1-review #4/);assert.equal((html.match(/D-1-review #4/g)||[]).length,1);
});
test('Engine animation follows real activity and freezes with project pause',async()=>{
 const {node,hooks}=await app();hooks.state.projects[0].paused=false;hooks.state.runs=[{id:4,item:'D-1',project:'demo',step:1,stage:'build',status:'running'}];await hooks.act('go-bridge',{});assert.match(node('#content').innerHTML,/engine-link flowing/);
 hooks.state.projects[0].paused=true;await hooks.act('go-bridge',{});assert.match(node('#content').innerHTML,/engine paused/);assert.doesNotMatch(node('#content').innerHTML,/engine-link flowing/);
});
test('Project wizard starts with an explicit folder step and makes no model calls',async()=>{
 const {node,hooks,calls}=await app();await hooks.act('add-project',{});assert.match(node('#content').innerHTML,/Folder/);assert.match(node('#content').innerHTML,/wizard-path/);assert.ok(!calls.some(([,a])=>['research','approve_idea','draft_direction'].includes(a?.method)));
});

test('review findings offer rechecking existing code without dispatching a build',async()=>{
 const {node,hooks,responses,calls}=await app();hooks.state.needs=[{id:15,kind:'failed',project:'demo',item:'D-1',step:1,payload:{run:20,review_retry:true,report:'Review findings'}}];responses.retry_review={run:23};
 await hooks.act('go-bridge',{});assert.match(node('#content').innerHTML,/Retry review · keep code/);
 await hooks.act('retry-review',{dataset:{id:'20'}});assert.ok(calls.some(([,a])=>a?.method==='retry_review'&&a.params.id===20));
 assert.ok(!calls.some(([,a])=>a?.method==='approve_idea'||a?.method==='start_run'));
});

test('completed review jobs display the actual verdict instead of a merged approval',async()=>{
 const {node,hooks}=await app();hooks.state.runs=[{id:22,project:'demo',item:'D-1',step:0,stage:'review',status:'merged'}];hooks.state.telemetry.reviews=[{review_run:22,passed:false}];
 hooks.state.nowMode='list';await hooks.act('view',{dataset:{view:'now'}});assert.match(node('#content').innerHTML,/changes requested/);
 hooks.state.telemetry.reviews[0].passed=true;await hooks.act('view',{dataset:{view:'now'}});assert.match(node('#content').innerHTML,/approved/);assert.doesNotMatch(node('#content').innerHTML,/changes requested/);
});

test('item cards open records and Next shows Up next',async()=>{
 const {node,hooks}=await app();await hooks.act('go-board',{});
 assert.match(node('#content').innerHTML,/class="item-card[^"]*" data-action="item"/);
 await hooks.act('item',{dataset:{id:'D-1'}});assert.match(node('#content').innerHTML,/Done when/);
 await hooks.act('go-bridge',{});assert.match(node('#content').innerHTML,/Up next/);
});
test('run details show the selected run, actual model, verdict and source without generating work',async()=>{
 const {node,hooks,calls}=await app();hooks.state.runs=[{id:5,item:'D-1',project:'demo',stage:'review',status:'merged',agent:'antigravity',summary:'Complete <safe>'},{id:3,item:'D-1',project:'demo',stage:'build',status:'merged'}];
 hooks.state.telemetry.run_details=[{id:5,model:'actual-model',build_run:3,account:'personal'}];hooks.state.telemetry.reviews=[{review_run:5,passed:false,mode:'general',risk:'guarded'}];
 await hooks.act('run',{dataset:{id:'5'}});const html=node('#content').innerHTML;
 assert.match(html,/Run #5/);assert.match(html,/actual-model/);assert.match(html,/Source build #3/);assert.match(html,/changes requested/);assert.match(html,/Complete &lt;safe&gt;/);
 assert.ok(!calls.some(([,a])=>['start_run','retry_review','approve_idea'].includes(a?.method)));
});
test('factory stage run details do not try to open a nonexistent item',async()=>{
 const {node,hooks,calls}=await app();hooks.state.runs=[{id:9,item:'@direction',project:'demo',stage:'direction',status:'queued'}];
 await hooks.act('run',{dataset:{id:'9'}});assert.match(node('#content').innerHTML,/Run #9/);assert.match(node('#content').innerHTML,/Start now/);
 assert.ok(!calls.some(([,a])=>a?.method==='ui_item'));
});

test('a hard provider cooldown explains the reset and disables Start now',async()=>{
 const {node,hooks}=await app();hooks.state.runs=[{id:12,item:'D-1',project:'demo',stage:'review',status:'queued',account:'limited',summary:'Waiting for account capacity'}];
 hooks.state.telemetry.accounts=[{name:'limited',empty_until:'2099-12-07T09:56:33Z'}];hooks.state.telemetry.run_details=[{id:12,eligible_accounts:['limited']}];
 await hooks.act('view',{dataset:{view:'now'}});const html=node('#content').innerHTML;
 assert.match(html,/Provider limit · limited · resets/);assert.match(html,/data-id="12" disabled title=/);assert.match(html,/cannot override a provider limit/);
});

test('idea titles and engine stages expose working record and keyboard targets',async()=>{
 const {node,hooks}=await app();hooks.state.items=[{id:'D-4',title:'Inspect this idea',status:'idea',source:'owner',impact:'H',effort:'S',steps:[]}];hooks.state.needs=[];
 await hooks.act('go-bridge',{});const html=node('#content').innerHTML;
 assert.match(html,/data-action="up-open" data-id="D-4"/);
 assert.match(html,/role="button" data-action="view" data-view="now"/);
});

test('a previous provider limit does not disable an available fallback route',async()=>{
 const {node,hooks}=await app();hooks.state.runs=[{id:12,item:'D-1',project:'demo',stage:'review',status:'queued',account:'limited'}];
 hooks.state.telemetry.accounts=[{name:'limited',empty_until:'2099-12-07T09:56:33Z'},{name:'available',empty_until:null}];hooks.state.telemetry.run_details=[{id:12,eligible_accounts:['limited','available']}];
 await hooks.act('view',{dataset:{view:'now'}});assert.doesNotMatch(node('#content').innerHTML,/data-id="12" disabled/);
});

test('subscription windows display provider quota separately from Holt token budgets',async()=>{
 const {node,hooks}=await app();
 hooks.state.telemetry.accounts=[{name:'codex',agents:['codex'],reserved:50000,reserve:.3,windows:[{name:'7d',seconds:604800,capacity:20000000,used:1500000}],provider_usage:{available:true,source:'Account service',plan:'edu',observed_at_unix:Date.now()/1000,windows:[{name:'5h',seconds:18000,used_percent:98,reset_unix:Date.now()/1000+1200},{name:'7d',seconds:604800,used_percent:82,reset_unix:Date.now()/1000+60000}]}}];
 await hooks.act('view',{dataset:{view:'usage'}});
 const html=node('#content').innerHTML;
 assert.match(html,/98% <small>used/);assert.match(html,/82% <small>used/);
 await hooks.act('usage-mode',{dataset:{value:'left'}});assert.match(node('#content').innerHTML,/2% <small>left/);assert.match(node('#content').innerHTML,/18% <small>left/);assert.match(html,/PROVIDER/);
 assert.doesNotMatch(html,/50K%|50000%|82 \/ 100 tokens|1.5M \/ 20M/);
 assert.equal(hooks.state.telemetry.accounts[0].windows[0].capacity,20000000);
});
test('unavailable and expired subscription limits are explicit',async()=>{
 const {node,hooks}=await app();
 hooks.state.telemetry.accounts=[{name:'codex',reserve:.3,windows:[],provider_usage:{available:false,reason:'Sign-in required'}}];
 await hooks.act('view',{dataset:{view:'usage'}});assert.match(node('#content').innerHTML,/Sign-in required/);
 hooks.state.telemetry.accounts[0].provider_usage={available:true,source:'Account service',observed_at_unix:100,windows:[{name:'5h',seconds:18000,used_percent:98,reset_unix:200,expired:true}]};
 await hooks.act('view',{dataset:{view:'usage'}});assert.match(node('#content').innerHTML,/LAST READING/);assert.match(node('#content').innerHTML,/Refresh needed/);
});

test('Usage period filters aggregate tokens while counting a run once and retaining unassigned reports',async()=>{
 const {node,hooks}=await app(),now=Date.now();
 hooks.state.runs=[{id:40,project:'demo',agent:'coding-cli',model:'my-model'}];
 hooks.state.telemetry.run_details=[{id:40,stage:'build'}];
 hooks.state.telemetry.samples=[{run:40,at:new Date(now-1000).toISOString(),account:'personal',input:100,output:20},{run:40,at:new Date(now-2000).toISOString(),account:'personal',input:50,output:10},{run:41,at:new Date(now-3*86400000).toISOString(),account:'other',input:200,output:80},{run:null,at:new Date(now-3000).toISOString(),account:'personal',input:5,output:1}];
 await hooks.act('view',{dataset:{view:'usage'}});let html=node('#content').innerHTML;
 assert.match(html,/my-model/);assert.match(html,/<strong title="466">466<\/strong>/);assert.match(html,/<strong title="2">2<\/strong>/);
 await hooks.act('usage-period',{dataset:{value:'1'}});html=node('#content').innerHTML;
 assert.match(html,/<strong title="186">186<\/strong>/);assert.match(html,/<strong title="1">1<\/strong>/);assert.match(html,/24 hours/);assert.match(html,/<span>Runs<\/span>/);
});

test('Stage pills switch routes and compact groups expand without writing config',async()=>{
 const {node,hooks,calls}=await app();hooks.state.config={agents:{worker:{adapter:'/worker',enabled:true,accounts:['personal']}},accounts:{}};hooks.state.routes={build:['worker:builder'],review:{vendor:'different_from_builder'}};
 await hooks.act('view',{dataset:{view:'models'}});let html=node('#content').innerHTML;
 assert.match(html,/data-action="model-stage" data-stage="build" aria-pressed="true"/);assert.doesNotMatch(html,/<select id="model-stage"/);
 assert.match(html,/id="route-body-build" hidden/);
 await hooks.act('toggle-route-group',{dataset:{stage:'build'}});assert.match(node('#content').innerHTML,/id="route-body-build" >/);
 await hooks.act('model-stage',{dataset:{stage:'review'}});html=node('#content').innerHTML;assert.match(html,/data-stage="review" aria-pressed="true"/);assert.match(html,/Different vendor from builder/);
 await hooks.act('toggle-route-group',{dataset:{stage:'build'}});assert.match(node('#content').innerHTML,/id="route-body-build" hidden/);
 assert.ok(!calls.some(([,a])=>['set_project_route','write_machine_config','start_run'].includes(a?.method)));
});

test('Routing animates assigned running workers only and freezes for paused or queued work',async()=>{
 const {node,hooks}=await app();hooks.state.config={agents:{worker:{adapter:'/worker',enabled:true,accounts:[]}},accounts:{}};hooks.state.routes={build:['worker']};hooks.state.projects[0].paused=false;
 hooks.state.runs=[{id:50,project:'demo',stage:'build',agent:'worker',status:'queued'}];
 await hooks.act('view',{dataset:{view:'models'}});assert.doesNotMatch(node('#content').innerHTML,/routing-wire flowing|animateMotion/);
 hooks.state.runs[0].status='running';await hooks.act('model-stage',{dataset:{stage:'build'}});assert.match(node('#content').innerHTML,/routing-wire flowing/);assert.match(node('#content').innerHTML,/animateMotion/);
 hooks.state.projects[0].paused=true;await hooks.act('model-stage',{dataset:{stage:'build'}});assert.doesNotMatch(node('#content').innerHTML,/routing-wire flowing|animateMotion/);
});

test('Expanded route editor saves the ordered connections and provider models through the project API',async()=>{
 const {node,hooks,responses,calls}=await app();
 const rows=[{querySelector:s=>({value:s==='.route-agent'?'worker':'specific-model'})},{querySelector:s=>({value:s==='.route-agent'?'fallback':''})}];
 node('.route-editor[data-stage="build"]').querySelectorAll=()=>rows;
 responses.set_project_route={build:['worker:specific-model','fallback']};
 await hooks.act('save-route',{dataset:{stage:'build'}});
 const request=calls.find(([,a])=>a?.method==='set_project_route')[1].params;
 assert.equal(request.project,'demo');assert.equal(request.stage,'build');assert.deepEqual([...request.workers],['worker:specific-model','fallback']);
});

test('Usage refresh rereads telemetry through the native API',async()=>{
 const {hooks,calls}=await app();await hooks.act('view',{dataset:{view:'usage'}});const before=calls.filter(([,a])=>a?.method==='ui_snapshot').length;await hooks.act('refresh',{});assert.equal(calls.filter(([,a])=>a?.method==='ui_snapshot').length,before+1);
});

test('Settings edits the global worker cap',async()=>{
 const {node,hooks,responses}=await app();responses.machine_config={agents:{},accounts:{},runners:{},devices:{},limits:{max_parallel_runs:3,run_max_tokens:1000,run_timeout_seconds:60}};hooks.state.config=structuredClone(responses.machine_config);
 await hooks.act('view',{dataset:{view:'setup'}});assert.match(node('#content').innerHTML,/Maximum active workers/);
 node('#max-parallel-runs').value='10';node('#run-max-tokens').value='2000';node('#run-timeout-seconds').value='120';node('#autonomy').value='full';await hooks.act('save-limits-settings',{});
 assert.equal(responses.machine_config.autonomy,'full');assert.equal(responses.machine_config.limits.max_parallel_runs,10);assert.equal(responses.machine_config.limits.run_max_tokens,2000);assert.equal(responses.machine_config.limits.run_timeout_seconds,120);
});

test('Setup shows fail-safe billing per account and the autonomy mode',async()=>{
 const {node,hooks,responses}=await app();responses.machine_config={agents:{claude:{adapter:'claude',accounts:['personal']},custom:{adapter:'openai-compatible',accounts:['key'],secret_ref:'holt-custom:x'}},accounts:{personal:{windows:['5h']},key:{windows:['5h']}},runners:{},devices:{}};hooks.state.config=structuredClone(responses.machine_config);
 await hooks.act('view',{dataset:{view:'models'}});const html=node('#content').innerHTML;
 assert.match(html,/Auto · subscription/);assert.match(html,/Auto · api/);
 await hooks.act('view',{dataset:{view:'setup'}});assert.match(node('#content').innerHTML,/Split · plan on your clicks/);
});

test('a connection edits its stages and price in place',async()=>{
 const {node,hooks,calls,responses}=await app();
 responses.machine_config={agents:{custom:{adapter:'holt-agent-opencode',secret_ref:'keychain-reference',stages:['build','plan'],accounts:['api'],enabled:true}},accounts:{api:{reserve:0}},runners:{},devices:{}};
 hooks.state.config=structuredClone(responses.machine_config);hooks.state.modelProvider='Custom connection';
 await hooks.act('view',{dataset:{view:'models'}});assert.doesNotMatch(node('#content').innerHTML,/conn-stage-build/);
 await hooks.act('edit-connection',{dataset:{name:'custom'}});const html=node('#content').innerHTML;
 assert.match(html,/id="conn-stage-plan" checked/);assert.match(html,/id="conn-stage-review" >/);assert.match(html,/conn-price-input/);assert.doesNotMatch(html,/keychain-reference/);
 for(const stage of ['build','plan','direction','research','prioritise','review','status'])node('#conn-stage-'+stage).checked=stage==='build';
 node('#conn-price-input').value='0.27';node('#conn-price-output').value='1.1';
 responses.update_connection={...responses.machine_config};
 await hooks.act('save-connection',{dataset:{name:'custom'}});
 assert.deepEqual(calls.find(([,a])=>a?.method==='update_connection')[1].params,{name:'custom',stages:['build'],price_input:'0.27',price_output:'1.1'});
 assert.equal(hooks.state.modelEdit,'');
});

test('account editor exposes the active configured window and saves it without forcing other estimates',async()=>{
 const {node,hooks,responses}=await app();
 responses.machine_config={agents:{deepseek:{adapter:'holt-agent-opencode',accounts:['deepseek-account'],enabled:true}},accounts:{'deepseek-account':{windows:['1d'],reserve:0,guess:{'1d':1000000,'5h':3000000000}}},runners:{},devices:{}};
 hooks.state.config=structuredClone(responses.machine_config);hooks.state.modelProvider='Custom connection';
 await hooks.act('view',{dataset:{view:'models'}});const html=node('#content').innerHTML;
 assert.match(html,/data-account="deepseek-account" data-field="1d"/);assert.match(html,/1d/);assert.match(html,/value="1000000"/);
 const field=node('[data-account="deepseek-account"][data-field="1d"]');field.dataset.account='deepseek-account';field.dataset.field='1d';field.value='5000000';
 await hooks.act('save-limits',{dataset:{name:'deepseek'}});
 const saved=responses.machine_config.accounts['deepseek-account'];
 assert.equal(saved.guess['1d'],5000000);assert.equal(saved.guess['5h'],3000000000);assert.deepEqual([...saved.windows],['1d']);
});

test('wizard direction is a conversation: draft, reply to redraft, approve to continue',async()=>{
 const {node,hooks,responses,calls}=await app();responses.answer=true;responses.draft_direction={run:3};
 hooks.state.wizard={step:2,project:'demo',path:'/p',config:'',direction:'',checks:'',share:1};
 await hooks.act('view',{dataset:{view:'addproject'}});assert.match(node('#content').innerHTML,/wizard-brief/);
 node('#wizard-brief').value='A tracker for solo developers';await hooks.act('wizard-draft',{});
 assert.ok(calls.some(([,a])=>a?.method==='draft_direction'&&a.params.brief==='A tracker for solo developers'));
 hooks.state.needs=[{id:5,kind:'direction',project:'demo',payload:{generated:true,draft:'## Vision\nTrack it',questions:['Who uses it?'],request:{thread:[{owner:'Keep it small'}]}}}];responses.needs_you=hooks.state.needs;
 await hooks.act('view',{dataset:{view:'addproject'}});const html=node('#content').innerHTML;
 assert.match(html,/Who uses it\?/);assert.match(html,/You: Keep it small/);assert.match(html,/Approve this direction/);
 node('#wizard-reply').value='Mostly me';await hooks.act('wizard-redraft',{});
 assert.ok(calls.some(([,a])=>a?.method==='answer'&&a.params.answer==='redraft'&&a.params.note==='Mostly me'));
 await hooks.act('wizard-approve',{});assert.ok(calls.some(([,a])=>a?.method==='answer'&&a.params.id===5&&a.params.answer==='approve'));assert.equal(hooks.state.wizard.step,3);
});

test('Up next starts picked ideas and rejects one in a click',async()=>{
 const {node,hooks,responses,calls}=await app();responses.approve_idea=true;responses.move_item=true;
 const idea=(id,title,impact,effort)=>({id,title,kind:'idea',status:'considering',source:'owner',impact,effort,steps:[],done_when:[]});
 hooks.state.items=[idea('D-2','Keep','H','S'),idea('D-3','Old','M','S')];responses.items=hooks.state.items;
 responses.needs_you=[{id:9,kind:'ideas',project:'demo',payload:{proposed_reject:{'D-3':'Off the new direction'}}}];
 responses.status={projects:[{name:'demo',paused:true}],runs:[]};
 await hooks.act('refresh',{});await hooks.act('go-bridge',{});const html=node('#content').innerHTML;
 assert.match(html,/Off direction: Off the new direction/);assert.match(html,/Start these \(2\)/);
 await hooks.act('up-toggle',{dataset:{id:'D-3'}});assert.match(node('#content').innerHTML,/Start these \(1\)/);
 await hooks.act('start-up',{});
 assert.ok(calls.some(([,a])=>a?.method==='resume'));
 assert.deepEqual(calls.filter(([,a])=>a?.method==='approve_idea').map(([,a])=>a.params.id),['D-2']);
 await hooks.act('up-reject',{dataset:{id:'D-3'}});
 const move=calls.find(([,a])=>a?.method==='move_item')[1].params;assert.equal(move.status,'rejected');assert.equal(move.reason,'Off the new direction');
});

test('Needs you keeps each details open state across option picks and toggles',async()=>{
 const {node,hooks,emit}=await app();
 const need=(id,kind,payload)=>({id,kind,project:'demo',created:'2026-12-01T00:00:00Z',payload});
 hooks.state.needs=[need('dir-need','direction',{draft:'# Direction'}),need('fail-need','failed',{report:'Failed',options:[{title:'Retry'}]})];
 const tag=(html,id)=>html.match(new RegExp(`<details data-need="${id}"[^>]*>`))?.[0] || '';
 const isOpen=(html,id)=>/\bopen\b/.test(tag(html,id));
 await hooks.act('view',{dataset:{view:'bridge'}});let html=node('#content').innerHTML;
 assert.ok(isOpen(html,'dir-need'),'direction defaults open');assert.ok(!isOpen(html,'fail-need'),'failed defaults closed');
 hooks.state.needOpen['dir-need']=false;
 await hooks.act('choose-option',{dataset:{id:'fail-need',index:'0'}});html=node('#content').innerHTML;
 assert.ok(!isOpen(html,'dir-need'),'option re-render keeps direction closed');
 hooks.state.needOpen['fail-need']=true;
 await hooks.act('choose-option',{dataset:{id:'fail-need',index:'0'}});html=node('#content').innerHTML;
 assert.ok(isOpen(html,'fail-need'),'option re-render keeps failed open');
 emit('toggle',{dataset:{need:'fail-need'},open:false});assert.equal(hooks.state.needOpen['fail-need'],false);
});
test('items can be reserved and approved with changes from the item page',async()=>{
 const {node,hooks,responses,calls}=await app();
 const record={id:'D-4',title:'Idea',kind:'idea',status:'idea',source:'owner',impact:'M',effort:'S',done_when:[],steps:[]};
 responses.item={record,text:'---\nid: D-4\n---\nBody'};responses.ui_item={evidence:[],history:'',report:''};responses.reserve={reserved_by:'me'};
 hooks.state.itemId='D-4';await hooks.act('view',{dataset:{view:'item'}});const html=node('#content').innerHTML;
 assert.match(html,/data-action="reserve-item"/);assert.match(html,/Change and plan/);
 await hooks.act('reserve-item',{dataset:{}});assert.ok(calls.some(([,a])=>a?.method==='reserve'&&a.params.id==='D-4'&&a.params.release===false));
});

test('Needs you a sends the same answer call as the primary button',async()=>{
 const {node,hooks,responses,calls,emit}=await app(),need={id:31,kind:'review',project:'demo',item:'D-1',payload:{title:'Review <safe>'}};
 responses.needs_you=[need];responses.answer=true;await hooks.act('refresh',{});await hooks.act('go-bridge',{});
 assert.match(node('#content').innerHTML,/aria-current="true"/);
 await hooks.act('answer',{dataset:{id:'31',answer:'approve'}});const button=calls.filter(([,a])=>a?.method==='answer').pop()[1].params;
 calls.length=0;hooks.state.needIndex=0;await emit('keydown',{key:'a',target:{tagName:'DIV'}});
 const key=calls.find(([,a])=>a?.method==='answer')[1].params;assert.deepEqual(key,button);
});

test('Needs you j moves the selection and a approves the second entry',async()=>{
 const {hooks,responses,calls,emit}=await app();
 responses.needs_you=[{id:41,kind:'review',project:'demo',item:'D-1',payload:{title:'First'}},{id:42,kind:'review',project:'demo',item:'D-2',payload:{title:'Second'}}];responses.answer=true;
 await hooks.act('refresh',{});await hooks.act('go-bridge',{});hooks.state.needIndex=0;
 await emit('keydown',{key:'j',target:{tagName:'DIV'}});assert.equal(hooks.state.needIndex,1);
 await emit('keydown',{key:'a',target:{tagName:'DIV'}});
 const answer=calls.filter(([,a])=>a?.method==='answer').pop()[1].params;assert.equal(answer.id,42);
});

test('Needs you r sends no API call when the reason is cancelled',async()=>{
 const {node,hooks,responses,calls,emit}=await app();
 responses.needs_you=[{id:51,kind:'irreversible',project:'demo',item:'D-1',payload:{title:'Drop a table'}}];
 await hooks.act('refresh',{});await hooks.act('go-bridge',{});calls.length=0;
 const pending=emit('keydown',{key:'r',target:{tagName:'DIV'}});node('#question').close('');await pending;
 assert.ok(!calls.some(([,a])=>a?.method==='answer'));
});

test('Needs you r does nothing for a need without a reject action',async()=>{
 const {hooks,responses,calls,emit}=await app();
 responses.needs_you=[{id:92,kind:'health',project:'demo',item:'D-1',payload:{title:'All good'}}];responses.answer=true;
 await hooks.act('refresh',{});await hooks.act('go-bridge',{});calls.length=0;
 await emit('keydown',{key:'r',target:{tagName:'DIV'}});
 assert.ok(!calls.some(([,a])=>a?.method==='answer'));
});

test('Needs you number keys pick the matching option tile',async()=>{
 const {hooks,responses,emit}=await app();
 responses.needs_you=[{id:61,kind:'irreversible',project:'demo',item:'D-1',payload:{title:'Pick',options:[{title:'Keep'},{title:'Drop'}]}}];
 await hooks.act('refresh',{});await hooks.act('go-bridge',{});hooks.state.needIndex=0;
 await emit('keydown',{key:'1',target:{tagName:'DIV'}});assert.equal(hooks.state.choices[61],0);
});

test('Needs you keys do nothing while an input has focus',async()=>{
 const {hooks,responses,calls,emit}=await app();
 responses.needs_you=[{id:71,kind:'review',project:'demo',item:'D-1',payload:{title:'Guard'}}];responses.answer=true;
 await hooks.act('refresh',{});await hooks.act('go-bridge',{});calls.length=0;
 await emit('keydown',{key:'a',target:{tagName:'INPUT'}});assert.ok(!calls.some(([,a])=>a?.method==='answer'));
});

test('Needs you ? shows the key list in the question dialog',async()=>{
 const {node,hooks,responses,emit}=await app();
 responses.needs_you=[{id:81,kind:'review',project:'demo',item:'D-1',payload:{title:'Keys'}}];
 await hooks.act('refresh',{});await hooks.act('go-bridge',{});emit('keydown',{key:'?',target:{tagName:'DIV'}});
 assert.equal(node('#question').open,true);node('#question').close('');
});

test('Needs you keys do nothing in the tray popover',async()=>{
 const {hooks,responses,calls,emit}=await app({search:'?popover'});
 responses.needs_you=[{id:93,kind:'review',project:'demo',item:'D-1',payload:{title:'Popover'}}];responses.answer=true;
 await hooks.act('refresh',{});calls.length=0;
 await emit('keydown',{key:'a',target:{tagName:'DIV'}});
 assert.ok(!calls.some(([,a])=>a?.method==='answer'));
});

test('Needs you r does nothing for an owner failure',async()=>{
 const {hooks,responses,calls,emit}=await app();
 responses.needs_you=[{id:94,kind:'failed',project:'demo',item:'D-1',payload:{title:'Owner task',owner:true}}];responses.answer=true;
 await hooks.act('refresh',{});await hooks.act('go-bridge',{});calls.length=0;
 await emit('keydown',{key:'r',target:{tagName:'DIV'}});
 assert.ok(!calls.some(([,a])=>a?.method==='answer'));
});

test('Needs you r parks a non-owner failure with a reason',async()=>{
 const {node,hooks,responses,calls,emit}=await app();
 responses.needs_you=[{id:95,kind:'failed',project:'demo',item:'D-1',payload:{title:'Retry',owner:false}}];responses.answer=true;
 await hooks.act('refresh',{});await hooks.act('go-bridge',{});calls.length=0;
 const pending=emit('keydown',{key:'r',target:{tagName:'DIV'}});node('#question-input').value='Too risky';node('#question').close('ok');await pending;
 const answer=calls.find(([,a])=>a?.method==='answer')[1].params;
 assert.equal(answer.answer,'park');assert.equal(answer.note,'Too risky');
});

test('Needs you focuses the selected entry after a Bridge render',async()=>{
 const {node,hooks,responses}=await app();const focused=[];
 responses.needs_you=[{id:96,kind:'review',project:'demo',item:'D-1',payload:{title:'Focus'}}];
 node('#content').querySelector=selector=>selector==='.selected'?{focus:options=>focused.push(options?.preventScroll)}:null;
 await hooks.act('refresh',{});focused.length=0;await hooks.act('go-bridge',{});
 assert.deepEqual(focused,[true]);
 await hooks.act('refresh',{});
 assert.deepEqual(focused,[true],'a passive refresh keeps focus where the owner left it');
});

test('Needs you digits pick the nth rendered option tile',async()=>{
 const {hooks,responses,calls,emit}=await app();
 responses.needs_you=[{id:97,kind:'review',project:'demo',item:'D-1',payload:{title:'Pick',options:['stray',{title:'First'},{title:'Second'}]}}];responses.answer=true;
 await hooks.act('refresh',{});await hooks.act('go-bridge',{});calls.length=0;
 await emit('keydown',{key:'1',target:{tagName:'DIV'}});await emit('keydown',{key:'a',target:{tagName:'DIV'}});
 const answer=calls.find(([,a])=>a?.method==='answer')?.[1];
 assert.match(answer.params.note,/First/,'the first rendered tile, not the raw first option');
});

test('Command K opens the palette and choosing Runs switches to the Runs view',async()=>{
 const {node,hooks,emit}=await app();
 const pending=emit('keydown',{key:'k',metaKey:true,target:{tagName:'DIV'}});
 assert.equal(node('#question').open,true);
 node('#question-input').value='Runs';node('#question').close('ok');await pending;
 assert.equal(hooks.state.view,'now');
});

test('Command K cancel leaves the current view unchanged',async()=>{
 const {node,hooks,emit}=await app(),before=hooks.state.view;
 const pending=emit('keydown',{key:'k',metaKey:true,target:{tagName:'DIV'}});
 node('#question').close('');await pending;
 assert.equal(hooks.state.view,before);
});

test('Command K leaves disabled actions out of the palette',async()=>{
 const {node,emit}=await app(),el=node('[data-action]');
 el.dataset={action:'start-run',id:'12'};el.textContent='Start now';el.disabled=true;
 let pending=emit('keydown',{key:'k',metaKey:true,target:{tagName:'DIV'}});
 assert.doesNotMatch(node('#question-form').innerHTML,/Start now/);
 node('#question').close('');await pending;
 el.disabled=false;pending=emit('keydown',{key:'k',metaKey:true,target:{tagName:'DIV'}});
 assert.match(node('#question-form').innerHTML,/Start now/);
 node('#question').close('');await pending;
});

test('Command K leaves repeated action labels out of the palette',async()=>{
 const {node,emit}=await app();
 for(const id of ['dup-a','dup-b']){const el=node('#'+id);el.dataset={action:'answer',id:'31'};el.textContent='Approve';}
 const pending=emit('keydown',{key:'k',metaKey:true,target:{tagName:'DIV'}});
 assert.doesNotMatch(node('#question-form').innerHTML,/Approve/);
 node('#question').close('');await pending;
});

test('API accounts show pay-as-you-go cost instead of a missing allowance',async()=>{
 const {node,hooks}=await app();
 hooks.state.config={agents:{deepseek:{adapter:'holt-agent-opencode',accounts:['key'],enabled:true,secret_ref:'ref'}},accounts:{key:{windows:['1d']}},runners:{},devices:{}};
 hooks.state.telemetry.accounts=[{name:'key',billing:'api',cost_month:1.25,windows:[]}];
 hooks.state.telemetry.samples=[{id:1,at:new Date().toISOString(),run:1,account:'key',stage:'build',input:10,output:5,units:15,cost:1.25}];
 await hooks.act('view',{dataset:{view:'models'}});assert.match(node('#content').innerHTML,/Pay-as-you-go · \$1\.25 this month/);assert.doesNotMatch(node('#content').innerHTML,/Allowance unavailable/);
 await hooks.act('view',{dataset:{view:'usage'}});assert.match(node('#content').innerHTML,/<span>Cost<\/span><strong>\$1\.25<\/strong>/);
});

test('a first launch with no project opens the three-step onboarding',async()=>{
 const {node,hooks}=await app();hooks.state.project='';
 await hooks.act('go-bridge',{});const html=node('#content').innerHTML;
 assert.match(html,/Foreman/);assert.match(html,/Models/);assert.match(html,/data-action="add-project"/);
});

test('Board hides shipped items until the Shipped switch is on',async()=>{
 const {node,hooks}=await app();hooks.state.items.push({id:'D-9',title:'Old work',status:'shipped',impact:'M',effort:'S',steps:[]});
 await hooks.act('go-board',{});let html=node('#content').innerHTML;
 assert.doesNotMatch(html,/D-9/);assert.match(html,/role="switch" aria-checked="false"/);assert.match(html,/Shipped 1/);
 await hooks.act('toggle-shipped',{});html=node('#content').innerHTML;
 assert.match(html,/D-9/);assert.match(html,/aria-checked="true"/);
});

test('status proposals list evidence and send only the ticked ones',async()=>{
 const {node,hooks,calls,responses}=await app();responses.check_status={run:5};responses.answer=true;
 hooks.state.needs=[{id:7,project:'demo',kind:'status',payload:{done:[{id:'D-1',step:1,evidence:'src/about.js renders it'},{id:'D-2',step:null,evidence:'commit abc123'}]},created:'2026-12-04T00:00Z'}];
 await hooks.act('go-bridge',{});let html=node('#content').innerHTML;
 assert.match(html,/Done outside Holt/);assert.match(html,/src\/about.js renders it/);
 await hooks.act('go-board',{});assert.match(node('#content').innerHTML,/data-action="check-status"/);
 await hooks.act('toggle-status',{dataset:{question:'7',index:'1'}});
 await hooks.act('apply-status',{dataset:{id:'7'}});
 const sent=calls.find(([,a])=>a?.method==='answer')[1].params;assert.deepEqual(sent,{id:7,answer:'approve',approved:[0]});
 await hooks.act('check-status',{});assert.ok(calls.some(([,a])=>a?.method==='check_status'&&a.params.project==='demo'));
});
test('Debug sends a bug straight to planning and threads its progress and decisions',async()=>{
 const {node,hooks,calls,responses}=await app();responses.new_item={id:'D-2'};responses.approve_idea={run:5};
 const bug={...responses.items[0],id:'D-2',title:'Save does nothing <b>',bug:true,status:'building'};responses.items=[responses.items[0],bug];
 await hooks.act('view',{dataset:{view:'debug'}});node('#bug-text').value='Save does nothing <b>\nClick Save on Settings; nothing is written.';await hooks.act('send-bug',{});
 const sent=calls.find(([,a])=>a?.method==='new_item')[1].params;assert.deepEqual([sent.title,sent.body,sent.bug],['Save does nothing <b>','Click Save on Settings; nothing is written.',true]);
 assert.equal(calls.find(([,a])=>a?.method==='approve_idea')[1].params.id,'D-2');assert.equal(hooks.state.bugId,'D-2');
 hooks.state.runs=[{id:5,item:'D-2',stage:'plan',status:'merged',project:'demo'},{id:6,item:'D-2',step:1,stage:'build',status:'running',project:'demo'}];
 hooks.state.needs=[{id:9,project:'demo',item:'D-2',kind:'failed',payload:{title:'Build failed'}}];
 await hooks.act('view',{dataset:{view:'debug'}});const html=node('#content').innerHTML;
 assert.doesNotMatch(html,/<b>/);assert.match(html,/Save does nothing &lt;b&gt;/);assert.match(html,/Build and verify/);assert.match(html,/Done when: Tests pass/);
 assert.ok(html.indexOf('#5')<html.indexOf('Build and verify')&&html.indexOf('Build and verify')<html.indexOf('#6'),'plan shows after its run, before the build');
 assert.match(html,/data-action="answer"/);assert.doesNotMatch(html,/Add an About section/,'only bugs are threads');
});

test('Bridge lists builds waiting for review and runs every click-only run in one action',async()=>{
 const {node,hooks,calls,responses}=await app();responses.start_run=true;hooks.state.projects=[{name:'demo',paused:false}];
 hooks.state.runs=[{id:5,item:'D-1',step:1,stage:'build',status:'waiting_review',project:'demo',agent:'deepseek'},{id:6,item:'D-1',step:0,stage:'review',status:'queued',project:'demo',summary:'Waiting for account capacity or an account reset'},{id:7,item:'@research',step:0,stage:'research',status:'queued',project:'demo',summary:'Split mode runs this on your click; press Start now'},{id:8,item:'D-2',step:0,stage:'plan',status:'queued',project:'demo',owner_started:true,summary:'Starting now (owner override)'}];
 await hooks.act('go-bridge',{});const html=node('#content').innerHTML;
 assert.match(html,/Builds waiting for review · 1/);assert.match(html,/data-action="start-run" data-id="6"/);assert.match(html,/data-action="review-run" data-id="5"/);
 assert.match(html,/2 runs wait for your click/);assert.match(html,/Needs you <span class="amber-text mono">2</);
 assert.ok(html.indexOf('engine-frame')<html.indexOf('Needs you')&&html.indexOf('Needs you')<html.indexOf('>Up next')&&html.indexOf('>Up next')<html.indexOf('>In progress<'));
 await hooks.act('start-brain',{});
 assert.deepEqual(calls.filter(([,a])=>a?.method==='start_run').map(([,a])=>a.params.id),[6,7]);
});

test('Brain and muscle roles save only changed first choices and widen a build-only connection',async()=>{
 const {node,hooks,calls,responses}=await app();
 const config={agents:{claude:{adapter:'holt-agent-claude',accounts:['claude-sub'],enabled:true},deepseek:{adapter:'holt-agent-opencode',accounts:['ds'],enabled:true,secret_ref:'k',stages:['build'],price:{input:0.3,output:1.2}}},accounts:{'claude-sub':{},ds:{billing:'api'}},runners:{},devices:{}};
 responses.machine_config=config;responses.update_connection=config;responses.set_project_route={};responses.route_snapshot={plan:['claude'],build:['deepseek:v4-flash']};
 hooks.state.config=config;hooks.state.routes=structuredClone(responses.route_snapshot);
 await hooks.act('view',{dataset:{view:'models'}});const html=node('#content').innerHTML;
 assert.match(html,/Brain and muscle/);assert.match(html,/<summary>Advanced/);
 node('#role-brain').value='claude';node('#role-muscle').value='deepseek';
 const radio=node('input[name="role-reviews"]:checked');radio.value='muscle';
 hooks.state.routes=structuredClone(responses.route_snapshot);
 await hooks.act('save-roles',{});
 const widen=calls.find(([,a])=>a?.method==='update_connection')[1].params;
 assert.deepEqual(widen.stages,['build','review']);assert.equal(widen.price_input,0.3);
 const routes=calls.filter(([,a])=>a?.method==='set_project_route').map(([,a])=>[a.params.stage,a.params.workers]);
 assert.deepEqual(routes,[['direction',['claude']],['research',['claude']],['prioritise',['claude']],['repair',['deepseek']],['review',['deepseek']]]);
});

test('failed cards say what happened and what to do, and a conflict retry carries a filled note',async()=>{
 const {node,hooks,calls,responses}=await app();responses.answer=true;
 hooks.state.needs=[
  {id:1,project:'demo',kind:'failed',item:'D-1',step:1,shown_at:'x',payload:{run:5,report:'rebase conflict; resolve conflict with main on d-1/1-x',options:['retry','park','take']}},
  {id:2,project:'demo',kind:'failed',item:'D-2',step:1,shown_at:'x',payload:{run:6,report:'Review findings: [{"file":"a.rs","line":3,"message":"Handle <None>"}]',options:['retry','park','take']}},
  {id:3,project:'demo',kind:'audit',item:'D-3',shown_at:'x',payload:{item:'D-3',report:'ok'}}];
 await hooks.act('go-bridge',{});const html=node('#content').innerHTML;
 assert.match(html,/Its branch conflicts with newer changes on main/);
 assert.match(html,/Review asked for 1 change</);assert.match(html,/a\.rs:3<\/span> Handle &lt;None&gt;/);
 assert.match(html,/Audit: check one merged item/);
 const pending=hooks.act('answer',{dataset:{id:'1',answer:'approve',note:'true',noteValue:'Rebase this branch onto main'}});
 assert.equal(node('#question-input').value,'Rebase this branch onto main');node('#question').close('ok');await pending;
 const sent=calls.find(([,a])=>a?.method==='answer')[1].params;assert.equal(sent.answer,'retry');assert.equal(sent.note,'Rebase this branch onto main');
});
test('a stopped failure says Resume and retries only that held step',async()=>{
 const {node,hooks,calls,responses}=await app();responses.answer=true;
 hooks.state.needs=[{id:4,project:'demo',kind:'failed',item:'D-1',step:1,shown_at:'x',payload:{run:7,stopped:true,report:'Stopped by owner. Resume continues from the work log.'}}];
 await hooks.act('go-bridge',{});const html=node('#content').innerHTML;
 assert.match(html,/>Resume</);
 await hooks.act('answer',{dataset:{id:'4',answer:'approve'}});
 const sent=calls.find(([,a])=>a?.method==='answer')[1].params;
 assert.deepEqual(sent,{id:4,answer:'retry'});
});
test('a failed card diagnoses its run and each cause shows exactly one action',async()=>{
 const {node,hooks,calls,responses}=await app();responses.diagnose={run:9};responses.answer=true;
 hooks.state.needs=[{id:10,project:'demo',kind:'failed',item:'D-1',step:1,payload:{run:5,report:'quick failed',title:'Failed'}}];
 await hooks.act('go-bridge',{});let html=node('#content').innerHTML;
 assert.match(html,/data-action="diagnose" data-id="10"/);
 await hooks.act('diagnose',{dataset:{id:'10'}});
 assert.deepEqual(calls.find(([,a])=>a?.method==='diagnose')[1].params,{need:10});
 const causes={step:'retry',main_bug:'bug',flaky:'bug',bookkeeping:'reverify',environment:'park'};
 for(const [cause,action] of Object.entries(causes)){
  hooks.state.needs=[{id:20,project:'demo',kind:'failed',item:'D-1',step:1,payload:{run:5,report:'quick failed',diagnosis:{cause,explanation:`why ${cause}`,action}}}];
  await hooks.act('go-bridge',{});html=node('#content').innerHTML;
  assert.match(html,new RegExp(`why ${cause}`),`${cause} explanation is shown`);
  const plain=[...html.matchAll(/data-answer="([^"]*)"([^>]*)>/g)].filter(m=>!/data-note/.test(m[2])).map(m=>m[1]);
  assert.equal(plain.filter(a=>a===action).length,1,`${cause} shows exactly one ${action} action`);
  assert.match(html,/data-answer="retry" data-note="true"/,'Retry with note stays');
  assert.match(html,/data-action="split-failed"/,'Split stays');
  assert.match(html,/data-answer="take"/,'Take ownership stays');
  assert.match(html,/data-answer="park"/,'Park stays');
  assert.doesNotMatch(html,/data-action="diagnose"/,'a diagnosed card needs no second diagnosis');
  await hooks.act('answer',{dataset:{id:'20',answer:action}});
  assert.deepEqual(calls.filter(([,a])=>a?.method==='answer').pop()[1].params,{id:20,answer:action});
 }
});
test('a failed stage run has no Diagnose button',async()=>{
 const {node,hooks}=await app();
 hooks.state.needs=[{id:40,project:'demo',kind:'failed',item:'D-1',step:0,payload:{run:5,report:'quick failed'}}];
 await hooks.act('go-bridge',{});const html=node('#content').innerHTML;
 assert.match(html,/Retry with note/);
 assert.doesNotMatch(html,/data-action="diagnose"/);
});
test('a failed owner card keeps its Open owner task action even with a stored diagnosis',async()=>{
 const {node,hooks}=await app();
 hooks.state.needs=[{id:30,project:'demo',kind:'failed',item:'D-1',step:1,payload:{run:5,owner:true,report:'quick failed',diagnosis:{cause:'main_bug',explanation:'main broke',action:'file a bug'}}}];
 await hooks.act('go-bridge',{});const html=node('#content').innerHTML;
 assert.match(html,/Open owner task/);
 assert.match(html,/data-answer="approve"/);
 assert.doesNotMatch(html,/data-answer="bug"/);
});
test('a new idea asks for Holt\'s take and opens it with Build, Keep and Drop',async()=>{
 const {node,hooks,calls,responses}=await app();responses.new_item={id:'D-1'};responses.move_item=true;
 node('#new-idea').onclick();node('#editor-text').value='Faster reviews\nCut review cost';await node('#editor-save').onclick();
 const created=calls.find(([,a])=>a?.method==='new_item')[1].params;assert.equal(created.take,true);assert.equal(created.title,'Faster reviews');
 assert.equal(hooks.state.view,'item');
 hooks.state.answers=[{run:9,stage:'take',status:'merged',target:'item:D-1',agent:'deepseek',answer:{fit:'Fits <b>leverage</b>',overlaps:['D-1'],effort:'S',risks:['Touches review'],rewrite:'Route reviews to the cheap model'}}];
 responses.item.record.status='idea';await hooks.openItem('D-1');
 const html=node('#content').innerHTML;assert.match(html,/Holt's take/);assert.match(html,/Fits &lt;b&gt;leverage/);assert.match(html,/Route reviews to the cheap model/);assert.match(html,/data-action="approve-idea"/);assert.match(html,/>Build</);assert.match(html,/data-action="drop-idea"/);
 await hooks.act('drop-idea',{});const drop=calls.find(([,a])=>a?.method==='move_item')[1].params;assert.equal(drop.status,'rejected');assert.equal(drop.id,'D-1');
});
test('Ask sends the target and question, and shows the answer in place',async()=>{
 const {node,hooks,calls,responses}=await app();responses.ask={run:11};
 await hooks.openItem('D-1');assert.match(node('#content').innerHTML,/data-action="ask"/);
 const pending=hooks.act('ask',{dataset:{target:'item:D-1',frontier:'true'}});node('#question-input').value='Why is this blocked?';node('#question').close('ok');await pending;
 const sent=calls.find(([,a])=>a?.method==='ask')[1].params;assert.deepEqual([sent.target,sent.question,sent.frontier],['item:D-1','Why is this blocked?',true]);
 hooks.state.answers=[{run:11,stage:'ask',status:'merged',target:'item:D-1',question:'Why is this blocked?',agent:'claude',frontier:true,answer:{answer:'It waits on <D-2>.'}}];
 await hooks.openItem('D-1');const html=node('#content').innerHTML;assert.match(html,/It waits on &lt;D-2&gt;\./);assert.match(html,/frontier/);
});
test('a failed step offers Escalate, which retries it on the frontier route',async()=>{
 const {node,hooks,calls,responses}=await app();responses.answer=true;
 const need={id:3,project:'demo',kind:'failed',item:'D-1',step:1,payload:{run:8,report:'standard failed'},created:'2026-12-01T10:00:00Z'};
 responses.needs_you=[need];hooks.state.needs=[need];await hooks.act('go-bridge',{});
 assert.match(node('#content').innerHTML,/data-action="escalate"/);assert.match(node('#content').innerHTML,/data-target="need:3"/);
 await hooks.act('escalate',{dataset:{id:'3'}});
 const sent=calls.find(([,a])=>a?.method==='answer')[1].params;assert.deepEqual([sent.id,sent.answer,sent.escalate],[3,'retry',true]);
});
test('Health shows first-pass rate and cost per route',async()=>{
 const {node,hooks}=await app();hooks.state.telemetry.route_stats=[{stage:'build',agent:'deepseek',runs:4,merged:2,first_pass:1,input:1000,output:500,cost_usd:0.0123}];
 await hooks.act('view',{dataset:{view:'health'}});const html=node('#content').innerHTML;assert.match(html,/deepseek/);assert.match(html,/50%/);assert.match(html,/\$0\.01/);
});

test('the menu shows six entries and folds the rest under More',async()=>{
 const {node,hooks}=await app();
 assert.doesNotMatch(node('#nav').innerHTML,/Health/);assert.match(node('#nav').innerHTML,/data-action="toggle-more"/);
 await hooks.act('toggle-more',{});assert.match(node('#nav').innerHTML,/Health/);
 hooks.state.moreOpen=false;await hooks.act('view',{dataset:{view:'models'}});assert.match(node('#nav').innerHTML,/Health/);
});

test('Next explains why nothing runs',async()=>{
 const {node,hooks,responses,calls}=await app();responses.approve_direction=true;
 responses.status={projects:[{name:'demo',paused:false,direction_approved:false}],runs:[]};
 await hooks.act('refresh',{});await hooks.act('go-bridge',{});assert.match(node('#content').innerHTML,/Approve direction/);
 await hooks.act('approve-direction',{});assert.ok(calls.some(([,a])=>a?.method==='approve_direction'&&a.params.project==='demo'));
 responses.status={projects:[{name:'demo',paused:true,direction_approved:true}],runs:[]};
 await hooks.act('refresh',{});await hooks.act('go-bridge',{});assert.match(node('#content').innerHTML,/Holt is paused/);
});

test('Find next work sends the focus note',async()=>{
 const {node,hooks,responses,calls}=await app();responses.research={run:1};responses.resume=true;
 await hooks.act('go-bridge',{});node('#find-note').value='onboarding';await hooks.act('find-work',{});
 assert.deepEqual(calls.find(([,a])=>a?.method==='research')[1].params,{project:'demo',note:'onboarding'});
});

test('Build now creates the idea without a take and starts planning',async()=>{
 const {node,hooks,responses,calls}=await app();responses.new_item={id:'D-5'};responses.approve_idea=true;responses.resume=true;
 node('#new-idea').onclick();node('#editor-text').value='Quick thing\nDetails';await node('#editor-alt').onclick();
 assert.equal(calls.find(([,a])=>a?.method==='new_item')[1].params.take,false);
 assert.ok(calls.some(([,a])=>a?.method==='approve_idea'&&a.params.id==='D-5'));
 assert.equal(hooks.state.view,'now');
});

test('Next asks about the whole project',async()=>{
 const {node,hooks,responses}=await app();
 responses.answers=[{run:12,stage:'ask',status:'merged',target:'project:demo',question:'What next?',agent:'claude',answer:{answer:'Start with onboarding.'}}];
 await hooks.act('refresh',{});await hooks.act('go-bridge',{});
 assert.match(node('#content').innerHTML,/data-target="project:demo"/);assert.match(node('#content').innerHTML,/Start with onboarding\./);
});
