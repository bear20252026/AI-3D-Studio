import {createContacts} from './contacts.mjs'
import {shape} from './fitting.mjs'
import {inspector} from './intersections.mjs'
export async function fit(project){
 const {readProject,bundle}=await import('/src/app/storage.js')
 const {fittingPose}=await import('/src/clothing/tailored.js')
 const text=await (await fetch('/src/studio/stage.js')).text()
 const THREE=await import(text.match(/import\s+\*\s+as\s+T\s+from\s+["']([^"']+)["']/)[1])
 const {MeshBVH}=await import('/node_modules/three-mesh-bvh/src/index.js')
 const {Quaternion:Q,Vector3:V,Matrix4:M}=THREE
 const c=humanoit,doc=await readProject(Uint8Array.from(atob(project),x=>x.charCodeAt(0)),c.library)
 await c.setup(doc,{fit:true,tab:'Body'});c.repaint()
 const original=await readProject(Uint8Array.from(atob(project),x=>x.charCodeAt(0)),c.library)
 original.name='霜翎 · Lilia 03'
 const names=new Set(original.wardrobe.items.map(i=>i.name))
 function collect(){
   const list=new Map()
   c.stage.scene.traverse(o=>{
     if(!o.isMesh||!names.has(o.name))return
     const g=o.geometry,p=g.attributes.position.array.slice()
     list.set(o.name,{name:o.name,p,rest:p.slice(),g})
   })
   return list
 }
 const targets=collect(),identity=new M().elements
 for(const [name,{p}] of targets)for(let i=0;i<p.length;i+=3)p.set(shape(name,p[i],p[i+1],p[i+2]),i)
 const solve=createContacts(targets,{clearance:.011})
 const report=solve.step(identity)
 const m=c.model,ref=fittingPose(c.body,m)
 // Contact fit is measured in world coordinates. Convert displacements to
 // each object's own neutral joint space before invoking the original saver.
 for(const item of original.wardrobe.items){
   if(!/Silk|Dusk|Moonstone|Halo/.test(item.name))continue
   const {p,rest}=targets.get(item.name),geom=item.geometry
   const id=c.body.jointNames.indexOf(geom.anchor)
   const q=new Q().fromArray(ref.rotations,id*4).normalize().multiply(new Q().fromArray(m.rotations,id*4).normalize().invert())
   const v=new V(),scale=1000*169/m.stature
   let j=0
   for(const part of geom.parts)for(let i=0;i<part.positions.length;i+=3,j+=3){
     v.set(p[j]-rest[j],p[j+1]-rest[j+1],p[j+2]-rest[j+2]).applyQuaternion(q).multiplyScalar(scale)
     for(let h=0;h<3;h++)part.positions[i+h]=+(part.positions[i+h]+v.getComponent(h)).toFixed(4)
   }
   if(j!==p.length)throw Error('Vertex order '+item.name)
 }
 const data=await bundle(original)
 const reload=await readProject(data,c.library)
 await c.setup(reload,{fit:true,tab:'Body'});c.repaint()
 const loaded=collect(),after=inspector(loaded,THREE,MeshBVH)(true)
 const file=await new Promise(resolve=>{const r=new FileReader();r.onload=()=>resolve(r.result.split(',')[1]);r.readAsDataURL(new Blob([data]))})
 return {file,after,report,layers:loaded.size,slots:Object.keys(c.s.attachments)}
}
