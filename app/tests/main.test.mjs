// Exercise the shipped frontend against the native bridge contract without calling a model.
import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import vm from 'node:vm';

async function app() {
 const nodes=new Map();
 const node=selector=>{if(!nodes.has(selector))nodes.set(selector,{innerHTML:'',textContent:'',value:'',hidden:false,disabled:false,open:false,dataset:{},addEventListener(){},querySelector(){return null;},showModal(){this.open=true;},close(){this.open=false;},focus(){}});return nodes.get(selector);};
 const record={id:'D-1',title:'Add an About section <img src=x>',kind:'plan',status:'planned',source:'owner',impact:'H',effort:'S',done_when:['Tests pass'],steps:[{n:1,title:'Build and verify',effort:'S',status:'planned'}]};
 const calls=[];
 const responses={status:{projects:[{name:'demo',paused:true}],runs:[]},runs:[],needs_you:[],usage:[],pending_needs:0,items:[record],item:{record,text:'---\nid: D-1\n---\nUser context'},machine_config:{agents:{},accounts:{}},agents_status:{},resume:true};
 const context=vm.createContext({console,setTimeout,clearTimeout,document:{querySelector:node,addEventListener(){}},window:{__TAURI__:{core:{invoke:async(command,args)=>{calls.push([command,args]);if(command!=='api')return;assert.ok(Object.hasOwn(responses,args.method),`missing mock ${args.method}`);return responses[args.method];}},event:{listen:async()=>()=>{}}}}});
 const source=readFileSync(new URL('../src/main.js',import.meta.url),'utf8')+'\nglobalThis.testHooks={state,act,openItem};';
 const module=new vm.SourceTextModule(source,{context});await module.link(()=>{});await module.evaluate();
 return {node,calls,hooks:context.testHooks,responses};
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
 const {node,hooks,responses}=await app();responses.health={history:[{name:'net_lines',value:42,at:'2026-12-01T00:00:00Z'},{name:'net_lines',value:12,at:'2026-11-30T00:00:00Z'}]};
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
