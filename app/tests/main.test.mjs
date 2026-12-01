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
 const responses={status:{projects:[{name:'demo',paused:true}],runs:[]},runs:[],needs_you:[],usage:[],items:[record],item:{record,text:'---\nid: D-1\n---\nUser context'},machine_config:{agents:{},accounts:{}},agents_status:{},resume:true};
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
