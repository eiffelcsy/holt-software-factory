// Native WebKit rendering acceptance for the app's own assets (no browser, network or screen capture).
// swift scripts/test-ui-native.swift APP_SOURCE REAL_DATA_JSON OUTPUT_DIR
import AppKit
import WebKit

final class Harness: NSObject, WKNavigationDelegate, WKScriptMessageHandler {
    let web: WKWebView
    let window: NSWindow
    let seed: [String: Any]
    let output: URL
    let source: URL
    var failures = [String]()
    var views = ["bridge","board","usage","usageoverview","now","health","direction","docs","models","modelvisual","setup","item","addproject","guide","card","run","instrument","engine","customprovider"]
    var rendered = 0
    var index = 0
    var minimum = false
    var popover = false
    init(source: URL, seed: [String: Any], output: URL) {
        self.source=source; self.seed=seed; self.output=output
        let config=WKWebViewConfiguration()
        config.preferences.setValue(true,forKey:"allowFileAccessFromFileURLs")
        web=WKWebView(frame:NSRect(x:0,y:0,width:1280,height:900),configuration:config)
        window=NSWindow(contentRect:web.frame,styleMask:[.titled],backing:.buffered,defer:false)
        super.init()
        config.userContentController.add(self,name:"holt")
        let bridge="""
        // Keep this read-only seed deterministic; explicit refresh is tested separately.
        window.setInterval=()=>0;
        window.__errors=[];window.addEventListener('error',e=>window.__errors.push(String(e.message)));window.addEventListener('unhandledrejection',e=>window.__errors.push(String(e.reason)));
        window.__pending=new Map();let nextId=0;
        window.__TAURI__={core:{invoke:(command,args)=>new Promise((resolve,reject)=>{const id=++nextId;window.__pending.set(id,{resolve,reject});window.webkit.messageHandlers.holt.postMessage({id,command,args:args||{}});})},event:{listen:async()=>()=>{}}};
        window.__reply=(id,result,error)=>{const p=window.__pending.get(id);if(!p)return;window.__pending.delete(id);error?p.reject(error):p.resolve(result);};
        """
        config.userContentController.addUserScript(WKUserScript(source:bridge,injectionTime:.atDocumentStart,forMainFrameOnly:true))
        web.navigationDelegate=self; window.contentView=web; window.setFrameOrigin(NSPoint(x:-3000,y:0));window.orderFront(nil)
        web.loadFileURL(source.appendingPathComponent("index.html"),allowingReadAccessTo:source)
    }
    func userContentController(_ userContentController:WKUserContentController,didReceive message:WKScriptMessage){
        guard let m=message.body as? [String:Any],let id=m["id"] as? Int,let command=m["command"] as? String else{return}
        var result:Any=NSNull();var error:Any=NSNull()
        if command=="api",let args=m["args"] as? [String:Any],let method=args["method"] as? String {
            let params=args["params"] as? [String:Any] ?? [:]
            let key=(params["id"] as? String).map { method+"::"+$0 } ?? method
            if let value=seed[key] ?? seed[method]{result=value}else{error="Native rendering harness refuses unseeded/mutating API: \(method)"}
        }
        let data=try! JSONSerialization.data(withJSONObject:[id,result,error],options:[.fragmentsAllowed,.sortedKeys])
        web.evaluateJavaScript("window.__reply(...\(String(data:data,encoding:.utf8)!))",completionHandler:nil)
    }
    func webView(_ webView:WKWebView,didFinish navigation:WKNavigation!){
        DispatchQueue.main.asyncAfter(deadline:.now()+1.5){self.next()}
    }
    func next(){
        if index>=views.count {
            if !minimum && !popover {minimum=true;index=0;views=["bridge","board","usage","usageoverview","now","health","direction","docs","models","modelvisual","setup","card","run","instrument","engine","customprovider"];window.setContentSize(NSSize(width:960,height:640));web.setFrameSize(NSSize(width:960,height:640));next();return}
            if !popover {
                popover=true;index=0;views=["popover"];minimum=false
                window.setContentSize(NSSize(width:420,height:560));web.setFrameSize(NSSize(width:420,height:560))
                var parts=URLComponents(url:source.appendingPathComponent("index.html"),resolvingAgainstBaseURL:false)!;parts.query="popover=1"
                web.loadFileURL(parts.url!,allowingReadAccessTo:source);return
            }
            let summary:[String:Any] = ["failures":failures,"rendered":rendered]
            let data=try! JSONSerialization.data(withJSONObject:summary,options:[.prettyPrinted,.sortedKeys]);try! data.write(to:output.appendingPathComponent("result.json"));print(String(data:data,encoding:.utf8)!);NSApplication.shared.terminate(nil);return
        }
        let view=views[index];index+=1;rendered+=1
        let js:String
        if view=="popover" {js="void 0"}
        else if view=="guide" {js="document.querySelector('[data-view=usage]').click();setTimeout(()=>document.querySelector('#help').click(),100);"}
        else if view=="engine" {js="document.querySelector('[data-view=bridge]').click();setTimeout(()=>{const n=document.querySelector('.engine-node[data-view=now]');n?.focus();n?.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true}));},100);"}
        else if view=="card" {js="document.querySelector('[data-view=board]').click();setTimeout(()=>document.querySelector('.item-card')?.click(),100);"}
        else if view=="run" {js="document.querySelector('[data-view=now]').click();setTimeout(()=>document.querySelector('[data-action=run]')?.click(),100);"}
        else if view=="instrument" {js="document.querySelector('[data-view=bridge]').click();setTimeout(()=>document.querySelector('.instrument[data-view=usage]')?.click(),100);"}
        else if view=="item" {js="document.querySelector('[data-view=board]').click();setTimeout(()=>document.querySelector('[data-action=item]')?.click(),100);"}
        else if view=="models" {js="document.querySelector('[data-view=models]').click();setTimeout(()=>{const panel=document.querySelector('.model-picker');if(!panel)throw Error('Models panel missing');if(!panel.querySelector('[data-action=add-custom-model]'))throw Error('Custom model action missing');panel.scrollIntoView({block:'start'});},100);"}
        else if view=="customprovider" {js="document.querySelector('[data-view=models]').click();setTimeout(async()=>{document.querySelector('.page-intro [data-action=add-custom-model]').click();const dialog=document.querySelector('#question');if(!dialog.open)throw Error('Custom provider form did not open');let form=dialog.querySelector('form');const cancelled=new Promise(resolve=>dialog.addEventListener('close',resolve,{once:true}));form.querySelector('[value=cancel]').click();await cancelled;if(dialog.open)throw Error('Cancel blocked by required fields');document.querySelector('.page-intro [data-action=add-custom-model]').click();form=dialog.querySelector('form');if(!form.querySelector('[name=base_url]'))throw Error('Base URL field missing');if(form.querySelector('[name=route]').value!=='0')throw Error('Save-only default missing');form.querySelector('[name=name]').value='UI fixture provider';form.querySelector('[name=base_url]').value='https://fixture.invalid/v1';form.querySelector('[name=model]').value='vendor/model-name';form.querySelector('[name=api_key]').value='disposable-ui-fixture';const original=window.__TAURI__.core.invoke;window.__TAURI__.core.invoke=async(command,args)=>{if(args?.method==='add_custom_model'){if(args.params.base_url!=='https://fixture.invalid/v1'||args.params.model!=='vendor/model-name'||args.params.route_project!==false)throw Error('Form sent incorrect provider fields');const config=await original('api',{method:'machine_config'});config.agents['ui-fixture-provider-'+innerWidth]={adapter:'holt-agent-custom',accounts:[],enabled:true,secret_ref:'fixture-reference'};return config;}if(args?.method==='adapter_status')return {installed:true,signed_in:true};return original(command,args);};form.querySelector('[value=ok]').click();setTimeout(()=>{window.__TAURI__.core.invoke=original;if(dialog.open)throw Error('Provider dialog did not submit');if(!document.querySelector('.model-row.connected')||!document.querySelector('.model-rows').textContent.includes('ui-fixture-provider'))throw Error('Saved provider not shown immediately');if(document.querySelector('#question-form').textContent.includes('disposable-ui-fixture'))throw Error('Secret retained in form');},150);},100);"}
        else if view=="usageoverview" {js="document.querySelector('[data-view=usage]').click();setTimeout(()=>{if(!document.querySelector('.dial-grid svg'))throw Error('Clock wheel missing');if(!document.querySelector('.usage-stats'))throw Error('Usage totals missing');document.querySelector('[data-action=usage-period][data-value=\"1\"]').click();if(document.querySelector('[data-action=usage-period][data-value=\"1\"]').getAttribute('aria-pressed')!=='true')throw Error('Usage period did not switch');document.querySelector('[data-action=usage-mode][data-value=left]').click();if(document.querySelector('[data-action=usage-mode][data-value=left]').getAttribute('aria-pressed')!=='true')throw Error('Allowance mode did not switch');document.querySelector('.overview-toolbar').scrollIntoView({block:'start'});},100);"}
        else if view=="modelvisual" {js="document.querySelector('[data-view=models]').click();setTimeout(()=>{const stage=document.querySelector('[data-action=model-stage][data-stage=review]');if(!stage)throw Error('Models routing stage pills missing');stage.click();if(document.querySelector('[data-action=model-stage][data-stage=review]').getAttribute('aria-pressed')!=='true')throw Error('Stage pill did not switch');const group=document.querySelector('[data-action=toggle-route-group][data-stage=review]');if(group.getAttribute('aria-expanded')==='true')group.click();document.querySelector('[data-action=toggle-route-group][data-stage=review]').click();if(document.querySelector('#route-body-review').hidden)throw Error('Group did not expand');document.querySelector('[data-action=toggle-route-group][data-stage=review]').click();if(!document.querySelector('#route-body-review').hidden)throw Error('Group did not collapse');if(!document.querySelector('.routing-stage'))throw Error('Routing stage missing');if(!document.querySelector('.routing-visual'))throw Error('Routing visualisation missing');if(!document.querySelector('.routing-holt .holt-icon'))throw Error('Holt routing icon missing');if(!document.querySelector('.route-editor'))throw Error('Route editor missing');if(!document.querySelector(\".limit-row input[data-field='5h']\"))throw Error('5h limit missing');if(!document.querySelector(\".limit-row input[data-field='7d']\"))throw Error('7d limit missing');document.querySelector('.routing-stage').scrollIntoView({block:'start'});},100);"}
        else if view=="addproject" {js="document.querySelector('[data-action=\"add-project\"]').click()"}
        else {js="document.querySelector('.guide-popover [data-action=help]')?.click();document.querySelector('[data-view=\"\(view)\"]').click()"}
        web.evaluateJavaScript(js,completionHandler:nil)
        DispatchQueue.main.asyncAfter(deadline:.now()+0.75){self.inspect(view)}
    }
    func inspect(_ view:String){
        let js="""
        (()=>{const e=document.querySelector('#error');const badActions=[...document.querySelectorAll('.run-actions>button')].filter(n=>{const r=n.getBoundingClientRect();return r.width>160 || r.height>34;}).map(n=>'Oversized action '+n.textContent);const overflow=[...document.querySelectorAll('main button,main input,main select,main textarea')].filter(n=>n.offsetWidth>0&&n.getBoundingClientRect().right>innerWidth+2&&!n.closest('.kanban-scroll')&&!n.closest('dialog')).map(n=>n.textContent.slice(0,60));return JSON.stringify({view,badActions,title:document.querySelector('#title').textContent,errors:window.__errors,alert:e.hidden?'':e.textContent,overflow,svgs:document.querySelectorAll('svg').length,font:document.fonts.check('14px Geist'),content:document.querySelector('#content').textContent.length});})()
        """.replacingOccurrences(of:"{view,badActions,title:",with:"{view:'\(view)',badActions,title:")
        web.evaluateJavaScript(js){value,error in
            if let error=error{self.failures.append("\(view): \(error)")}
            if let text=value as? String,let data=text.data(using:.utf8),let info=try? JSONSerialization.jsonObject(with:data) as? [String:Any] {
                print("\(self.minimum ? "960" : "1280") \(text)")
                if !(info["errors"] as? [String] ?? []).isEmpty || !(info["alert"] as? String ?? "").isEmpty || !(info["overflow"] as? [String] ?? []).isEmpty {self.failures.append("\(view): \(text)")}
                if !(info["badActions"] as? [String] ?? []).isEmpty {self.failures.append("\(view): oversized action")}
                let expected = ["card":"Item", "run":"Run details", "instrument":"Usage", "engine":"Now", "models":"Models", "modelvisual":"Models"]
                if let title=expected[view], info["title"] as? String != title {self.failures.append("\(view): click did not navigate to \(title)")}
                if (info["content"] as? Int ?? 0)<50{self.failures.append("\(view): empty render")}
            }
            let config=WKSnapshotConfiguration();config.rect=self.web.bounds
            self.web.takeSnapshot(with:config){image,error in
                if let image=image,let tiff=image.tiffRepresentation,let bitmap=NSBitmapImageRep(data:tiff),let data=bitmap.representation(using:.png,properties:[:]){try? data.write(to:self.output.appendingPathComponent("\(view)-\(self.minimum ? "960" : "1280").png"))}
                else {self.failures.append("\(view): snapshot \(String(describing:error))")}
                self.next()
            }
        }
    }
}
let args=CommandLine.arguments
if args.count != 4 {fatalError("Usage: swift scripts/test-ui-native.swift APP_SOURCE REAL_DATA_JSON OUTPUT_DIR")}
let seed=try JSONSerialization.jsonObject(with:Data(contentsOf:URL(fileURLWithPath:args[2]))) as! [String:Any]
let output=URL(fileURLWithPath:args[3]);try FileManager.default.createDirectory(at:output,withIntermediateDirectories:true)
let app=NSApplication.shared;app.setActivationPolicy(.accessory)
let harness=Harness(source:URL(fileURLWithPath:args[1],isDirectory:true),seed:seed,output:output)
DispatchQueue.main.asyncAfter(deadline:.now()+90){print("Native render timed out");exit(2)}
app.run()
if !harness.failures.isEmpty{exit(1)}
