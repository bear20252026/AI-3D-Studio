import fs from 'node:fs'
import assert from 'node:assert/strict'
import {execFileSync} from 'node:child_process'
import * as T from '../../humanoit/node_modules/three/build/three.module.js'
import {MeshBVH} from '../../humanoit/node_modules/three-mesh-bvh/src/index.js'
import {createContacts,partition} from './contacts.mjs'
import {inspector} from './intersections.mjs'
const out='output/Contact/',tmp='work/contact/',frames=36
const src=JSON.parse(fs.readFileSync(tmp+'final.json'))
const bytes=a=>new Uint8Array(Buffer.from(a,'base64')).buffer
const targets=new Map(src.meshes.map(({name,rest,index})=>[name,{name,rest:new Float32Array(bytes(rest)),p:new Float32Array(bytes(rest)),index:new Uint32Array(bytes(index))}]))
const list=[],b=arr=>Buffer.from(arr.buffer,arr.byteOffset,arr.byteLength)
let n=0,m=0
for(const [name,a] of targets){
 const layer=partition(name,a.rest,a.index)
 if(!layer)continue
 list.push({...a,layer,start:n,tris:a.index.map(i=>i+n)})
 n+=layer.length;m+=a.index.length
}
const fd=fs.openSync(tmp+'batch.input','w')
const write=a=>fs.writeSync(fd,b(a))
const header=[Int32Array.of(n,m,frames),...list.map(o=>o.layer),...list.map(o=>o.tris)]
header.forEach(write)
fs.writeFileSync(out+'native/topology.bin',Buffer.concat(header.slice(1).map(b)))
fs.writeFileSync(out+'native/topology.json',JSON.stringify({n,m,layout:'uint8 stratum[n], then little endian uint32 triangleIndices[m]. Indices address the combined vertex buffer.',meshes:list.map(a=>({name:a.name,first:a.start,count:a.layer.length}))},null,2))
const check=inspector(targets,T,MeshBVH),js=createContacts(targets)
const v=new T.Vector3(),matrix=new T.Matrix4()
const raw=fs.openSync(tmp+'batch.reference','w')
let beforeCount=0,afterJS=0
const poses=[]
for(let k=0;k<frames;k++){
 // A second clip-free test. Inject independently moving parts and root
 // transforms directly, including hand-off at discontinuous yaw values.
 const u=k*.43,root=new T.Matrix4().makeRotationFromEuler(new T.Euler(.41*Math.sin(u*.55),u*.72,.17*Math.cos(u))).setPosition(Math.sin(u)*.62,.25*Math.cos(u),.3*u)
 const inverse=Float32Array.from(root.clone().invert().elements),dt=[1/24,1/45,1/90][k%3]
 write(inverse);write(Float32Array.of(dt))
 for(const {name,p,rest} of list){
   const shift=name.includes('Wing')?.052*Math.cos(u):name.includes('Tail')?.061*Math.sin(u):name.includes('Silk')?.047*Math.sin(2*u):0
   const side=name.includes('Wing')?.04*Math.sin(u):name.includes('Tail')?.095*Math.sin(u):0
   matrix.makeTranslation(side,0,shift).premultiply(root)
   for(let i=0;i<p.length;i+=3)v.fromArray(rest,i).applyMatrix4(matrix).toArray(p,i)
   write(p)
 }
 const before=check()
 beforeCount+=before.total
 js.step(inverse,dt)
 const after=check()
 afterJS+=after.total
 for(const {p} of list)fs.writeSync(raw,b(p))
 poses.push({k,dt,before:before.total,js:after.total})
}
fs.closeSync(raw);fs.closeSync(fd)
execFileSync(out+'native/bench.exe',[tmp+'batch.input',tmp+'batch.result',out+'native/benchmark.json'],{windowsHide:true})
const a=fs.openSync(tmp+'batch.reference','r'),c=fs.openSync(tmp+'batch.result','r')
let afterCPP=0,peak=0,sum=0
for(const row of poses){
  for(const {p} of list){
    const ref=new Float32Array(p.length)
    assert.equal(fs.readSync(a,b(ref)),ref.byteLength)
    assert.equal(fs.readSync(c,b(p)),p.byteLength)
    for(let j=0;j<p.length;j++){
       const d=Math.abs(ref[j]-p[j])
       peak=Math.max(d,peak);sum+=d*d
    }
  }
  row.cpp=check().total
  afterCPP+=row.cpp
}
fs.closeSync(a);fs.closeSync(c)
const stats={beforeCount,afterJS,afterCPP,peakComponentMm:peak*1000,rmsComponentMm:Math.sqrt(sum/(3*n*frames))*1000,...JSON.parse(fs.readFileSync(out+'native/benchmark.json'))}
console.log(stats)
fs.writeFileSync(out+'native/regression.json',JSON.stringify({stats,poses},null,2))
assert.equal(afterCPP+afterJS,0);assert(Number.isFinite(peak))

