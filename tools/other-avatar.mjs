import fs from 'node:fs'
import assert from 'node:assert/strict'
export default async function test(p,log){
 const initial=await p.evaluate(async()=>{
   const {stateFor,engineFor}=await import('/src/app/runtime.js')
   const {bundle,readProject}=await import('/src/app/storage.js')
   const {createGarment}=await import('/src/clothing/wardrobe.js')
   const e=await engineFor('epic')
   const state=stateFor('asian','epic',e.library)
   state.name='Petite / Garden QA'
   const skirt=createGarment('skirt')
   state.wardrobe.items=state.wardrobe.items.filter(i=>i.type!=='sandShorts')
   state.wardrobe.items.push(skirt)
   const bytes=await bundle(state)
   const read=await readProject(bytes,e.library)
   const file=new File([bytes],'Petite.humanoit')
   window.qaSwitch=()=>game.open(file)
   return {name:read.name,preset:read.preset,layers:read.wardrobe.items.map(i=>i.type),size:file.size}
 })
 log('Petite file',initial)
 await p.evaluate(()=>window.qaSwitch())
 await p.waitForFunction(()=>game.c.s.name==='Petite / Garden QA'&&game.a.solver.stats.ticks>5,null,{timeout:90000})
 await p.keyboard.down('w');await p.waitForTimeout(1100);await p.keyboard.press('Space')
 const airborne=await p.waitForFunction(()=>game.g.y>.2&&({wrist:game.c.model.joints[3*game.c.body.jointNames.indexOf('hand_l')+1],shoulder:game.c.model.joints[3*game.c.body.jointNames.indexOf('upperarm_l')+1],name:game.c.s.name,model:game.c.stage.figure.geometry.attributes.position.count,g:{...game.g},physics:{...game.a.solver.stats},bones:game.a.chains.length,valid:game.a.meshes.every(m=>m.p.every(Number.isFinite))}),null,{timeout:6000})
 const other=await airborne.jsonValue()
 await p.keyboard.up('w')
 await p.waitForTimeout(2000)
 await p.keyboard.press('r')
 await p.waitForTimeout(1200)
 await p.screenshot({path:'work/game/petite.png',timeout:90000})
 log('Petite result',JSON.stringify(other))
 assert(other.shoulder-other.wrist>.18&&other.g.y>.05&&other.g.z<-.3&&other.valid&&other.physics.ticks>0&&other.bones===0)
 fs.writeFileSync('work/game/other.json',JSON.stringify({initial,other,pass:true},null,2))
 await p.setInputFiles('#project','output/Lilia-Contact.humanoit')
 await p.waitForFunction(()=>game.c.s.preset==='anime'&&game.a.solver.stats.ticks>5,null,{timeout:150000})
 log('Returned to Lilia')
}
