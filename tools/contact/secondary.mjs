// Humanoit lock solver + native game-rig compression. Extra anatomy uses
// local damped rotations in the same metre and quaternion convention.
import fs from 'node:fs'
import {Vector3 as V,Quaternion as Q,Euler} from '../../humanoit/node_modules/three/build/three.module.js'
import {buildFrames} from '../../humanoit/src/hair-studio/locks/frames.js'
import {createLockSolver} from '../../humanoit/src/hair-studio/locks/motion.js'
import {gameRig,clipFor} from '../../humanoit/src/hair-studio/locks/game-rig.js'
import {scalpOrigin} from '../../humanoit/src/hair-studio/scalp-field.js'

const {PI,sin,cos,max,min,abs,round}=Math,TAU=2*PI
const folder=process.env.LILIA_OUT??'output/Contact/'
const {fps,frames:poses}=JSON.parse(fs.readFileSync(folder+'poses.json')),count=poses.length
const layout=JSON.parse(fs.readFileSync('tools/contact/layout.json'))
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
const motion=[],radians=PI/180
const clamp=(x,b)=>min(b,max(-b,x))
function speed(i,n,k){
 const pos=i=>poses[max(0,i)]?.angles?.[n]?.[k]??0
 return clamp((pos(i)-pos(i-1))*fps*radians,6)
}
let last=-1
for(let i=0;i<count;i++){
 const frame=poses[i],key=round(frame.t*60)
 for(let j=last+1;j<=key;j++){
   const turn=speed(i,'head',0)+speed(i,'neck_01',0)+speed(i,'neck_02',0)
   const lean=speed(i,'spine_03',2)*5,tilt=speed(i,'neck_02',1)*3
   solver.step(j/60,0,[clamp(-1.8*turn+tilt,7),-.42,clamp(-1.4*lean,5)],{x:lean,y:turn,z:tilt})
 }
 motion.push(solver.delta.slice())
 last=key
}
const clip=clipFor(n,{motion,fps,loop:false,clipName:'Humanoit / input'})
const hair=gameRig({clusters,rig},clip,true,{portrait:true})
const skin=hair.bind({lockIds:Uint16Array.from({length:n*24},(_,i)=>Math.floor(i/24)),stations:Uint8Array.from({length:n*24},(_,i)=>i%24)})
const tidy=x=>+x.toFixed(7)
const locks={anchor:'head',labels,guide:Array.from(out,tidy),indices:Array.from(skin.joints),weights:Array.from(skin.weights),
 bones:hair.bones.map((b,i)=>({name:i?'Silk_'+i:'HairAnchor',parent:b.parent,at:b.rest.clone().add(orig).toArray().map(tidy),
   ...(i?{rot:Array.from(b.rotations.slice(0,4*count),tidy),pos:Array.from(b.translations.slice(0,3*count),tidy)}:{})}))}
// Integrate arbitrary-duration control inputs on each branch, parent first.
function solve({anchor,bones},wing=0){
 const states=bones.map(()=>({v:new V(),x:new V()}))
 for(const b of bones)b.rot=[]
 for(let k=0;k<count;k++){
   const {flap,tail,t}=poses[k],steps=Math.max(1,Math.ceil(120/fps)),dt=1/(fps*steps)
   const yaw=5*speed(k,'spine_02',0),pitch=5*speed(k,'spine_03',2)
   for(let sub=0;sub<steps;sub++)for(let j=0;j<bones.length;j++){
     const {v,x}=states[j],b=bones[j],p=b.parent,index=j<4?j:(j-4)%3+4
     const frequency=TAU*(wing?3.7-index*.23:2.3-j*.085)
     const u=wing?clamp(flap,50):clamp(tail,38)
     let target
     if(wing){
        const ray=j<4?0:1-Math.floor((j-4)/3)
        target=new V(.25*pitch+.075*u,wing*u*(j===0?.85:j<4?.12:.043)-yaw*.28,wing*(j===0?u*.31:ray*u*.125))
     }else{
        target=new V(.62*pitch+.018*u,j===0?u*.78:.056*u-yaw*.27,j===0?u*.14:u*.07)
     }
     target.multiplyScalar(radians)
     if(p>=0)target.addScaledVector(states[p].v,wing?-.018:-.036)
     v.addScaledVector(target.sub(x),frequency**2*dt).multiplyScalar(1/(1+1.56*frequency*dt))
     x.addScaledVector(v,dt)
     if(sub===steps-1)b.rot.push(...new Q().setFromEuler(new Euler(x.x,x.y,x.z,'ZXY')).toArray().map(tidy))
   }
 }
 return {anchor,bones}
}
const tail=solve(layout.tail),wings=layout.wings.map((c,j)=>solve(c,j?1:-1))
const anim={fps,count,seconds:poses.at(-1).t,locks,tail,wings}
if(JSON.stringify(anim).includes('null'))throw Error('Invalid rig')
fs.writeFileSync(folder+'rig.json',JSON.stringify(anim))
console.log('New motion',fps,count,n,locks.bones.length-1,tail.bones.length,wings.map(c=>c.bones.length))

