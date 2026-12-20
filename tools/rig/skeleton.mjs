// Humanoit lock solver + native game-rig compression. Extra anatomy uses
// local damped rotations in the same metre and quaternion convention.
import fs from 'node:fs'
import {Vector3 as V,Quaternion as Q,Euler} from '../../humanoit/node_modules/three/build/three.module.js'
import {buildFrames} from '../../humanoit/src/hair-studio/locks/frames.js'
import {createLockSolver,smoothLockSeam} from '../../humanoit/src/hair-studio/locks/motion.js'
import {gameRig,clipFor} from '../../humanoit/src/hair-studio/locks/game-rig.js'
import {scalpOrigin} from '../../humanoit/src/hair-studio/scalp-field.js'
import {cue} from './move.mjs'
const {PI,sin,cos,max,min,abs,round}=Math,TAU=2*PI,fps=30,count=150
const guides=JSON.parse(fs.readFileSync('work/rig/guides.json'))
const vec=p=>new V(...p).multiplyScalar(.001),orig=new V(...scalpOrigin)
const n=guides.length,ids=Array.from({length:n},(_,i)=>i),groups=ids.map(i=>[i])
const out=new Float32Array(n*72),holds=[],zones=new Uint8Array(n),labels=[]
for(const [i,{name,path}] of guides.entries()){
 const points=path.map(vec),dist=[0]
 for(let j=1;j<points.length;j++)dist.push(dist.at(-1)+points[j].distanceTo(points[j-1]))
 const len=dist.at(-1)
 if(!len)throw Error(name)
 for(let k=0;k<24;k++){
   const d=len*k/23,j=Math.max(1,dist.findIndex(t=>t>=d-1e-8))
   points[j-1].clone().lerp(points[j],(d-dist[j-1])/(dist[j]-dist[j-1]||1)).toArray(out,i*72+3*k)
 }
 holds.push(name.includes('Crown')?.7:name.includes('Fringe')?.52:len>.55?.22:.36)
 labels.push(name)
}
const clusters={groups,representatives:ids}
const frames=buildFrames({out,ids,holds,zones,cut:'waves'},clusters)
const rig={frames,parent:ids,parentCount:n}
const solver=createLockSolver(rig,{wind:0,stiffness:39,damping:24,friction:94})
const samples=[]
// Warm up three cycles. Apply a periodic breeze, head acceleration and turn.
for(let i=-900;i<300;i++){
 const t=i/60,u=TAU*t/5,{turn,weight,air}=cue(t)
 const damp=5.7*sin(2*u-.4)+2.9*cos(3*u+1.1)
 solver.step(t,0,[damp+.55*weight,-.7+.2*air,1.1+2.15*sin(2*u+.44)],{x:1.4*air,y:3.1*turn,z:.85*weight})
 if(i>=0&&i%2===0)samples.push({motion:solver.delta.slice()})
}
smoothLockSeam(samples)
const clip=clipFor(n,{motion:samples.map(s=>s.motion),fps,loop:true,clipName:'Lilia / breeze'})
const hair=gameRig({clusters,rig},clip,true,{portrait:true})
const skin=hair.bind({lockIds:Uint16Array.from({length:n*24},(_,i)=>Math.floor(i/24)),stations:Uint8Array.from({length:n*24},(_,i)=>i%24)})
const tidy=x=>+x.toFixed(7)
const locks={anchor:'head',labels,guide:Array.from(out,tidy),indices:Array.from(skin.joints),weights:Array.from(skin.weights),
 bones:hair.bones.map((b,i)=>({name:i?'Silk_'+i:'HairAnchor',parent:b.parent,at:b.rest.clone().add(orig).toArray().map(tidy),
   ...(i?{rot:Array.from(b.rotations.slice(0,4*count),tidy),pos:Array.from(b.translations.slice(0,3*count),tidy)}:{})}))}
