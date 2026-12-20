// Sample actual uncorrected, animated Humanoit display meshes. Use the DLL
// on a continuous sequence and audit its output with a separate BVH.
import fs from 'node:fs'
import {fileURLToPath} from 'node:url'
import * as T from '../../humanoit/node_modules/three/build/three.module.js'
import {MeshBVH} from '../../humanoit/node_modules/three-mesh-bvh/src/index.js'
import {execFileSync} from 'node:child_process'
import assert from 'node:assert/strict'
import {inspector} from './intersections.mjs'
const root=fileURLToPath(new URL('../../',import.meta.url))
const lib=root+'output/Contact/native/',tmp=root+'work/contact/'
export async function auditClip(page,dir,log){
 const read=p=>JSON.parse(fs.readFileSync(p))
 const {n,m,meshes}=read(lib+'topology.json'),data=fs.readFileSync(lib+'topology.bin')
 const {fps,frames}=read(dir+'poses.json'),count=frames.length
 assert(count>=2&&count<=2000,'Use 2 to 2000 frames for the DLL audit')
 assert.equal(data.length,n+4*m)
 const inputs=tmp+'clip.input',outputs=tmp+'clip.result'
 const f=fs.openSync(inputs,'w')
 const header=Buffer.alloc(12)
 ;[n,m,count].forEach((v,i)=>header.writeInt32LE(v,i*4))
 fs.writeSync(f,header);fs.writeSync(f,data)
 const records=[]
 try{
   const indices=await page.evaluate(meshes=>window.configureCapture(meshes),meshes)
   const actual=Buffer.from(indices,'base64')
   assert(actual.equals(data.subarray(n)),'Triangle order mismatch. Rebuild topology with source and native-test.')
   for(let k=0;k<count;k++){
     const {packet,before,after}=await page.evaluate(k=>{
       const row=window.perform(k,20,.865,2.23,0,true,false)
       return {packet:window.readCapture(),before:row.raw.total,after:row.after.total}
     },k)
     const buf=Buffer.from(packet,'base64')
     assert.equal(buf.length,4*(17+n*3))
     assert.equal(after,0)
     fs.writeSync(f,buf)
     records.push({k,before,afterJS:after})
     if(k%15===0)log('GPU capture',k,before,after)
   }
 }finally{fs.closeSync(f)}
 execFileSync(lib+'bench.exe',[inputs,outputs,tmp+'clip.timings.json'],{windowsHide:true})
 return inspectBuffers(dir,tmp,records,log)
}
export function inspectBuffers(dir,staging,records,log=console.log){
 const read=p=>JSON.parse(fs.readFileSync(p))
 const {n,m,meshes}=read(lib+'topology.json'),data=fs.readFileSync(lib+'topology.bin')
 const {fps,frames}=read(dir+'poses.json'),count=frames.length
 const inputs=staging+'clip.input',outputs=staging+'clip.result'
 const list=new Map(),view=new DataView(data.buffer,data.byteOffset,data.byteLength)
 // The topology is stored in whole mesh order, each triangle references
 // exactly one of the slices. Check the order against the browser above.
 let j=0
 for(const {name,count,first} of meshes){
   const local=[]
   while(j<m){
     const i=view.getUint32(n+j*4,true)
     if(i<first||i>=first+count)break
     local.push(i-first);j++
   }
   assert(local.length&&local.length%3===0)
   list.set(name,{p:new Float32Array(count*3),index:Uint32Array.from(local)})
 }
 assert.equal(j,m)
 const r=fs.openSync(outputs,'r'),inp=fs.openSync(inputs,'r')
 // A BVH built on zero-filled coordinates has no useful split planes.
 // Set the first live pose BEFORE constructing the spatial index.
 let check=null
 try{
   const bytes=12*n
   assert.equal(fs.statSync(outputs).size,bytes*count)
   for(const row of records){
     let start=12+data.length+row.k*(bytes+68)+68
     for(const a of list.values()){
       const b=Buffer.from(a.p.buffer)
       assert.equal(fs.readSync(inp,b,0,b.length,start),b.length)
       start+=b.length
     }
     check??=inspector(list,T,MeshBVH)
     assert.equal(check().total,row.before,'Input BVH mismatch')
     for(const a of list.values()){
       const b=Buffer.from(a.p.buffer)
       assert.equal(fs.readSync(r,b),b.length)
       assert(a.p.every(Number.isFinite))
     }
     row.afterCPP=check().total
     assert.equal(row.afterCPP,0,'DLL intersection at '+row.k)
   }
 }finally{fs.closeSync(r);fs.closeSync(inp)}
 const totals=Object.fromEntries(['before','afterJS','afterCPP'].map(k=>[k,records.reduce((s,q)=>s+q[k],0)]))
 const result={...read(staging+'clip.timings.json'),fps,...totals}
 log('DLL full mesh animation audit',result)
 fs.writeFileSync(dir+'native-clip.json',JSON.stringify({result,records},null,2))
 for(const file of [inputs,outputs])fs.unlinkSync(file)
}
