import fs from 'node:fs'
import assert from 'node:assert/strict'
export default async function test(p,log){
 const dir='work/game/',report={cases:[],errors:[]}
 const error=e=>report.errors.push(e.message)
 p.on('pageerror',error)
 const wait=ms=>p.waitForTimeout(ms),key=p.keyboard
 const pic=tag=>p.screenshot({path:dir+tag+'.png',timeout:90000})
 const state=async tag=>{
   const o=await p.evaluate(()=>{
     const {g,a,c,view}=game
     return {action:g.action,frame:g.frames,fps:g.fps,speed:g.speed,x:g.x,y:g.y,z:g.z,vy:g.vy,
       yaw:view.yaw,dist:view.dist,paused:g.paused,physics:{...a.solver.stats},contact:{...a.contacts.stats},gpu:c.gpu,
       face:c.stage.figure.animeFaceActive,items:c.items.length,bones:a.chains.reduce((v,r)=>v+r.bones.length,0),
       body:c.stage.figure.geometry.attributes.position.count,display:a.meshes.filter(m=>m.set.active).reduce((n,m)=>n+m.attr.count,0),
       finite:a.meshes.every(m=>m.p.every(Number.isFinite)),active:a.groups.filter(x=>x.active).map(x=>x.label)}
   })
   report.cases.push({tag,...o})
   log('CASE',tag,o.action,o.frame,o.fps,o.speed.toFixed(2),o.y.toFixed(2),o.physics.ticks,o.physics.count)
   return o
 }
 try{
   await p.waitForFunction(()=>window.game&&game.a.solver.stats.ticks>5,null,{timeout:240000})
   await key.press('r');await p.waitForFunction(()=>game.a.solver.stats.ticks>=32&&game.a.contacts.stats.steps>0,null,{timeout:30000})
   await wait(1200)
   const idle=await state('idle')
   await pic('start')
   await key.down('w');await wait(1350)
   const walk=await state('walk')
   await key.down('Shift');await wait(1600)
   const run=await state('run')
   await pic('sprint')
   await p.evaluate(()=>{
     const old=game.a.tick
     window.jumpStats={}
     game.a.tick=(g,dt)=>{
       old(g,dt)
       if(g.y>(window.jumpStats.y||0)){
         window.jumpStats={y:g.y,action:g.action}
         if(g.y>.73&&!window.airSnapshot)requestAnimationFrame(()=>{window.airSnapshot=game.c.stage.renderer.domElement.toDataURL('image/png')})
       }
     }
   })
   await key.press('Space')
   await p.waitForFunction(()=>game.g.y>.32,null,{timeout:5000})
   const jump=await state('jump')
   await wait(540)
   const data=await p.evaluate(()=>window.airSnapshot)
   if(data)fs.writeFileSync(dir+'jump.png',Buffer.from(data.split(',')[1],'base64'))
   await key.up('Shift');await key.up('w')
   await wait(1750)
   const land=await state('land')
   await p.mouse.move(700,420);await p.mouse.down();await p.mouse.move(885,370,{steps:6});await p.mouse.up();await p.mouse.wheel(0,200);await wait(500)
   const orbit=await state('camera')
   await key.press('r');await key.press('c');await p.waitForFunction(()=>game.a.solver.stats.ticks>=10,null,{timeout:30000})
   await pic('wardrobe')
   for(const name of ['sport','garden','original']){
     await p.locator('[data-style='+name+']').click({timeout:10000})
     if(name!=='sport')await p.waitForFunction(()=>game.a.solver.stats.ticks>8,null,{timeout:30000})
     await wait(750);await state(name);await pic('style-'+name)
   }
   await key.press('c')
   await key.press('Escape');await wait(500)
   const stopped=await state('pause')
   await key.press('Escape');await wait(500)
   const end=await state('resume')
   assert(idle.physics.ticks>0&&idle.physics.peak>0&&idle.bones===71&&idle.items===24)
   assert(walk.speed>1&&walk.z<idle.z-.25&&run.speed>walk.speed+1)
   assert(Math.max(jump.y,await p.evaluate(()=>window.jumpStats.y))>.3&&land.y===0&&land.speed<.05)
   assert(orbit.dist>land.dist&&orbit.yaw!==land.yaw)
   assert(stopped.paused&&!end.paused&&end.physics.ticks>stopped.physics.ticks)
   assert(report.cases.every(o=>o.face&&o.finite&&o.body===idle.body))
   assert(report.cases.find(s=>s.tag==='sport').active.includes('靛青运动短裤'))
   assert(report.cases.find(s=>s.tag==='garden').physics.ticks>0)
   assert(report.cases.every(v=>v.contact.state!=='接触计算异常'))
   assert(report.cases.some(v=>v.contact.steps>0&&Object.values(v.contact.impulses).some(k=>k.a>0&&k.b>0)))
   assert(!report.errors.length)
   report.pass=true
 }finally{
   p.off('pageerror',error)
   await key.up('w');await key.up('Shift')
   fs.writeFileSync(dir+'qa.json',JSON.stringify(report,null,2))
 }
}
