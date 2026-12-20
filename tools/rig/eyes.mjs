export default async function eyes(page,args,log){
 const data=await page.evaluate(()=>{
   const s=humanoit.stage,entries={}
   s.scene.updateMatrixWorld(true)
   s.scene.traverse(o=>{
     if(!o.isMesh||!o.name.startsWith('Left')||o.parent.name!=='Anime eyes')return
     const a=o.geometry.attributes.position
     const row=entries[o.name]=[]
     for(let i=0;i<a.count;i++){
       const v=o.position.clone().fromBufferAttribute(a,i).applyMatrix4(o.matrixWorld)
       row.push(v.toArray().map(q=>+(1000*q).toFixed(3)))
     }
   })
   return entries
 })
 const fs=await import('node:fs');fs.writeFileSync('work/rig/eyebase.json',JSON.stringify(data))
}
