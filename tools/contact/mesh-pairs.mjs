// Test all six combinations on the actual, complete meshes. Move one member
// through the other on purpose. These are diagnostic placements, not poses.
import fs from 'node:fs'
import assert from 'node:assert/strict'
import {execFileSync} from 'node:child_process'
import * as T from '../../humanoit/node_modules/three/build/three.module.js'
import {MeshBVH} from '../../humanoit/node_modules/three-mesh-bvh/src/index.js'
import {createContacts,partition} from './contacts.mjs'
import {inspector} from './intersections.mjs'
const tmp='work/contact/',out='output/Contact/native/'
const source=JSON.parse(fs.readFileSync(tmp+'final.json'))
const bytes=p=>new Uint8Array(Buffer.from(p,'base64')).buffer
const defs=['Silk · Waterfall','Dusk · Wing L','Moonstone · Tail','Bomber  /  Glacier shell L']
const load=i=>{
 const {rest,index,name}=source.meshes.find(m=>m.name===defs[i])
 const r=new Float32Array(bytes(rest)),t=new Uint32Array(bytes(index))
 return {name,rest:r,p:r.slice(),index:t,layer:partition(name,r,t)}
}
const report=[],count=8,raw=a=>Buffer.from(a.buffer,a.byteOffset,a.byteLength)
const vec=new T.Vector3()
for(const [one,two,dx,dy,dz] of [
 [0,1,0,0,80], [0,2,0,-90,140], [0,3,0,0,180],
 [2,1,105,400,-80], [1,3,0,0,110], [2,3,0,0,130]
]){
 const a=load(one),b=load(two),parts=[a,b],targets=new Map(parts.map(o=>[o.name,o]))
 const check=inspector(targets,T,MeshBVH),js=createContacts(targets)
 const n=a.layer.length+b.layer.length,m=a.index.length+b.index.length
 const chunks=[Int32Array.of(n,m,count),a.layer,b.layer,a.index,b.index.map(i=>i+a.layer.length)]
 const rows=[]
 function directions(base,axis){
   const values=parts.map(({p,layer},j)=>{
     let peak=0
     for(let i=0;i<p.length;i+=3){
       const d=(p[i]-base[j][i])*axis.x+(p[i+1]-base[j][i+1])*axis.y+(p[i+2]-base[j][i+2])*axis.z
       if(Math.abs(d)>Math.abs(peak))peak=d
     }
     return peak*1000
   })
   assert(values[0]*values[1]<0 && Math.min(...values.map(Math.abs))>.01,'Both meshes must respond')
   return values.map(x=>+x.toFixed(4))
 }
 const frames=[]
 for(let k=0;k<count;k++){
   const matrix=new T.Matrix4().makeRotationFromEuler(new T.Euler(.1*k,.81*k,-.12*k)).setPosition(.3*k,1-.19*k,-.275*k)
   const inv=Float32Array.from(matrix.clone().invert().elements),dt=[1/24,1/60,1/90][k%3]
   const axis=new T.Vector3(0,0,1).transformDirection(matrix)
   const base=parts.map(({p,rest},j)=>{
     const push=new T.Vector3(dx,dy,dz).multiplyScalar(j?0:.001*(1+.08*Math.sin(k)))
     for(let i=0;i<p.length;i+=3)vec.fromArray(rest,i).add(push).applyMatrix4(matrix).toArray(p,i)
     return p.slice()
   })
   frames.push({base,axis})
   chunks.push(inv,Float32Array.of(dt),...base)
   const before=check().total
   assert(before>0,'Expected intersecting input '+one+'/'+two+' at '+k)
   js.step(inv,dt)
   const afterJS=check().total
   assert.equal(afterJS,0)
   rows.push({k,before,afterJS,jsPeakMm:directions(base,axis)})
 }
 fs.writeFileSync(tmp+'pair.input',Buffer.concat(chunks.map(raw)))
 execFileSync(out+'bench.exe',[tmp+'pair.input',tmp+'pair.result',tmp+'pair.time.json'],{windowsHide:true})
 const data=fs.readFileSync(tmp+'pair.result')
 let offset=0
 for(const row of rows){
   for(const {p} of parts){
     assert.equal(data.copy(raw(p),0,offset,offset+p.byteLength),p.byteLength)
     offset+=p.byteLength
   }
   const {base,axis}=frames[row.k]
   row.afterCPP=check().total
   row.cppPeakMm=directions(base,axis)
   assert.equal(row.afterCPP,0)
 }
 assert.equal(offset,data.length)
 const rec={meshes:[a.name,b.name],offsetMm:[dx,dy,dz],before:rows.reduce((s,x)=>s+x.before,0),afterJS:0,afterCPP:0,rows}
 report.push(rec)
 console.log(rec.meshes,rec.before,rows[0].cppPeakMm)
}
fs.writeFileSync(out+'mesh-pairs.json',JSON.stringify(report,null,2))
