import {rig} from '../humanoit/scripts/qa/shape.mjs'
import {stateFor} from '../humanoit/src/app/runtime.js'
import {calculate} from '../humanoit/src/app/models.js'
import {fittingPose} from '../humanoit/src/clothing/tailored.js'
import fs from 'node:fs'
export const body=await rig(),s=stateFor('anime','epic')
for(const arm of ['upperarm_l','upperarm_r'])s.angles[arm]=[0,-7.5,-3.15]
export const m=calculate(body,s),ref=fittingPose(body,m)
export const J=(name,f=m)=>Array.from(f.joints.slice(3*body.jointNames.indexOf(name),3*body.jointNames.indexOf(name)+3),v=>v*1000)
const names=['pelvis','spine_03','neck_01','head','upperarm_l','lowerarm_l','hand_l','thigh_l','calf_l','foot_l','ball_l','middle_03_l']
const rnd=a=>a.map(Math.round)
for(const n of names)console.log(n,rnd(J(n)),rnd(J(n,ref)))
const p=m.positions
const P=[]
for(let i=0;i<p.length;i+=3)P.push([p[i]*1000,p[i+1]*1000,p[i+2]*1000])
console.log('stature',m.stature,Math.max(...P.map(p=>p[1])),Math.min(...P.map(p=>p[1])),s.pose,s.angles)
for(let y=750;y<1660;y+=50){
 const row=P.filter(p=>Math.abs(p[1]-y)<13&&p[0]>=0)
 let g=row.filter(p=>p[0]<160),a=row.filter(p=>p[0]>160)
 const bounds=arr=>arr.length?rnd([Math.min(...arr.map(p=>p[0])),Math.max(...arr.map(p=>p[0])),Math.min(...arr.map(p=>p[2])),Math.max(...arr.map(p=>p[2]))]):[]
 console.log(y,bounds(g),bounds(a))
}
fs.writeFileSync('work/fit.json',JSON.stringify({joints:Object.fromEntries(body.jointNames.map(n=>[n,J(n)])),positions:P.map(p=>p.map(n=>+n.toFixed(2))),look:s.look,stature:m.stature}))
