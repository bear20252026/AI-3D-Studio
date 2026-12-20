import fs from 'node:fs'
import {unzipSync,strFromU8} from '../../humanoit/node_modules/fflate/esm/index.mjs'
import {normalizeProject} from '../../humanoit/src/app/storage.js'
import {calculate} from '../../humanoit/src/app/models.js'
import {meshPattern,updateAnchors,normalizePattern} from '../../humanoit/src/clothing/pattern.js'
import {cutKey,drapeKey,fitKey,packDrape} from '../../humanoit/src/clothing/drape.js'
import {garmentInput,solveGarments,settlePattern} from '../../humanoit/src/clothing/nedo.js'
import {fittedBandKeys} from '../../humanoit/src/clothing/contact.js'
import {body,m,J} from '../body.mjs'
import {animate} from './move.mjs'
import {Vector3,Quaternion} from '../../humanoit/node_modules/three/build/three.module.js'
const fetch0=globalThis.fetch
globalThis.fetch=(path,...args)=>fetch0(new URL(path,'http://127.0.0.1:5872'),...args)
const files=unzipSync(fs.readFileSync('output/Lilia-Motion.humanoit'))
const doc=normalizeProject({...JSON.parse(strFromU8(files['project.json'])),wardrobe:JSON.parse(strFromU8(files['wardrobe.json']))})
const skirt=doc.wardrobe.items.find(i=>i.type==='skirt')
const pattern=meshPattern(skirt.pattern,{body,frame:m,item:skirt,layer:0})
const name=process.argv[2]||'skirt',out='output/Motion/',log=(...a)=>console.log(new Date().toISOString(),...a)
const progress=p=>{if(Math.round(p*100)%10===0)log('NeDO',p)}
const copy=f=>({...f,rotations:f.rotations.slice(),positions:f.positions.slice(),joints:f.joints.slice()})
const basePose=copy(m)
if(name==='skirt'){
 const base=updateAnchors(pattern,body,m,pattern.positions.slice())
 const packet=garmentInput(body,[m.positions],[{pattern,item:skirt,poses:[base]}])
 const fit=fitKey(m.restPositions,body,skirt)
 const key=drapeKey(cutKey(m.restPositions,pattern,'pleated',fit),skirt,normalizePattern(skirt.pattern,skirt.type,true),fittedBandKeys(doc.wardrobe))
 log(name,pattern.positions.length/3,pattern.pins.length,key)
 const {positions,stats}=await settlePattern(packet,undefined,base,progress,true)
 log('settled',stats)
 fs.writeFileSync('work/rig/drape.json',JSON.stringify(packDrape({key,base,rotations:m.rotations},positions)))
 fs.writeFileSync('work/rig/settled.bin',Buffer.from(Float32Array.from(positions).buffer))
 fs.writeFileSync(out+'skirt-settled.f32',Buffer.from(Float32Array.from(positions).buffer))
 fs.writeFileSync('work/rig/settle-stats.json',JSON.stringify(stats))
}
const frames=[]
for(let i=0;i<50;i++){
 const model=copy(calculate(body,animate(doc,i/10)))
 frames.push({positions:model.positions,joints:model.joints,rotations:model.rotations})
 if(!(i%10))log('feet',i,...['foot_l','foot_r','hand_l','head'].map(k=>J(k,model).map(Math.round)))
}
const parts=name==='skirt'?[{pattern,item:skirt,poses:frames.map(f=>updateAnchors(pattern,body,f,pattern.positions.slice())),label:'skirt'}]:
 (await import('./cages.mjs')).cages(name,body,basePose,frames,doc)
if(name!=='skirt')for (const {poses,label} of parts) fs.writeFileSync(out+label+'-pose.f32',Buffer.concat(poses.map(f=>Buffer.from(f.buffer,f.byteOffset,f.byteLength))))
if(process.argv.includes('--poses'))process.exit(0)
const packet=garmentInput(body,frames.map(f=>f.positions),parts)
log('start',name,packet.input.fabric.length/4,packet.input.pins.length,packet.input.body.length)
const {read,stats}=await solveGarments(packet,undefined,progress,true)
const metrics=[]
for(const [j,{pattern,poses,label}] of parts.entries()){
 const n=pattern.positions.length
 let peak=0,err=0,seam=0,step=0
 const data=new Float32Array(50*n),pins=new Set(pattern.pins)
 for(let k=0;k<50;k++){
   const row=data.subarray(k*n,(k+1)*n);read(j,k,row)
   for(let i=0;i<n;i+=3){
     const v=new Vector3().fromArray(row,i),d=v.distanceTo(new Vector3().fromArray(poses[k],i))
     if(pins.has(i/3))err=Math.max(err,d)
     else peak=Math.max(peak,d)
     if(k>0)step=Math.max(step,v.distanceTo(new Vector3().fromArray(data,(k-1)*n+i)))
     if(k===49)seam=Math.max(seam,v.distanceTo(new Vector3().fromArray(data,i)))
   }
 }
 if(err>.001||!data.every(Number.isFinite)||peak>.29)throw Error('Unstable '+label+' '+err+' '+peak)
 fs.writeFileSync(out+label+'.f32',Buffer.from(data.buffer))
 fs.writeFileSync(out+label+'-rest.f32',Buffer.from(pattern.positions.buffer,pattern.positions.byteOffset,pattern.positions.byteLength))
 metrics.push({label,particles:n/3,pins:pins.size,peakDisplacementMm:peak*1e3,maxPinErrorMm:err*1e3,loopStepMm:seam*1e3,maxStepMm:step*1e3})
}
log('complete',stats,metrics)
fs.writeFileSync(out+name+'-stats.json',JSON.stringify({stats,metrics},null,2))
