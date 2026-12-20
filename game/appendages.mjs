// The support test consumes the same triangles that will be displayed.
// Local displacements are fed back symmetrically to cloth and appendages.
export function appendages(meshes){
 let worker,parts=[],pending=true,buffer,delta,elapsed=0,last=0
 const stats={state:'等待',steps:0,peak:0,ms:0,count:0}
 function configure(){
   worker?.terminate();worker=null;delta=null
   parts=meshes.filter(m=>m.set.active&&(m.idx!==undefined||m.panel||['top','bottom','coat','dress','belt','ornament'].includes(m.set.slot))&&m.g.index)
   if(!parts.some(m=>m.idx!==undefined)){stats.state='无附加骨架';return}
   let length=0
   const setup=parts.map((m,i)=>{
     m.start=length;length+=m.rest.length
     return {start:m.start,name:m.item.name+'#'+i,rest:m.rest,index:m.g.index.array,garment:m.idx===undefined&&m.set.slot!=='ornament'}
   })
   stats.count=length/3;stats.state='准备中';stats.steps=0
   buffer=new Float32Array(length)
   pending=true;elapsed=0
   const w=worker=new Worker(new URL('contact-worker.mjs',import.meta.url),{type:'module'})
   w.onerror=e=>{stats.state='接触计算异常';console.error(e.message);w.terminate();worker=null}
   w.onmessage=({data})=>{
     if(w!==worker)return
     pending=false
     if(data.ready)return
     buffer=delta??new Float32Array(length)
     delta=data.positions;last=performance.now()
     const {peak,ms,impulses,residualMm}=data
     Object.assign(stats,{state:'实时',steps:stats.steps+1,peak,ms,impulses,residualMm})
   }
   w.postMessage({setup})
 }
 function step(matrix,dt){
   if(!worker)return
   elapsed+=dt
   if(!pending&&elapsed>=1/20){
     for(const m of parts){
       const src=m.attr.array
       if(m.anchor){
         const e=m.layer.group.matrix.elements
         for(let i=0;i<src.length;i+=3)for(let k=0;k<3;k++)
           buffer[m.start+i+k]=e[k]*src[i]+e[k+4]*src[i+1]+e[k+8]*src[i+2]+e[k+12]
       }else buffer.set(src,m.start)
     }
     pending=true
     worker.postMessage({matrix,positions:buffer,dt:Math.min(.25,elapsed)},[buffer.buffer])
     elapsed=0
   }
   if(!delta)return
   // Do not apply stale contact impulses after a stalled tab. Clamp the
   // influence of an old pose on new cloth when a joint reverses direction.
   const fade=Math.min(1,Math.max(0,1.6-(performance.now()-last)/350))
   for(const m of parts){
     if(!m.panel&&m.idx===undefined)continue
     const limit=m.panel?.kind==='knit'?.006:m.panel?.016:.052
     for(let i=0;i<m.p.length;i++){
       const d=delta[m.start+i]
       m.p[i]+=fade*Math.max(-limit,Math.min(limit,d))
     }
   }
 }
 return {stats,configure,step,dispose(){worker?.terminate();worker=null}}
}
