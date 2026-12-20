// NeDO simulation surfaces sampled from the same garment splines as the sewn design.
import {couture} from '../couture.mjs'
import {Vector3,Quaternion,Matrix4} from '../../humanoit/node_modules/three/build/three.module.js'
const tau=Math.PI*2,V=()=>new Vector3(),Q=()=>new Quaternion()
export function cages(name,body,m,frames,doc){
 const surfaces={},noop=()=>{}
 couture({part:noop,mesh:noop,tube:noop,ball:noop,box:noop,capture:(k,fn)=>surfaces[k]=fn})
 const transform=(f,j)=>{
   let i=body.jointNames.indexOf(j)
   if(i<0)throw Error(j)
   const o=V().fromArray(m.joints,i*3),q=Q().fromArray(f.rotations,i*4).multiply(Q().fromArray(m.rotations,i*4).invert()).normalize()
   return new Matrix4().makeRotationFromQuaternion(q).setPosition(V().fromArray(f.joints,3*i).sub(o.applyQuaternion(q)))
 }
 const parts=[]
 function panel(label,N,M,loop,xyz,fixed,physical,l=0){
   const positions=[],indices=[],pins=[],w=loop?N:N+1
   for(let j=0;j<=M;j++)for(let i=0;i<w;i++){
     const k=j*w+i,b=j*w+(i+1)%w
     positions.push(...xyz(i/N,j/M).map(a=>a*.001))
     if(fixed(i,j,N,M))pins.push(k)
     if(j&&(loop||i<N))indices.push(k-w,b-w,k,b-w,b,k)
   }
   const pattern={positions:new Float32Array(positions),indices:new Uint32Array(indices),pins,seams:[],groups:[]}
   const poses=frames.map(f=>{
     const a=transform(f,'spine_03'),b=transform(f,'spine_05'),c=transform(f,'pelvis')
     const under=l?transform(f,l===1?'lowerarm_l':'lowerarm_r'):null
     const upper=l?transform(f,l===1?'upperarm_l':'upperarm_r'):null
     const out=new Float32Array(positions.length),p=V(),t=V(),q=V(),smooth=u=>(u=Math.min(1,Math.max(0,u)))*u*(3-2*u)
     for(let i=0;i<out.length;i+=3){
       p.fromArray(positions,i)
       if(l){
         t.copy(p).applyMatrix4(under).lerp(q.copy(p).applyMatrix4(upper),smooth((p.y-1.06)/.14))
         t.lerp(q.copy(p).applyMatrix4(b),smooth((p.y-1.26)/.114))
       }else{
         t.copy(p).applyMatrix4(c).lerp(q.copy(p).applyMatrix4(a),smooth((p.y-.969)/.15))
         t.lerp(q.copy(p).applyMatrix4(b),smooth((p.y-1.12)/.232))
       }
       t.toArray(out,i)
     }
     return out
   })
   const item={regions:{whole:{physical:{weight:270,bend:66,warp:83,weft:80,shear:69,damping:35,...physical}}}}
   parts.push({label,poses,item,pattern})
 }
 if(name==='shell')panel('shell',38,21,false,(u,t)=>surfaces[u<=.5?'shell-1':'shell1'](u<=.5?u*2:2-2*u,862+538*t),
   (i,j,n,m)=>j>=m-1||j===0&&i%3===0||j>=m-4&&(i===6||i===n-6)||j===1&&(i===0||i===n),{weight:330,bend:78})
 if(name==='sleeves')for(const side of [-1,1])panel('arm'+side,16,19,true,(u,t)=>surfaces['arm'+side](tau*(side===1?u:1-u),935+429*t),
   (i,j,n,m)=>j===m||j===0||j===m-2&&(i===0||i===8),{weight:340,bend:76,damping:33},side)
 if(name==='knit')panel('knit',26,16,true,(u,t)=>surfaces.knit(tau*u,1067+338*t),
   (i,j,n,m)=>j===0||j===m||j===m-2&&(i===6||i===20),{weight:213,bend:44,warp:66,weft:67,damping:27})
 if(!parts.length)throw Error(name)
 return parts
}
