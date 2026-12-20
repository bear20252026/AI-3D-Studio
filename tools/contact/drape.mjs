import fs from 'node:fs'
import {unzipSync,strFromU8} from '../../humanoit/node_modules/fflate/esm/index.mjs'
import {normalizeProject} from '../../humanoit/src/app/storage.js'
import {calculate} from '../../humanoit/src/app/models.js'
import {meshPattern,updateAnchors} from '../../humanoit/src/clothing/pattern.js'
import {garmentInput,solveGarments} from '../../humanoit/src/clothing/nedo.js'
import {body,m} from '../body.mjs'
import {cages} from '../rig/cages.mjs'
import {timeline} from './action.mjs'
const fetch0=globalThis.fetch
globalThis.fetch=(path,...args)=>fetch0(new URL(path,'http://127.0.0.1:'+(process.env.LILIA_PORT??'5872')),...args)
const files=unzipSync(fs.readFileSync('output/Lilia-Contact.humanoit'))
const doc=normalizeProject({...JSON.parse(strFromU8(files['project.json'])),wardrobe:JSON.parse(strFromU8(files['wardrobe.json']))})
const base=copy(m),skirt=doc.wardrobe.items.find(i=>i.type==='skirt')
const pattern=meshPattern(skirt.pattern,{body,frame:m,item:skirt,layer:0})
const out=process.env.LILIA_OUT??'output/Contact/',clip=JSON.parse(fs.readFileSync(process.argv[2]||out+'example.json')),anim=timeline(doc,clip)
const length=1+Math.ceil(anim.duration*10),dest={},report=[]
function copy(f){return {positions:f.positions.slice(),rotations:f.rotations.slice(),joints:f.joints.slice()}}
function pose(cue){return copy(calculate(body,{...doc,...cue,head:{...doc.head,rawExpression:cue.expression}}))}
for(const k of clip.keys)for(const n of [...Object.keys(k.angles??{}),...Object.keys(k.translations??{})])if(!body.jointNames.includes(n))throw Error('Unknown joint '+n)
const save=(n,a)=>fs.writeFileSync(out+n+'.f32',Buffer.from(a.buffer,a.byteOffset,a.byteLength))
fs.writeFileSync(out+'poses.json',JSON.stringify({fps:anim.fps,frames:anim.frames,samples:length}))
// The original 50-key service closes a cycle. Supply 3 lead keys and
// 8 return keys, discard both, blend only time-aligned overlap samples.
for(let first=0;first<length;first+=32){
 const frames=[]
 for(let i=0;i<50;i++){
   const key=i<42?first+Math.max(0,i-3):first+38*(49-i)/8
   frames.push(pose(anim.at(key/10)))
 }
 const parts=[{pattern,item:skirt,poses:frames.map(f=>updateAnchors(pattern,body,f,pattern.positions.slice())),label:'skirt'},...['shell','sleeves','knit'].flatMap(n=>cages(n,body,base,frames,doc))]
 const packet=garmentInput(body,frames.map(f=>f.positions),parts)
 let last=-1
 console.log('NeDO joint solve',first,packet.input.fabric.length/4)
 const {read,stats}=await solveGarments(packet,undefined,p=>{if(Math.floor(p*10)>last){last=Math.floor(p*10);console.log('batch',first,last*10)}},true)
 const batch={first,stats,layers:[]}
 for(const [j,{pattern,poses,label}] of parts.entries()){
   const n=pattern.positions.length
   const cache=dest[label]??={xyz:new Float32Array(n*length),pose:new Float32Array(n*length)}
   const row=new Float32Array(n)
   let max=0,pin=0
   for(let i=0;i<39&&first+i<length;i++){
     read(j,3+i,row)
     const p=poses[3+i],k=(first+i)*n,a=first?Math.min(1,(i+1)/8):1
     for(let q=0;q<n;q++){
       max=Math.max(max,Math.abs(row[q]-p[q]))
       cache.xyz[k+q]=(1-a)*cache.xyz[k+q]+a*row[q]
       cache.pose[k+q]=p[q]
     }
     for(const q of pattern.pins)for(let z=0;z<3;z++)pin=Math.max(pin,Math.abs(row[q*3+z]-p[q*3+z]))
   }
   if(!cache.xyz.every(Number.isFinite)||max>.49||pin>.001)throw Error('Diverged '+label+' '+max+' '+pin)
   batch.layers.push({label,particles:n/3,maxComponentMm:max*1000,pinMm:pin*1000})
   save(label,cache.xyz);save(label+'-pose',cache.pose);save(label+'-rest',pattern.positions)
 }
 report.push(batch)
 fs.writeFileSync(out+'nedo.json',JSON.stringify(report,null,2))
 console.log('complete',JSON.stringify(batch))
 if(first+39>=length)break
}
