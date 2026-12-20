export default async function map(page,args,log){log(JSON.stringify(await page.evaluate(()=>{
 const s=humanoit.stage,arr=[]
 s.scene.updateMatrixWorld(true)
 s.scene.traverse(o=>{if(o.name.includes('Corner lashes')&&o.isMesh||o.name==='Left eye'&&o.parent.name==='Anime eyes'){
   const a=o.geometry.attributes.position,pts=[]
   for(let i=0;i<a.count;i+=o.name.startsWith('Left')?104:96){
     const v=o.position.clone().fromBufferAttribute(a,i).applyMatrix4(o.matrixWorld)
     pts.push(v.toArray().map(v=>+(1000*v).toFixed(2)))
   }
   arr.push([o.name,pts.slice(0,12)])
 }})
 return arr
})))}
