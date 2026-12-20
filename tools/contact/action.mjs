// Arbitrary sparse Humanoit poses in degrees; empty fields return to bind.
// The solver never reads this file. It's a reproducible example input.
import fs from 'node:fs'
export function example(){
 const keys=[]
 function push(t,turn,lean,bend,roll,left,right,el,er,lift,flap,tail){
   const angles={},translations={}
   for(let i=1;i<=5;i++)angles['spine_0'+i]=[.34*turn/5,lean/5,-bend/5]
   for(const j of ['neck_01','neck_02','head'])angles[j]=[.66*turn/3,roll/3,-.18*bend/3]
   for(const [side,arm,elbow,sign] of [['l',left,el,1],['r',right,er,-1]]){
     angles['upperarm_'+side]=[0,-7.5-arm,-3.15-.22*arm]
     angles['lowerarm_'+side]=[0,-3.03,-2-elbow]
   }
   if(lift>0){angles.thigh_l=[0,-3,-1.9+lift];angles.calf_l=[0,.86,2.45-lift*1.37]}
   keys.push({t,angles,translations,flap,tail})
 }
 push(0,0,0,0,0,0,0,0,0,0,0,0)
 push(.82,39,-5,1,4,31,6,28,8,0,14,-13)
 push(1.54,-41,7,0,-6,7,47,12,29,0,-9,16)
 push(2.32,-14,0,3,2,68,67,18,18,0,19,6)
 push(3.15,5,-3,26,0,25,29,30,31,0,-6,-17)
 push(3.8,20,8,15,1,11,20,6,9,0,9,11)
 push(4.53,-24,5,0,-6,18,10,23,16,19,16,18)
 push(5.19,8,-4,3,3,8,29,17,12,0,-9,-15)
 push(6.05,35,-9,9,4,52,11,26,9,0,16,-9)
 push(7,0,0,0,0,0,0,0,0,0,0,0)
 return {fps:30,keys}
}
export function timeline(doc,clip){
 const {keys,fps}=clip
 if(!(fps>=10&&fps<=120&&Array.isArray(keys)&&keys.length>=2&&keys[0].t===0&&keys.every((k,i)=>Number.isFinite(k.t)&&(!i||k.t>keys[i-1].t))))throw Error('Expected increasing seconds from 0 and 10 to 120 fps')
 const duration=keys.at(-1).t
 const mix=(x,y,d)=>x+(y-x)*d
 const normalize=(a,b,h,base={})=>{
   const o={}
   for(const n of new Set([...Object.keys(base),...Object.keys(a??{}),...Object.keys(b??{})])){
      const x=a?.[n]??base[n]??[0,0,0],y=b?.[n]??base[n]??[0,0,0]
      if(!Array.isArray(x)||!Array.isArray(y)||x.length!==3||y.length!==3||![...x,...y].every(Number.isFinite))throw Error(n)
      o[n]=x.map((v,i)=>mix(v,y[i],h))
   }
   return o
 }
 function at(t){
   t=Math.min(duration,Math.max(0,t))
   let i=0
   while(keys[i+1].t<t)i++
   const a=keys[i],b=keys[i+1],u=(t-a.t)/(b.t-a.t),h=clip.linear?u:u*u*(3-2*u)
   const blink=.26+.735*Math.exp(-(((t%2.68-1.53)/.072)**2))
   const expression={...doc.head.rawExpression,eyeBlinkL:blink,eyeBlinkR:blink}
   for(const n of new Set([...Object.keys(a.expression??{}),...Object.keys(b.expression??{})]))expression[n]=mix(a.expression?.[n]??expression[n]??0,b.expression?.[n]??expression[n]??0,h)
   return {t,angles:normalize(a.angles,b.angles,h,doc.angles),translations:normalize(a.translations,b.translations,h,doc.translations),expression,flap:mix(a.flap??0,b.flap??0,h),tail:mix(a.tail??0,b.tail??0,h)}
 }
 return {fps,duration,at,frames:Array.from({length:Math.ceil(duration*fps)+1},(_,i)=>at(i/fps))}
}
if(process.argv[1]?.endsWith('action.mjs'))fs.writeFileSync('output/Contact/example.json',JSON.stringify(example(),null,2))
