// Exercise the shipped frontend against the native bridge contract without calling a model.
import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import vm from 'node:vm';

async function app() {
 const nodes=new Map(),listeners=new Map();
 const node=selector=>{if(!nodes.has(selector))nodes.set(selector,{innerHTML:'',textContent:'',value:'',hidden:false,disabled:false,open:false,dataset:{},addEventListener(){},setAttribute(){},querySelector(){return null;},showModal(){this.open=true;},close(){this.open=false;},focus(){}});return nodes.get(selector);};
 const record={id:'D-1',title:'Add an About section <img src=x>',kind:'plan',status:'planned',source:'owner',impact:'H',effort:'S',done_when:['Tests pass'],steps:[{n:1,title:'Build and verify',effort:'S',status:'planned'}]};
 const calls=[];
 const responses={status:{projects:[{name:'demo',paused:true}],runs:[]},runs:[],needs_you:[],usage:[],pending_needs:0,items:[record],item:{record,text:'---\nid: D-1\n---\nUser context'},machine_config:{agents:{},accounts:{},runners:{},devices:{}},ui_snapshot:{at:"2026-12-01T10:00Z",accounts:[],samples:[],run_details:[],events:[],health:{history:[]},ready:[],reviews:[],direction:"# Direction\n\n## Vision\nTest\n## Pillars\n- **Clarity**: test\n## Now\nTest\n## Never\nNone\n"},ui_item:{evidence:[],history:"",report:""},docs:[],agents_status:{},resume:true};
 const context=vm.createContext({console,setTimeout,clearTimeout,document:{querySelector:node,querySelectorAll:()=>[],addEventListener(type,fn){listeners.set(type,fn);}},window:{__TAURI__:{core:{invoke:async(command,args)=>{calls.push([command,args]);if(command!=='api')return;assert.ok(Object.hasOwn(responses,args.method),`missing mock ${args.method}`);return responses[args.method];}},event:{listen:async()=>()=>{}}}}});
 const source=readFileSync(new URL('../src/main.js',import.meta.url),'utf8')+'\nglobalThis.testHooks={state,act,openItem};';
 const module=new vm.SourceTextModule(source,{context});await module.link(async specifier=>{const dep=new vm.SourceTextModule(readFileSync(new URL("../src/"+specifier.replace("./",""),import.meta.url),"utf8"),{context});await dep.link(()=>{});return dep;});await module.evaluate();
 return {node,calls,hooks:context.testHooks,responses,emit:(type,target)=>listeners.get(type)?.({target})};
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

test('a queued review shows its blocking reason instead of claiming no worker exists',async()=>{
 const {node,hooks}=await app();hooks.state.runs=[{id:8,item:'D-3',stage:'review',status:'queued',project:'demo',summary:'Waiting for account capacity or an account reset'}];
 await hooks.act('view',{dataset:{view:'now'}});assert.match(node('#content').innerHTML,/Waiting for account capacity/);assert.doesNotMatch(node('#content').innerHTML,/Waiting for a worker/);
});

test('reconnecting Codex preserves existing account limits and adapter routing',async()=>{
 const {hooks,responses,calls}=await app();responses.machine_config={agents:{codex:{adapter:'/custom/adapter',accounts:['personal']}},accounts:{personal:{reserve:0.7,windows:['5h'],guess:{'5h':12345}}}};responses.write_machine_config=true;
 await hooks.act('connect-codex',{});const saved=calls.find(([,a])=>a?.method==='write_machine_config')[1].params;assert.equal(saved.agents.codex.adapter,'/custom/adapter');assert.equal(saved.accounts.personal.reserve,0.7);assert.equal(saved.accounts.subscription,undefined);
});
test('queued runs offer Start now and invoke start_run',async()=>{
 const {node,hooks,responses,calls}=await app();responses.start_run=true;hooks.state.runs=[{id:13,item:'D-4',step:1,stage:'build',status:'queued',project:'demo',summary:'Waiting for account pacing or reset'}];
 await hooks.act('view',{dataset:{view:'now'}});assert.match(node('#content').innerHTML,/Start now/);assert.match(node('#content').innerHTML,/data-action="start-run" data-id="13"/);
 await hooks.act('start-run',{dataset:{id:'13'}});assert.ok(calls.some(([m,a])=>m==='api'&&a?.method==='start_run'&&a?.params?.id===13));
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
 await hooks.act('view',{dataset:{view:'usage'}});const html=node('#content').innerHTML;
 assert.match(html,/class="fr dial"/);assert.match(html,/25%/);assert.match(html,/ESTIMATE/);assert.match(html,/personal &lt;unsafe&gt;/);assert.doesNotMatch(html,/<unsafe>/);assert.doesNotMatch(html,/claude-sub|44%|18.40/);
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
 await hooks.act('go-bridge',{});assert.match(node('#content').innerHTML,/changes requested/);
 hooks.state.telemetry.reviews[0].passed=true;await hooks.act('go-bridge',{});assert.match(node('#content').innerHTML,/approved/);assert.doesNotMatch(node('#content').innerHTML,/changes requested/);
});

test('item cards open records and Bridge instruments link to their measured views',async()=>{
 const {node,hooks}=await app();await hooks.act('go-board',{});
 assert.match(node('#content').innerHTML,/class="item-card[^"]*" data-action="item"/);
 await hooks.act('item',{dataset:{id:'D-1'}});assert.match(node('#content').innerHTML,/Done when/);
 await hooks.act('go-bridge',{});assert.match(node('#content').innerHTML,/class="instrument" data-action="view" data-view="usage"/);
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
 const {node,hooks}=await app();hooks.state.needs=[{id:8,project:'demo',kind:'ideas',payload:{ideas:[{id:'D-1',title:'Inspect this idea',source:'owner',effort:'S',impact:'H'}]}}];
 await hooks.act('go-bridge',{});const html=node('#content').innerHTML;
 assert.match(html,/data-action="item" data-id="D-1">Inspect this idea →/);
 assert.match(html,/role="button" data-action="view" data-view="now"/);
 await hooks.act('go-decisions',{});assert.match(node('#content').innerHTML,/Review ideas/);
});

test('a previous provider limit does not disable an available fallback route',async()=>{
 const {node,hooks}=await app();hooks.state.runs=[{id:12,item:'D-1',project:'demo',stage:'review',status:'queued',account:'limited'}];
 hooks.state.telemetry.accounts=[{name:'limited',empty_until:'2099-12-07T09:56:33Z'},{name:'available',empty_until:null}];hooks.state.telemetry.run_details=[{id:12,eligible_accounts:['limited','available']}];
 await hooks.act('view',{dataset:{view:'now'}});assert.doesNotMatch(node('#content').innerHTML,/data-id="12" disabled/);
});