const bind=(p,i,kind)=>({at:p.map(x=>x/1000),parent:i-1,name:kind+'_'+String(i).padStart(2,'0'),rot:[]})
function chain(anchor,kind,line,drive,freq,ratio){
 const bones=line.map((p,i)=>bind(p,i,kind))
 const states=bones.map(()=>({v:new V(),a:new V()})),angles=new Euler(0,0,0,'ZXY')
 // Stable semi-implicit oscillator, 120 Hz. A distal joint responds
 // to its parent's velocity as well as the local muscle target.
 const dt=1/120
 for(let k=-1800;k<600;k++){
   const phase=TAU*k/600
   for(let i=0;i<bones.length;i++){
     const {a,v}=states[i],w=TAU*freq(i),target=new V(...drive(phase,i)).multiplyScalar(PI/180)
     if(i)target.addScaledVector(states[i-1].v,-.046)
     v.addScaledVector(target.sub(a),w*w*dt).multiplyScalar(1/(1+2*ratio*w*dt))
     a.addScaledVector(v,dt)
     if(k>=0&&k%4===0)bones[i].rot.push(...new Q().setFromEuler(angles.set(a.x,a.y,a.z,'ZXY')).toArray().map(tidy))
   }
 }
 return {anchor,bones}
}
const tail=chain('pelvis','Tail',[[0,923,-80],[13,845,-177],[52,735,-245],[133,647,-318],[238,589,-378],[361,574,-433],[444,608,-481],[476,673,-526],[465,734,-562],[430,774,-600],[403,781,-628],[373,772,-655]],
 (u,i)=>[i===0?3.75*sin(u+.3):1.3*cos(2*u-.47*i),i===0?6.9*sin(u-.65):1.75*sin(u-.58*i),i===0?1.2*cos(u):(.62+.24*i)*sin(2*u-.46*i+.33)],i=>1.37-.058*i,.68)
// The wrist fans out into three separate articulated fingers. The skin
// is continuous across their webs, with a shared origin at the hook.
const wings=[-1,1].map(sign=>{
 const name='Wing_'+(sign>0?'L':'R')
 const mirror=line=>line.map(([x,y,z])=>[sign*x,y,z])
 const wing=chain('spine_03',name,mirror([[44,1321,-82],[151,1334,-102],[216,1368,-115],[261,1491,-165]]),
  (u,i)=>{const p=3*u-.31*i+.035*sign,f=sin(p)+.19*sin(2*p-.5)+.11*cos(u)
   return [(i>2?.84:1.65)*sin(p+.5),sign*((i?3.2:14)*f+(i?0:4)),sign*(i?.88:5.6)*cos(p-.35)]},i=>2.3-.2*i,.59)
 const fingers=[[[252,1453,-169],[223,1360,-155],[204,1260,-140]],[[271,1462,-172],[307,1376,-190],[321,1266,-183]],[[302,1459,-188],[392,1378,-233],[456,1258,-245]]]
 for(const [j,line] of fingers.entries()){
    const finger=chain(wing.anchor,name+'_Ray'+(j+1),mirror(line),
     (u,i)=>{
        const p=3*u-.89-.36*i-.25*j+.04*sign
        const fold=.5-.5*cos(u-.63)
        return [1.8*sin(p-.54)+2.5*fold,sign*(1.9*sin(p)+1.1*fold),sign*(1.2*cos(p)+(1-j)*fold*(i?4.1:8.8))]
     },i=>2.15-i*.22,.62)
    const base=wing.bones.length
    for(const b of finger.bones)wing.bones.push({...b,parent:b.parent<0?3:base+b.parent})
 }
 return wing
})
const anim={fps,count,seconds:5,locks,tail,wings,origin:'Humanoit editor metres, Y up. Local quaternion XYZW. Relative to fitted joint delta.'}
const arr=JSON.stringify(anim)
if(arr.includes('null'))throw Error('Invalid bone')
fs.writeFileSync('output/Motion/bones.json',arr)
console.log({n,chains:(locks.bones.length-1)/4,hair:locks.bones.length-1,tail:tail.bones.length,wings:wings.map(w=>w.bones.length),motionMm:1000*Math.max(...samples.map(s=>s.motion.reduce((a,v,k)=>k%4===3?a:Math.max(a,abs(v)),0))),bytes:arr.length})


