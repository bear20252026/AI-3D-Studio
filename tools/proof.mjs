// Isolated offscreen QA using Humanoit's Vite backend, native file reader and viewport.
import {chromium} from '../humanoit/node_modules/playwright-core/index.mjs'
import fs from 'node:fs'
const root='http://127.0.0.1:5872/'
const log=(...s)=>console.log(new Date().toISOString(),...s)
const browser=await chromium.launch({channel:'chrome',headless:true,args:['--enable-gpu','--disable-background-timer-throttling']})
const page=await browser.newPage({viewport:{width:1470,height:940},deviceScaleFactor:1})
page.on('pageerror',e=>log('ERROR',e.message.slice(0,220)))
page.on('console',m=>{if(m.type()==='error'||/webgl|shader|hardware/i.test(m.text()))log(m.type(),m.text().slice(0,240))})
async function frame(name,view='front'){
 const {url,...info}=await page.evaluate(async view=>{
    const c=window.humanoit,s=c.stage,r=s.renderer
    if(view==='face')c.focus('head',false)
    else {c.view.orient(view,false);s.frame()}
    await new Promise(res=>requestAnimationFrame(()=>requestAnimationFrame(res)))
    s.render()
    const gl=r.getContext(),debug=gl.getExtension('WEBGL_debug_renderer_info')
    return {url:r.domElement.toDataURL('image/png'),gpu:debug&&gl.getParameter(debug.UNMASKED_RENDERER_WEBGL),name:c.s.name,active:s.figure.animeFaceActive,clothes:c.s.wardrobe.items.length,triangles:r.info.render.triangles,contextLost:gl.isContextLost(),size:[r.domElement.width,r.domElement.height]}
 },view)
 if(!url.startsWith('data:image/png;base64,'))throw Error('Empty viewport')
 fs.writeFileSync('work/'+name+'.png',Buffer.from(url.split(',')[1],'base64'))
 log(name,JSON.stringify(info))
}
try{
 log('loading')
 await page.goto(root+'editor.html?qa=1&preset=anime&tab=Body&tool=Params&motion=off',{waitUntil:'domcontentloaded',timeout:120000})
 await page.waitForFunction(()=>window.humanoit?.model&&!humanoit.loading&&document.documentElement.dataset.ready==='true',null,{timeout:360000})
 log('native renderer ready')
 await frame('native-anime')
 await frame('native-side','right')
 log('waiting for drafts')
 for(let idle=0;idle<1800;idle++){
   await new Promise(r=>setTimeout(r,1000))
   if(!fs.existsSync('work/render.txt'))continue
   const [name,...views]=fs.readFileSync('work/render.txt','utf8').trim().split(/\s+/)
   fs.unlinkSync('work/render.txt')
   if(name==='exit')break
   if(!/^[a-zA-Z0-9_-]+$/.test(name))continue
   try {
     idle=0
     const data=fs.readFileSync('output/'+name+'.humanoit').toString('base64')
     log('opening',name)
     await page.evaluate(async data=>{
       const {readProject}=await import('/src/app/storage.js')
       const c=window.humanoit,doc=await readProject(Uint8Array.from(atob(data),x=>x.charCodeAt(0)),c.library)
       await c.setup(doc,{fit:true,tab:'Body'})
       c.repaint()
     },data)
     log('assembled')
     for(const view of views)await frame(name+'-'+view,view)
     log('verified',name)
   }catch(e){log('render error',e.message.slice(0,800))}
 }
} finally{await browser.close()}

