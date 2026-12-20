// Isolated offscreen QA using Humanoit's Vite backend, native file reader and viewport.
import {chromium} from '../humanoit/node_modules/playwright-core/index.mjs'
import fs from 'node:fs'
const root='http://127.0.0.1:5872/'
const log=(...s)=>console.log(new Date().toISOString(),...s)
const browser=await chromium.launch({channel:'chrome',headless:true,args:['--enable-gpu','--disable-background-timer-throttling']})
const page=await browser.newPage({viewport:{width:1770,height:1340},deviceScaleFactor:1})
page.on('pageerror',e=>log('ERROR',e.message.slice(0,220)))
page.on('console',m=>{if(m.type()==='error'||/webgl|shader|hardware/i.test(m.text()))log(m.type(),m.text().slice(0,240))})
async function frame(name,view='front'){
 const {url,...info}=await page.evaluate(async view=>{
    const c=window.humanoit,s=c.stage,r=s.renderer
    const [angle,ty,h]=({right:[90,.87,2.1],left:[-90,.87,2.1],back:[180,.87,2.1],front:[0,.87,2.1],hero:[14,.87,2.1],quarter:[29,.87,2.185],face:[4,1.555,.55],profile:[-70,1.555,.55],shoes:[66,.108,.52],coat:[-25,1.114,1.03],rear:[146,.87,2.1]})[view]
    const a=angle*Math.PI/180,cam=s.camera,d=h/(2*Math.tan(cam.fov*Math.PI/360))
    s.orbit.target.set(0,ty,.02)
    cam.position.set(Math.sin(a)*d,ty,d*Math.cos(a)+.02)
    cam.lookAt(s.orbit.target);cam.updateProjectionMatrix();s.orbit.update()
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
 await frame('native-profile','right')
 log('waiting for drafts')
 for(let idle=0;idle<1800;idle++){
   await new Promise(r=>setTimeout(r,1000))
   if(!fs.existsSync('work/proof.job'))continue
   const [name,...views]=fs.readFileSync('work/proof.job','utf8').trim().split(/\s+/)
   fs.unlinkSync('work/proof.job')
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
          if(name==='Lilia'){
       const save=await page.evaluate(async ()=>{
         const c=window.humanoit,{bundle,readProject}=await import('/src/app/storage.js')
         const bytes=await bundle(c.snapshot())
         const verified=await readProject(bytes,c.library)
         if(verified.wardrobe.items.length!==c.s.wardrobe.items.length)throw Error('Wardrobe mismatch')
         return await new Promise(resolve=>{let reader=new FileReader();reader.onload=()=>resolve(reader.result.split(',')[1]);reader.readAsDataURL(new Blob([bytes]))})
       })
       fs.writeFileSync('output/Lilia-Dragon.humanoit',Buffer.from(save,'base64'))
     }
     log('verified',name)
   }catch(e){log('render error',e.message.slice(0,800))}
 }
} finally{await browser.close()}



