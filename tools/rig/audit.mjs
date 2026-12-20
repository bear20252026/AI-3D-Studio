import fs from 'node:fs'
import assert from 'node:assert/strict'
import {createHash} from 'node:crypto'
import {fileURLToPath} from 'node:url'
import {unzipSync,strFromU8} from '../../humanoit/node_modules/fflate/esm/index.mjs'
process.chdir(fileURLToPath(new URL('../../output/',import.meta.url)))
const read=p=>fs.readFileSync('Motion/'+p),load=n=>JSON.parse(read(n+'.json')),hash=p=>createHash('sha256').update(fs.readFileSync(p)).digest('hex')
const name='Lilia-Motion.humanoit',project=unzipSync(fs.readFileSync(name)),doc=JSON.parse(strFromU8(project['project.json'])),wardrobe=JSON.parse(strFromU8(project['wardrobe.json']))
const drape=wardrobe.items.find(x=>x.type==='skirt').drape
assert(drape.key);assert.equal(wardrobe.items.filter(i=>i.visible).length,24)
const rig=load('bones'),actions=load('body'),layout=load('bindings'),data=read('weights.bin')
assert.equal(actions.length,150)
const cloth={}
for(const n of ['skirt','shell','knit','sleeves']){
 const {stats,metrics}=load(n+'-stats')
 for(const item of metrics){
   const floats=new Float32Array(new Uint8Array(read(item.label+'.f32')).buffer)
   assert(floats.every(Number.isFinite));assert.equal(floats.length,item.particles*3*50)
   assert.equal(item.maxPinErrorMm,0)
   cloth[item.label]={...item,steps:stats.steps}
 }
}
const chains=[rig.locks,rig.tail,...rig.wings],weightUse=chains.map(c=>c.bones.map(()=>0))
let vertices=0,maxError=0,maxNorm=0
for(const {idx,label,slots,indexOffset,weightOffset,vertices:n} of layout.table){
 vertices+=n
 for(let v=0;v<n;v++){
   let total=0
   for(let t=slots*v;t<slots*v+slots;t++){
     const j=data.readUInt16LE(indexOffset+2*t),w=data.readFloatLE(weightOffset+4*t)
     assert(w>=-1e-6&&w<=1.000001)
     if(label)assert(j<cloth[label].particles)
     else {assert(j<chains[idx].bones.length);weightUse[idx][j]+=w}
     total+=w
   }
   maxError=Math.max(maxError,Math.abs(total-1))
 }
}
assert(maxError<1e-6)
const fixed=[],moving=[],indirect=[]
for(const [chain,c] of chains.entries()){
 for(const [i,b] of c.bones.entries()){
   if(b.name==='HairAnchor')continue
   assert(b.parent<i&&b.rot.length===600&&b.rot.every(Number.isFinite))
   for(let j=0;j<b.rot.length;j+=4)maxNorm=Math.max(maxNorm,Math.abs(Math.hypot(...b.rot.slice(j,j+4))-1))
   const moves=b.rot.some((v,j)=>Math.abs(v-b.rot[j%4])>.000001)||b.pos?.some((v,j)=>Math.abs(v-b.pos[j%3])>.000001)
   ;(moves?moving:fixed).push(b.name)
   if(!weightUse[chain][i])indirect.push(b.name)
 }
}
assert(maxNorm<1e-6)
const views={}
let baseline
for(const n of ['full','portrait','orbit']){
 if(!fs.existsSync('Motion/'+n+'-validation.json'))continue
 const {summary,stats}=load(n+'-validation')
 assert(summary.loopReproduced&&summary.distinct===150&&stats.length===151)
 const deformation=stats.map(({k,delta,movement})=>({k,delta,movement}))
 if(baseline)assert.deepEqual(deformation,baseline,'Different mesh motion between views')
 else baseline=deformation
 const steps=Object.fromEntries(Object.keys(stats[0].delta).map(k=>[k,Math.max(...stats.map(s=>s.delta[k]))]))
 views[n]={...summary,steps}
}
const report={matchingMotion:Object.keys(views),name,sha256:hash(name),native:{title:doc.name,drapeKey:drape.key,wearables:wardrobe.items.length},rig:{moving:moving.length,fixed,indirect,vertices,maxError,maxNorm},cloth,views}
fs.writeFileSync('Motion/audit.json',JSON.stringify(report,null,2))
console.log(report.native,report.rig,Object.keys(views))
