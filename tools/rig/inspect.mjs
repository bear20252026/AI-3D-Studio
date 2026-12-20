import fs from 'node:fs'
import {fileURLToPath} from 'node:url'
const root=fileURLToPath(new URL('../../',import.meta.url))
export default async function inspect(page,[name,...views],log){
 const bytes=fs.readFileSync(root+'output/'+name+'.humanoit').toString('base64')
 const data=await page.evaluate(async data=>{
   const {readProject}=await import('/src/app/storage.js')
   const c=window.humanoit,doc=await readProject(Uint8Array.from(atob(data),x=>x.charCodeAt(0)),c.library)
   await c.setup(doc,{fit:true,tab:'Body'})
   c.repaint()
   const meshes=[]
   c.stage.scene.traverse(o=>{if(o.isMesh&&o.visible&&o.geometry.attributes.position)meshes.push([o.name,o.geometry.attributes.position.count,o.parent?.name])})
   const g=c.s.wardrobe.items.find(i=>i.type==='skirt')
   return {meshes:meshes.filter(v=>v[0]),active:c.stage.figure.animeFaceActive,drape:g?.drape?.key,items:c.s.wardrobe.items.length}
 },bytes)
 log('assembled',name,JSON.stringify(data).slice(0,2900))
 for(const view of views){
   const pic=await page.evaluate(view=>{
    const [angle,y,h]=({hero:[15,.87,2.105],front:[0,.87,2.08],face:[1,1.555,.565],profile:[64,1.555,.59],right:[90,.87,2.16],back:[180,.87,2.11],skirt:[11,.929,.743]})[view]
    const s=humanoit.stage,cam=s.camera,d=h/(2*Math.tan(cam.fov*Math.PI/360)),a=angle*Math.PI/180
    s.orbit.target.set(0,y,.02);cam.position.set(Math.sin(a)*d,y,Math.cos(a)*d+.02)
    cam.lookAt(s.orbit.target);s.orbit.update();s.render({studioOnly:true})
    return s.renderer.domElement.toDataURL('image/png').split(',')[1]
   },view)
   fs.writeFileSync(root+'work/rig/'+name+'-'+view+'.png',Buffer.from(pic,'base64'))
 }
}
