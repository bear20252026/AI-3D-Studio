import {chromium} from '../../humanoit/node_modules/playwright-core/index.mjs'
import {freemem} from 'node:os'
import {execFile} from 'node:child_process'
import {promisify} from 'node:util'
import fs from 'node:fs'
const run=promisify(execFile),out=[],time=Date.now()
const write=o=>{out.push({t:+((Date.now()-time)/1000).toFixed(2),...o});console.log(JSON.stringify(out.at(-1)));fs.writeFileSync('work/game/diagnose.json',JSON.stringify(out,null,2))}
const b=await chromium.launch({headless:true,channel:'chrome',args:['--enable-gpu','--disable-background-timer-throttling','--enable-precise-memory-info']})
const sess=await b.newBrowserCDPSession()
let stop=false,working=false
async function memory(){
 if(stop||working)return
 working=true
 try{
   if(freemem()<3*1024**3){stop=true;write({aborted:'memory limit'});await b.close();return}
   const ids=(await sess.send('SystemInfo.getProcessInfo')).processInfo.map(i=>i.id)
   const {stdout}=await run('powershell.exe',['-NoProfile','-Command',"$p=Get-Process -Id "+ids.join(',')+" -ErrorAction SilentlyContinue;[int](($p|Measure-Object -Property PrivateMemorySize64 -Sum).Sum/1MB);[int](($p|Measure-Object -Property WorkingSet64 -Sum).Sum/1MB)"],{windowsHide:true})
   const [privateMB,rssMB]=stdout.trim().split(/\s+/).map(Number)
   write({privateMB,rssMB,freeMB:Math.round(freemem()/1024**2)})
 }catch{}finally{working=false}
}
const timer=setInterval(memory,4500)
try{
 const page=await b.newPage({viewport:{width:1440,height:900},deviceScaleFactor:2})
 page.on('console',m=>{if(/^(garden |READY|GARDEN)|lost context|compiled with errors|WebGL context lost/i.test(m.text()))write({msg:m.text().slice(0,160)})})
 page.on('pageerror',e=>write({error:e.message.slice(0,200)}))
 page.on('crash',()=>write({crash:true}))
 await page.goto('http://127.0.0.1:5882/play/',{waitUntil:'commit'})
 await page.waitForFunction(()=>window.game&&game.a.solver.stats.ticks>5,null,{timeout:230000})
 await page.evaluate(()=>{
  const {c,a}=game,s=c.stage
  window.mtr={};for(const [o,k] of [[s,'render'],[a,'tick'],[a,'warmPose'],[c,'fitIdentity'],[s.figure,'update'],[a.contacts,'step']]){
    const old=o[k]
    o[k]=function(...x){
     const t=performance.now(),v=old.apply(this,x)
     mtr[k]=(mtr[k]||0)+performance.now()-t;return v
    }
  }
  window.measure=(name)=>{
   const count=game.g.frames-mtr.start,ms=performance.now()-mtr.t
   const model=game.c.model,pool=new Set(),bound=new Set()
   const add=(o,store)=>{if(!o)return;for(const v of Object.values(o))if(ArrayBuffer.isView(v))store.add(v.buffer)}
   for(const p of game.a.poses.values()){add(p,pool);add(p.head,pool);bound.add(p.restPositions.buffer);if(p.restBodyPositions)bound.add(p.restBodyPositions.buffer)}
   const cache=[...pool].filter(x=>!bound.has(x)).reduce((sum,x)=>sum+x.byteLength,0)
   const result={name,canvas:[s.renderer.domElement.width,s.renderer.domElement.height],gpu:c.gpu,count,ms:Math.round(ms),fps:+(1000*count/ms).toFixed(2),timings:Object.fromEntries(Object.entries(mtr).filter(([k])=>k!=='t'&&k!=='start').map(([k,x])=>[k,+(x/count).toFixed(2)])),cacheMB:Math.round(cache/1024**2),poses:game.a.poses.size,heapMB:Math.round(performance.memory.usedJSHeapSize/1024**2),triangles:s.renderer.info.render.triangles,calls:s.renderer.info.render.calls,clothMs:game.a.solver.stats.ms,contactMs:game.a.contacts.stats.ms,contextLost:s.renderer.getContext().isContextLost()}
   window.mtr={t:performance.now(),start:game.g.frames}
   return result
  }
  measure('warmup')
 })
 await page.waitForFunction(()=>game.a.poses.size>=90,null,{timeout:90000})
 await page.evaluate(()=>measure('reset'))
 for(const [w,h] of [[1440,900],[670,415],[1440,900]]){
   await page.setViewportSize({width:w,height:h})
   await page.keyboard.press('r')
   await page.waitForTimeout(1800);await page.evaluate(()=>measure('reset'))
   await page.waitForTimeout(3000);write(await page.evaluate(()=>measure('idle')))
   await page.keyboard.down('Shift');await page.keyboard.down('w');await page.waitForTimeout(1150);await page.evaluate(()=>measure('reset'))
   await page.waitForTimeout(2350);write(await page.evaluate(()=>measure('run')))
   await page.keyboard.up('w');await page.keyboard.up('Shift');await memory()
 }
}finally{clearInterval(timer);stop=true;await b.close()}

