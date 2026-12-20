import fs from 'node:fs'
import {createHash} from 'node:crypto'
import {animate} from './move.mjs'
import inspect from './inspect.mjs'
import {fileURLToPath} from 'node:url'
const root=fileURLToPath(new URL('../../',import.meta.url))
const motion=root+'output/Motion/',bytes=file=>fs.readFileSync(motion+file+'.f32').toString('base64')
const frames=root+'work/rig/frames/'
export default async function play(page,[mode='test',...options],log){
 const {default:prepare}=await import('./perform.mjs?v='+Date.now())
 if(!options.includes('loaded'))await inspect(page,['Lilia-Motion'],log)
 const base=await page.evaluate(()=>{const {angles,translations,head}=humanoit.s;return {angles,translations,head:{rawExpression:head.rawExpression}}})
 const rig=JSON.parse(fs.readFileSync(motion+'bones.json')),cloth={},cues=[]
 for(const label of ['shell','knit','arm-1','arm1','skirt']){
   cloth[label]={origin:bytes(label+(label==='skirt'?'-settled':'-rest')),keys:bytes(label),pose:label==='skirt'?null:bytes(label+'-pose')}
 }
 for(let i=0;i<rig.count;i++){
   const {angles,translations,head}=animate(base,i/rig.fps)
   cues.push({angles,translations,expression:head.rawExpression})
 }
 const info=await page.evaluate(prepare,{rig,cloth,cues})
 log('Bound',JSON.stringify(info))
 const clips=mode==='test'?[[0,0,.87,2.08,0],[47,13,.87,2.08,.048],[108,-19,.87,2.11,-.04],[75,160,.87,2.17,.035],[124,3,1.557,.611,0],[31,0,1.557,.611,.02],[126,90,.87,2.16,.155],[149,0,.87,2.08,0]]:
 Array.from({length:rig.count},(_,i)=>{
   const u=i/rig.count*2*Math.PI
   if(mode==='portrait')return [i,11*Math.sin(u-.3),1.439,.96,.012*Math.sin(u)]
   if(mode==='orbit')return [i,360*i/rig.count,.874,2.19,.148*Math.sin(u)]
   const a=17*Math.sin(u-.55)+8
   return [i,a,.873,2.104,.121*Math.sin(a*Math.PI/180)]
 })
 const dir=frames+mode+'/'
 fs.mkdirSync(dir,{recursive:true})
 const stats=[]
 const peaks={}
 for(let j=0;j<=clips.length;j++){
   const [k,angle,y,height,x]=clips[j%clips.length]
   const {png,...row}=await page.evaluate(args=>window.perform(...args),[k,angle,y,height,x])
   const file=Buffer.from(png,'base64')
   if(file.length<24000)throw Error('Empty view')
   if(j<clips.length)fs.writeFileSync(dir+String(j).padStart(3,'0')+'.png',file)
   const hash=createHash('sha256').update(file).digest('hex')
   stats.push({...row,angle,hash})
   for(const [key,v] of Object.entries(row.movement))peaks[key]=Math.max(peaks[key]||0,v)
   if(mode==='test'||j%25===0)log(mode,j,k,file.length,'step',Math.max(...Object.values(row.delta)))
 }
 if(mode!=='test'){
   const bindings=await page.evaluate(()=>window.binding()),table=[]
   const chunks=[]
   let pos=0
   for(const {ids,w,...rest} of bindings){
     const a=Buffer.from(ids,'base64'),b=Buffer.from(w,'base64')
     table.push({...rest,vertices:a.length/(rest.slots*2),indexOffset:pos,weightOffset:pos+a.length})
     chunks.push(a,b);pos+=a.length+b.length
   }
   fs.writeFileSync(motion+'weights.bin',Buffer.concat(chunks))
   fs.writeFileSync(motion+'bindings.json',JSON.stringify({format:'little-endian uint16 indices and float32 normalized weights. idx 0..3 = locks, tail, wing R, wing L. Labels name cloth particle sets.',table},null,2))
   fs.writeFileSync(motion+'body.json',JSON.stringify(cues))
 }
 const summary={...info,frameCount:clips.length,fps:rig.fps,distinct:new Set(stats.slice(0,-1).map(x=>x.hash)).size,loopReproduced:stats[0].hash===stats.at(-1).hash,maxStep:Math.max(...stats.flatMap(s=>Object.values(s.delta))),peaks}
 fs.writeFileSync((mode==='test'?root+'work/rig/':motion)+mode+'-validation.json',JSON.stringify({summary,stats},null,1))
 log('Report',JSON.stringify(summary))
}
