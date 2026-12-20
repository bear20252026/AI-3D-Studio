import assert from 'node:assert/strict'
import fs from 'node:fs'
export default async function test(p,log){
 const data={},wait=ms=>p.waitForTimeout(ms)
 const observe=()=>p.evaluate(()=>{
   const {a,c}=game
   const layer=a.meshes.find(m=>m.item.name==='Knife-pleated skirt')
   const garment=a.groups.find(s=>s.slot==='coat')
   const visible=garment.items.map(i=>c.records.get(i.id).group.visible)
   const stats={...a.solver.stats}
   let max=0,sum=0,n=0,delta=0
   for(let i=0;i<layer.rest.length;i+=3){
     if(layer.rest[i+1]>.805)continue
     const d=1000*Math.hypot(...[0,1,2].map(k=>layer.p[i+k]-beforeHem[i+k]))
     max=Math.max(max,d);sum+=d;n++
   }
   for(let i=0;i<c.model.positions.length;i++)delta=Math.max(delta,Math.abs(c.model.positions[i]-beforeBody[i]))
   return {stats,contact:{...a.contacts.stats},visible,garmentVertices:layer.attr.count,bodyVertices:c.stage.figure.geometry.attributes.position.count,
     bodyMaxChange:delta,samples:n,meanMM:sum/Math.max(n,1),peakMM:max,avatar:c.stage.figure.animeFaceActive}
 })
 const settle=async n=>p.waitForFunction(n=>game.a.solver.stats.ticks>=n,n,{timeout:30000})
 await p.waitForFunction(()=>window.game&&game.a.solver.stats.ticks>5,null,{timeout:240000})
 await p.keyboard.press('r')
 await p.keyboard.press('i')
 const wind=async value=>p.locator('input[type=range]').evaluate((el,v)=>{el.value=v;el.dispatchEvent(new Event('input'))},value)
 await wind(0);await settle(170)
 await p.evaluate(()=>{
   window.beforeHem=game.a.meshes.find(m=>m.item.name==='Knife-pleated skirt').p.slice()
   window.beforeBody=game.c.model.positions.slice()
 })
 data.calm=await observe()
 await settle(data.calm.stats.ticks+50)
 data.still=await observe()
 await wind(7)
 await settle(data.still.stats.ticks+100)
 data.wind=await observe()
 await p.screenshot({path:'work/game/wind.png'})
 await wind(1.8);await p.keyboard.press('i');await p.keyboard.press('c')
 const jacket=p.locator('button.garment').filter({hasText:'冰川飞行夹克'})
 await jacket.click();await settle(32)
 data.remove=await observe()
 await p.screenshot({path:'work/game/no-jacket.png'})
 await jacket.click();await settle(32)
 data.wear=await observe()
 await p.keyboard.press('c')
 await p.keyboard.press('v');await wait(650);await p.screenshot({path:'work/game/rear.png'})
 await p.keyboard.press('v');await wait(650)
 await p.locator('button[data-do=camera]').click()
 await p.locator('button[data-do=face]').click()
 await p.keyboard.press('Escape');await wait(450)
 await p.screenshot({path:'work/game/portrait.png'})
 await p.keyboard.press('r')
 log('Wardrobe and wind',data.wind.peakMM,data.still.peakMM,data.wind.bodyMaxChange,data.remove.stats.count,data.wear.stats.count)
 data.pass=data.wind.peakMM>data.still.peakMM+.05&&data.wind.bodyMaxChange<.00001&&
   !data.remove.visible.some(Boolean)&&data.wear.visible.every(Boolean)&&data.remove.stats.count===1792&&
   data.wear.stats.count===3290&&Object.values(data).every(t=>t.bodyVertices===54412&&t.avatar)
 fs.writeFileSync('work/game/interaction.json',JSON.stringify(data,null,2))
 assert(data.pass)
}
