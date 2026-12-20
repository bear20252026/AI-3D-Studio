import fs from 'node:fs'
import inspect from './inspect.mjs'
import {fileURLToPath} from 'node:url'
const root=fileURLToPath(new URL('../../',import.meta.url))
export default async function source(page,args,log){
 await inspect(page,[args[0]??'Lilia-Motion'],log)
 const objects=await page.evaluate(()=>{
   const c=humanoit,items=c.s.wardrobe.items.map(i=>i.name),meshes=[]
   function enc(a){
     const bytes=new Uint8Array(a.buffer,a.byteOffset,a.byteLength)
     let s=''
     for(let i=0;i<bytes.length;i+=16384)s+=String.fromCharCode(...bytes.subarray(i,i+16384))
     return btoa(s)
   }
   c.stage.scene.traverse(o=>{
     if(o.isMesh&&items.includes(o.name)){
       const g=o.geometry
       meshes.push({name:o.name,rest:enc(g.attributes.position.array),index:enc(Uint32Array.from(g.index.array))})
     }
   })
   return {meshes,names:c.body.jointNames,joints:Array.from(c.model.joints),rotations:Array.from(c.model.rotations)}
 })
 if(objects.meshes.length!==24)throw Error('Invalid wardrobe')
 fs.writeFileSync(root+(args[0]?'work/contact/final.json':'work/contact/source.json'),JSON.stringify(objects))
 log('source',objects.meshes.length)
}
