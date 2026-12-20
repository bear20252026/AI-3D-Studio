// Coordinates in metres, Y up. The Python bridge converts into ThreadFit Z up.
export const clamp=(a,b=0,c=1)=>Math.max(b,Math.min(c,a))
export const smooth=a=>(a=clamp(a))*a*(3-2*a)
export function fitGrid(g,kind){
 // Automatic guide for a roughly tubular garment. Authored grids take precedence.
 const p=g.attributes.position.array,cols=36,rows=15
 let hi=-Infinity,lo=Infinity
 for(let i=1;i<p.length;i+=3){hi=Math.max(hi,p[i]);lo=Math.min(lo,p[i])}
 if(hi-lo<.04)return null
 const xyz=[],bins=new Float32Array(rows*cols),count=new Float32Array(rows*cols)
 for(let i=0;i<p.length;i+=3){
   const x=p[i],z=p[i+2]-.035,y=(p[i+1]-lo)/(hi-lo)
   const u=(Math.round(Math.atan2(x,z)*cols/(2*Math.PI))+cols)%cols,v=Math.round((kind==='skirt'?1-y:y)*(rows-1)),k=v*cols+u
   bins[k]+=Math.hypot(x,z);count[k]++
 }
 for(let j=0;j<rows;j++)for(let i=0;i<cols;i++){
   let sum=0,weight=0
   for(let d=-2;d<=2;d++)for(let v=-1;v<=1;v++){
     const k=(j+v)*cols+(i+d+cols)%cols
     if(!count[k])continue
     const w=1/(1+d*d+v*v)
     sum+=w*bins[k]/count[k];weight+=w
   }
   const r=clamp(sum/(weight||1)||.14,.035,1),a=i*2*Math.PI/cols,t=j/(rows-1)
   xyz.push(Math.sin(a)*r,lo+(hi-lo)*(kind==='skirt'?1-t:t),Math.cos(a)*r+.035)
 }
 return {rows,cols,xyz}
}
export function attach(rest,base){
 const slots=4,ids=new Uint16Array(rest.length/3*slots),w=new Float32Array(ids.length),ds=new Float64Array(slots)
 for(let i=0,t=0;i<rest.length;i+=3,t+=slots){
   ds.fill(Infinity)
   for(let j=0;j<base.length;j+=3){
     const x=rest[i]-base[j],y=rest[i+1]-base[j+1],z=rest[i+2]-base[j+2],d=x*x+y*y+z*z
     if(d>=ds[3])continue
     let b=3
     while(b&&ds[b-1]>d){ds[b]=ds[b-1];ids[t+b]=ids[t+b-1];b--}
     ds[b]=d;ids[t+b]=j/3
   }
   let sum=0
   for(let b=0;b<slots;b++){w[t+b]=1/((ds[b]+.00002)**1.4);sum+=w[t+b]}
   for(let b=0;b<slots;b++)w[t+b]/=sum
 }
 return {slots,ids,w}
}
export function makePanel(spec,label,kind){
 const rest=new Float32Array(spec.xyz)
 return {...spec,label,kind,rest,pose:rest.slice(),delta:new Float32Array(rest.length)}
}
export function fabric(panels){
 const stats={state:'连接中',ticks:0,ms:0,peak:0,steps:0,count:0}
 let socket=null,busy=true,elapsed=0,active=[],token=0,wait=0
 function connect(visible){
   token++;const now=token
   socket?.close()
   active=panels.filter(p=>visible.has(p.label))
   busy=true;elapsed=0
   for(const p of panels)p.delta.fill(0)
   stats.count=active.reduce((a,p)=>a+p.rest.length/3,0)
   stats.state=active.length?'连接中':'未穿模拟衣物'
   stats.ticks=stats.peak=0
   if(!active.length)return
   const ws=socket=new WebSocket('ws://'+location.host+'/fabric')
   ws.binaryType='arraybuffer'
   ws.onopen=()=>ws.send(JSON.stringify(active.map(({rows,cols,xyz,kind})=>({rows,cols,xyz,kind}))))
   ws.onclose=()=>{if(now===token){busy=true;stats.state='连接中断 · 点击重连'}}
   ws.onmessage=e=>{
     if(now!==token)return
     busy=false;wait=0
     if(e.data.byteLength===2){stats.state='已连接';return}
     const a=new Float32Array(e.data)
     if(a.length!==3+3*stats.count||!a.every(Number.isFinite)){ws.close();return}
     stats.ticks=a[0];stats.ms=a[1];stats.steps=a[2];stats.state='实时'
     let off=3,peak=0
     for(const p of active){
       const gain=1-Math.exp(-Math.max(1,a[2])*.36)
       for(let i=0;i<p.delta.length;i++){
         const d=a[off++]
         p.delta[i]+=gain*(d-p.delta[i])
         peak=Math.max(peak,Math.abs(d))
       }
     }
     stats.peak=peak
   }
 }
 function frame(g,dt,caps){
   elapsed=Math.min(.20,elapsed+dt)
   if(busy){if(socket?.readyState===1&&(wait+=dt)>12)socket.close();return}
   if(elapsed<1/60)return
   const a=new Float32Array(9+caps.length+stats.count*3)
   a.set([elapsed,g.wind*(.63+.37*Math.sin(g.time*1.7)),g.wind*.25*Math.cos(g.time),g.vx,g.vy,g.vz,g.heading,g.turn,caps.length/8])
   a.set(caps,9)
   let offset=9+caps.length
   for(const p of active){a.set(p.pose,offset);offset+=p.pose.length}
   socket.send(a);busy=true;elapsed=0
 }
 return {frame,connect,stats,close(){token++;socket?.close()}}
}
