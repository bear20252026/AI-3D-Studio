// Read-only, isolated renderer for the local Humanoit checkout and this Anime character.
import fs from 'node:fs'
import path from 'node:path'
import {homedir} from 'node:os'
import {fileURLToPath} from 'node:url'
import {chromium} from '../humanoit/node_modules/playwright-core/index.mjs'
const here=fileURLToPath(new URL('../',import.meta.url)), repo=path.join(here,'humanoit')
const [input='output/Lilia-Dragon.humanoit',...views]=process.argv.slice(2)
const source=path.resolve(here,input),name=path.basename(source,'.humanoit')
const out=path.join(here,'output',name+'-views')
const channel=process.env.HUMANOIT_BROWSER||'chrome'
if(!['chrome','msedge'].includes(channel))throw Error('Choose chrome or msedge.')
const data=fs.readFileSync(source).toString('base64')
const home=path.join(homedir(),'Humanoit')
process.env.HUMANOIT_PACKAGES_ROOT??=path.join(home,'PrivateAssets','Companion','Packages')
process.env.HUMANOIT_EPIC_ROOT??=path.join(home,'Caches','QA-29ef3b4d')
const port=5873
const log=(...args)=>console.log(new Date().toISOString(),...args)
process.chdir(repo)
process.argv.push('--port',String(port))
const {createServer}=await import('../humanoit/node_modules/vite/dist/node/index.js')
const server=await createServer({root:repo,mode:'backend',server:{host:'127.0.0.1',port,strictPort:true}})
let browser
try{
 await server.listen()
 const start=performance.now()
 log('Opening Humanoit Full / Anime in',channel,'- please allow several minutes for the first shader compilation.')
 browser=await chromium.launch({channel,headless:true,args:['--enable-gpu','--disable-background-timer-throttling']})
 const page=await browser.newPage({viewport:{width:1770,height:1340},deviceScaleFactor:2})
 page.on('pageerror',e=>log('Page error:',e.message.slice(0,256)))
 await page.goto('http://127.0.0.1:'+port+'/editor.html?qa=1&preset=anime&tab=Body&tool=Params&motion=off',{waitUntil:'domcontentloaded',timeout:120000})
 await page.waitForFunction(()=>window.humanoit?.model&&!humanoit.loading&&document.documentElement.dataset.ready==='true',null,{timeout:420000})
 log('Renderer ready in',Math.ceil((performance.now()-start)/1000),'s')
 const meta=await page.evaluate(async data=>{
   const {readProject}=await import('/src/app/storage.js')
   const c=window.humanoit,doc=await readProject(Uint8Array.from(atob(data),x=>x.charCodeAt(0)),c.library)
   await c.setup(doc,{fit:true,tab:'Body'})
   c.repaint()
   const stage=c.stage,gl=stage.renderer.getContext(),ext=gl.getExtension('WEBGL_debug_renderer_info')
   if(!stage.figure.animeFaceActive||c.s.look.shade!=='studio'||c.s.look.renderStyle!=='anime'||gl.isContextLost())throw Error('Full Anime viewport unavailable.')
   const gpu=ext&&gl.getParameter(ext.UNMASKED_RENDERER_WEBGL)
   if(!gpu||/swiftshader|llvmpipe|software adapter/i.test(gpu))throw Error('Hardware graphics unavailable')
   return {name:c.s.name,gpu,items:c.s.wardrobe.items.map(i=>i.name),references:Object.keys(c.s.attachments),expression:c.s.head.rawExpression}
 },data)
 log(JSON.stringify(meta))
 // Exercise actual orbit events on our own test canvas before exporting full-detail stills.
 const before=await page.evaluate(()=>{
   const stage=humanoit.stage,box=stage.renderer.domElement.getBoundingClientRect()
   return {x:box.x+box.width*.74,y:box.y+box.height*.45,position:stage.camera.position.toArray(),rotation:stage.camera.quaternion.toArray()}
 })
 await page.mouse.move(before.x,before.y);await page.keyboard.down('Alt')
 await page.mouse.down();await page.mouse.move(before.x-102,before.y+31,{steps:5});await page.mouse.up()
 await page.keyboard.up('Alt')
 const delta=await page.evaluate(before=>{
   const s=humanoit.stage
   return {translation:s.camera.position.distanceTo(s.camera.position.clone().fromArray(before.position)),rotation:s.camera.quaternion.angleTo(s.camera.quaternion.clone().fromArray(before.rotation)),lost:s.renderer.getContext().isContextLost()}
 },before)
 log('Canvas input test:',JSON.stringify(delta))
 fs.mkdirSync(out,{recursive:true})
 const results={...meta,channel,inputTest:delta,images:{}}
 for(const view of views.length?views:['hero','front','quarter','right','back','left','rear','face','profile','coat','shoes']){
   const {url,...result}=await page.evaluate(async view=>{
     const presets={hero:[13,.873,2.07,.048],front:[0,.873,2.07,0],right:[90,.873,2.1,.155],left:[-90,.873,2.1,-.155],back:[180,.873,2.1,0],quarter:[32,.873,2.1,.118],rear:[145,.873,2.12,.04],face:[3,1.554,.61,0],profile:[62,1.554,.665,-.02],coat:[17,1.128,1.17,0],shoes:[48,.115,.67,-.062]}
     if(!Object.hasOwn(presets,view))throw Error('Unknown view '+view)
     const [angle,ty,h,offset]=presets[view],a=angle*Math.PI/180
     const s=humanoit.stage,cam=s.camera,r=s.renderer
     const d=h/(2*Math.tan(cam.fov*Math.PI/360))
     s.orbit.target.set(Math.cos(a)*offset,ty,.02-Math.sin(a)*offset)
     cam.position.copy(s.orbit.target)
     cam.position.x+=Math.sin(a)*d;cam.position.z+=Math.cos(a)*d
     cam.lookAt(s.orbit.target);cam.updateProjectionMatrix();s.orbit.update()
     await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))
     s.render({studioOnly:true})
     const url=r.domElement.toDataURL('image/png')
     if(r.getContext().isContextLost()||!url.startsWith('data:image/png;base64,')||!r.info.render.triangles)throw Error('Empty viewport')
     return {url,triangles:r.info.render.triangles,width:r.domElement.width,height:r.domElement.height}
   },view)
   fs.writeFileSync(path.join(out,view+'.png'),Buffer.from(url.split(',')[1],'base64'))
   results.images[view]=result
   log(view,JSON.stringify(result))
 }
 fs.writeFileSync(path.join(out,'render.json'),JSON.stringify(results,null,2))
 log('Saved',out)
} finally {await browser?.close();await server.close()}
