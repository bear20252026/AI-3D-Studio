import fs from 'node:fs'
import {execFileSync} from 'node:child_process'
import {createHash} from 'node:crypto'
import {fileURLToPath} from 'node:url'
import assert from 'node:assert/strict'
const root=fileURLToPath(new URL('../../',import.meta.url))
export function report(folder=process.env.LILIA_OUT??root+'output/Contact/',dir=process.env.LILIA_FRAMES??root+'work/contact/'){
 const read=n=>JSON.parse(fs.readFileSync(folder+n+'.json'))
 const {info,logs}=read('measurements'),{frames,fps}=read('poses')
 const count=frames.length,video={},before={},after={},active={},ms=[],peak={}
 assert.equal(logs.length,count)
 let maxStep=0,worst=0,maxResidual=0
 const csv=['frame,seconds,before,after,contactMs,maxDeltaMm,maxCorrectionMm']
 for(const [k,s] of logs.entries()){
   assert.equal(s.k,k)
   const {contact,solveMs,delta}=s
   assert(s.raw&&s.after.total===0)
   for(const [pair,hits] of Object.entries(s.raw.pairs)){
     before[pair]=(before[pair]||0)+hits;after[pair]=(after[pair]||0)+s.after.pairs[pair]
     active[pair]=(active[pair]||0)+Number(contact.impulses[pair].cells>0)
   }
   for(const [n,x] of Object.entries(contact.moved))peak[n]=Math.max(peak[n]||0,x)
   const shift=Math.max(...Object.values(delta))
   if(shift>maxStep){maxStep=shift;worst=k}
   ms.push(solveMs)
   maxResidual=Math.max(maxResidual,contact.residualMm)
   csv.push([k,frames[k].t.toFixed(4),s.raw.total,s.after.total,solveMs.toFixed(3),shift,Math.max(...Object.values(contact.moved))].join(','))
 }
 fs.writeFileSync(folder+'frame-checks.csv',csv.join('\n'))
 const [w,h]=info.size
 for(const [view,base] of [['frames','front'],['rear','back']]){
   const file=folder+base+'.mp4',seq=dir+view+'/%05d.png',unique=new Set()
   for(let i=0;i<count;i++){
     const pic=fs.readFileSync(dir+view+'/'+String(i).padStart(5,'0')+'.png')
     if(pic.readUInt32BE(16)!==w||pic.readUInt32BE(20)!==h)throw Error('Unexpected frame')
     unique.add(createHash('sha256').update(pic).digest('hex'))
   }
   const filter='color=c=0xe1ddec:s='+w+'x'+h+':r='+fps+'[bg];[bg][0:v]overlay=shortest=1:format=auto,format=yuv420p'
   execFileSync('ffmpeg',['-nostdin','-hide_banner','-loglevel','error','-y','-framerate',String(fps),'-i',seq,'-filter_complex',filter,'-frames:v',String(count),'-c:v','libx264','-preset','medium','-crf','15','-movflags','+faststart',file],{stdio:'inherit',windowsHide:true})
   const check=JSON.parse(execFileSync('ffprobe',['-v','error','-count_frames','-select_streams','v:0','-show_entries','stream=width,height,r_frame_rate,nb_read_frames,duration','-of','json',file],{windowsHide:true})).streams[0]
   assert(+check.nb_read_frames===count&&check.width===w&&check.height===h&&Math.abs(+check.duration-count/fps)<.01)
   execFileSync('ffmpeg',['-nostdin','-v','error','-xerror','-i',file,'-f','null','-'],{stdio:'inherit',windowsHide:true})
   video[base]={...check,distinctPng:unique.size}
   console.log('Decoded',base,video[base])
 }
 ms.sort((a,b)=>a-b)
 const sum=obj=>Object.values(obj).reduce((s,x)=>s+x,0)
 const summary={info,count,fps,seconds:frames.at(-1).t,before,after,beforeTotal:sum(before),afterTotal:sum(after),active,medianMs:ms[Math.floor(ms.length/2)],maxStep,worst,maxResidual,peak,video}
 fs.writeFileSync(folder+'summary.json',JSON.stringify(summary,null,2))
 console.log(summary)
}
if(fileURLToPath(import.meta.url)===process.argv[1])report()
