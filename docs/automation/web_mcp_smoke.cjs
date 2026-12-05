// Run against the built app, e.g. node web_mcp_smoke.cjs http://localhost:8000/app/ plan.dxf
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const crypto=require('node:crypto');
const {chromium}=require(process.env.PLAYWRIGHT_MODULE||'playwright');
(async()=>{
  const [base,drawing]=process.argv.slice(2);
  const bytes=fs.readFileSync(drawing).toString('base64');
  const browser=await chromium.launch({executablePath:process.env.CHROMIUM,
    args:['--enable-unsafe-swiftshader','--use-angle=swiftshader','--enable-unsafe-webgpu']});
  try {
    const page=await browser.newPage({viewport:{width:1440,height:940}});
    const parent=new URL('mcp-smoke-host.html',base).href;
    await page.route(parent,r=>r.fulfill({contentType:'text/html',body:'<iframe style="width:100%;height:90vh"></iframe>'}));
    await page.goto(parent);
    await page.evaluate(async({base,bytes,name})=>{
      const frame=document.querySelector('iframe');
      const origin=location.origin;
      const send=data=>frame.contentWindow.postMessage({source:'opencadstudio-host',...data},origin);
      const pending=new Map();
      window.rpc=(method,params={})=>new Promise((resolve,reject)=>{
        const id=crypto.randomUUID();
        const timer=setTimeout(()=>reject(Error('Timed out: '+method)),60000);
        pending.set(id,response=>{clearTimeout(timer);response.error?reject(Error(response.error.message)):resolve(response.result);});
        send({type:'ocs:mcp',message:{jsonrpc:'2.0',id,method,params}});
      });
      await new Promise((resolve,reject)=>{
        const timeout=setTimeout(()=>reject(Error('Embedded open timed out')),60000);
        window.addEventListener('message',e=>{
          if(e.origin!==origin || e.source!==frame.contentWindow || e.data.source!=='opencadstudio-embed')return;
          if(e.data.type==='ocs:ready')send({type:'ocs:open',name,buffer:Uint8Array.from(atob(bytes),c=>c.charCodeAt(0)).buffer,readOnly:false,hostControls:true});
          if(e.data.type==='ocs:loaded'){clearTimeout(timeout);resolve();}
          if(e.data.type==='ocs:mcp-result'){
            const res=e.data.response;pending.get(res.id)?.(res);pending.delete(res.id);
          }
        });
        frame.src=base+'?embed=1&automation=1';
      });
    },{base,bytes,name:path.basename(drawing)});
    const rpc=(method,params={})=>page.evaluate(([m,p])=>window.rpc(m,p),[method,params]);
    const call=async(name,args={})=>{
      const r=await rpc('tools/call',{name,arguments:args});
      assert.ok(!r.isError,JSON.stringify(r.content).slice(0,600));return r;
    };
    const init=await rpc('initialize');
    console.log('Build',init.serverInfo);
    const {tools}=await rpc('tools/list');
    const digest=init.capabilities.experimental['opencadstudio.build'].tool_schema;
    const native=fs.readFileSync(path.join(__dirname,'../../src/mcp.rs'),'utf8').match(/TOOL_SCHEMA_DIGEST: &str = "([a-f0-9]+)"/)[1];
    const catalog=JSON.stringify(tools);
    const hash=s=>crypto.createHash('sha256').update(s).digest('hex');
    assert.equal(hash(catalog),digest,'Advertised digest differs from the discovered catalog');
    // Only desktop has the external-file-change dialog. Compare the entire catalog
    // using the upstream target-specific action enum from the editor itself.
    const actionSource=fs.readFileSync(path.join(__dirname,'../../src/app/control/actions.rs'),'utf8')
      .split('const NAMES: &[&str] = &[')[1].split('];')[0];
    const actionNames=s=>[...s.matchAll(/^\s*"([^"]+)",/gm)].map(m=>m[1]);
    const desktopEnum=JSON.stringify(actionNames(actionSource));
    const webEnum=JSON.stringify(actionNames(actionSource.replace(/#\[cfg\(not\(target_arch = "wasm32"\)\)\]\s*"[^"]+",/g,'')));
    assert.equal(hash(catalog.replaceAll(webEnum,desktopEnum)),native,'Unexpected browser/desktop schema difference');
    const resources=await rpc('resources/list');
    for(const entry of resources.resources.filter(r=>r.uri.startsWith('cad://guides/'))){
      assert.ok((await rpc('resources/read',{uri:entry.uri})).contents[0].text.length>100);
    }
    const session=(await call('ocs_sessions')).structuredContent.result[0].session_id;
    const run=async(name,args={})=>(await call(name,{ocs_session_id:session,...args})).structuredContent;
    const state=await run('ocs_inspect');
    assert.ok(state.document_id);
    const layers=await run('ocs_read',{op:'layers'});
    assert.ok(layers.count>1);
    const spec=await run('ocs_read',{op:'entity_schema',parameters:{type:'Circle'}});
    assert.ok(spec.schema);
    const change=await run('ocs_execute',{response_detail:'full',request:{op:'entities_create',request_id:crypto.randomUUID(),entities:[{type:'Circle',layer:'MCP-SMOKE',center:[20,30],radius:7}]}});
    const handles=change.result.handles;
    assert.equal(handles.length,1);
    const measurement=await run('ocs_measure',{handles});
    assert.ok(JSON.stringify(measurement).includes(handles[0]));
    const undo=await run('ocs_undo');
    assert.equal(undo.ok,true);
    const capture=await call('ocs_capture',{ocs_session_id:session,scope:'viewport',max_dimension:512});
    assert.ok(capture.content.some(x=>x.type==='image' && x.data.length>100));
    console.log('Verified',tools.length,'tool schemas,',resources.resources.length,'guides,',layers.count,'layers, edit, measurement, undo and capture.');
  }finally{await browser.close();}
})().catch(error=>{console.error(error);process.exitCode=1;});
