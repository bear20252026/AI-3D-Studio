// Dedicated worker for the original Lilia contact solver. One in-flight
// pose at a time, no frame index, and no five-second animation dependency.
import {createContacts,partition} from './solver.mjs'
let solver,parts
self.onmessage=({data})=>{
 if(data.setup){
   parts=data.setup.map(m=>({...m,p:new Float32Array(m.rest.length)}))
   const groups=new Map(parts.map(m=>[m.name,m]))
   solver=createContacts(groups,{partitioner:(name,rest,t)=>groups.get(name).garment?new Uint8Array(rest.length/3).fill(1):partition(name,rest,t)})
   self.postMessage({ready:true});return
 }
 const {positions,matrix,dt}=data,t=performance.now()
 for(const m of parts)m.p.set(positions.subarray(m.start,m.start+m.p.length))
 const {impulses,residualMm}=solver.step(matrix,dt)
 let peak=0
 for(const m of parts){
   for(let i=0;i<m.p.length;i++){
     const k=i+m.start,d=m.p[i]-positions[k]
     peak=Math.max(peak,Math.abs(d));positions[k]=d
   }
 }
 if(!Number.isFinite(peak))throw Error('Contact solver produced a non-finite result')
 self.postMessage({positions,ms:performance.now()-t,peak,impulses,residualMm},[positions.buffer])
}
