// Run Humanoit's original export functions, including its native consent dialog.
// A fresh browser session does not touch the user's open editor.
import fs from 'node:fs'
import path from 'node:path'
import {homedir} from 'node:os'
import {fileURLToPath} from 'node:url'
import {chromium} from '../../humanoit/node_modules/playwright-core/index.mjs'
import inspect from '../rig/inspect.mjs'
const here=fileURLToPath(new URL('../../',import.meta.url)),repo=path.join(here,'humanoit')
const home=path.join(homedir(),'Humanoit'),port=5878
const out=path.join(here,'output','Blender-audit'),temp=path.join(here,'work','transfer')
for(const d of [out,temp])fs.mkdirSync(d,{recursive:true})
const log=(...a)=>console.log(new Date().toISOString(),...a)
process.env.HUMANOIT_PACKAGES_ROOT??=path.join(home,'PrivateAssets','Companion','Packages')
process.env.HUMANOIT_EPIC_ROOT??=path.join(home,'Caches','QA-29ef3b4d')
process.chdir(repo);process.argv.push('--port',String(port))
const {createServer}=await import('../../humanoit/node_modules/vite/dist/node/index.js')
const server=await createServer({root:repo,mode:'backend',server:{host:'127.0.0.1',port,strictPort:true}})
let browser
try{
 await server.listen()
 browser=await chromium.launch({channel:'chrome',headless:true,args:['--enable-gpu','--disable-background-timer-throttling','--disable-gpu-watchdog']})
 const page=await browser.newPage({acceptDownloads:true,viewport:{width:1770,height:1340}})
 page.on('pageerror',e=>log('page',e.message.slice(0,220)))
 await page.goto('http://127.0.0.1:'+port+'/editor.html?qa=1&preset=anime&tab=Body&tool=Params&motion=off',{waitUntil:'domcontentloaded',timeout:120000})
 log('Original Full Anime headless startup')
 page.on('console',m=>{if(/lost|error|fail/i.test(m.text()))log('browser',m.text().slice(0,148))})
 page.on('crash',()=>log('Browser page crashed'))
 await page.waitForFunction(()=>window.humanoit?.model&&!humanoit.loading&&document.documentElement.dataset.ready==='true',null,{timeout:540000})
 await inspect(page,['Lilia-Contact'],log)
 const info=await page.evaluate(()=>{
   const c=humanoit,s=c.stage,gl=s.renderer.getContext(),ext=gl.getExtension('WEBGL_debug_renderer_info'),gpu=ext&&gl.getParameter(ext.UNMASKED_RENDERER_WEBGL)
   if(!gpu||/swiftshader|llvmpipe|software adapter/i.test(gpu)||!s.figure.animeFaceActive||gl.isContextLost()||c.s.look.renderStyle!=='anime')throw Error('Full Anime hardware rendering is required')
   const meshes=[]
   s.scene.traverse(o=>{if(o.isMesh&&o.visible&&o.geometry.attributes.position)meshes.push({name:o.name,n:o.geometry.attributes.position.count,tri:(o.geometry.index?.count||o.geometry.attributes.position.count)/3})})
   return {gpu,resolution:c.resolution,name:c.s.name,items:c.s.wardrobe.items.map(({name,type,geometry})=>({name,type,anchor:geometry?.anchor})),meshes}
 })
 fs.writeFileSync(path.join(out,'humanoit.json'),JSON.stringify(info,null,2))
 log('Input',info.name,info.gpu,info.resolution)
 let confirmed=false
 async function download(kind,key){
    const file=path.join(out,'Lilia-'+key+'.glb')
    if(fs.existsSync(file)){log('Already exported',file);return}
    log('exporting',kind,key)
    const wait=page.waitForEvent('download',{timeout:0}).catch(()=>null)
    // Each local operator must review the exact terms before enabling export for this run.
    const attempt=page.evaluate(async k=>(await import('/src/app/export.js')).exportAsset(humanoit,k),kind)
    const consent=page.locator('dialog.license-dialog[open]')
    if(!confirmed){
      const state=await Promise.race([consent.waitFor({timeout:60000}).then(()=>true),attempt.then(()=>false)])
      if(state){
        const text=await consent.innerText()
        if(!text.includes('Character package terms')||!text.includes('December 10, 2026')||!text.includes('applicable royalty obligations'))throw Error('Unexpected publisher agreement')
        if(process.env.LILIA_EXPORT_CONSENT!=='approved-current-run')throw Error('Needs user consent')
        await consent.getByRole('button',{name:'I agree and download',exact:true}).click()
        confirmed=true
      }
    }
    const saved=await attempt
    if(!saved)throw Error('No approved download for '+kind)
    const d=await wait
    await d.saveAs(file)
    log('exported',key,fs.statSync(file).size)
 }
 await download('glb','Posed')
 async function bodyOnly(){
    const bytes=fs.readFileSync(path.join(here,'output/Lilia-Contact.humanoit')).toString('base64')
    await page.evaluate(async raw=>{
      const c=humanoit,doc=await (await import('/src/app/storage.js')).readProject(Uint8Array.from(atob(raw),x=>x.charCodeAt(0)),c.library)
      doc.look.clothing=false
      for(const item of doc.wardrobe.items)item.visible=false
      await c.setup(doc,{fit:true,tab:'Body'});c.repaint()
    },bytes)
    await download('glb','BodyCheck')
 }
 try{await bodyOnly()}catch(e){log('body comparison failed',e.message)}
 await inspect(page,['Lilia-Contact'],()=>{})
 await page.evaluate(async()=>{
   const c=humanoit
   const {buildRig}=await import('/src/rig/local.js')
   await c.eyes.still(()=>buildRig(c,'shapes'))
 })
 log('built original rig',await page.evaluate(()=>humanoit.s.rig?.options))
 await download('animation','FullRig')
 log('Finished')
}finally{await browser?.close();await server.close()}
