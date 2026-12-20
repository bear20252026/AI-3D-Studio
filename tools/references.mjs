// Import reference slots through Humanoit's own crop, registration and file APIs.
// Expects an isolated Humanoit Vite backend on 127.0.0.1:5872.
import fs from 'node:fs'
import {homedir} from 'node:os'
import {chromium} from '../humanoit/node_modules/playwright-core/index.mjs'
const base=process.argv[2]||'Fitting',out=process.argv[3]||'WithRefs'
const bytes=f=>fs.readFileSync(f).toString('base64')
const ref=id=>bytes('references/179749'+id+'.jpg')
const browser=await chromium.launch({channel:'chrome',headless:true})
try {
 const page=await browser.newPage()
 await page.goto('http://127.0.0.1:5872/src/studio/preview-pipelines.js')
 const {result,slots}=await page.evaluate(async ({project,body,portrait})=>{
  const {bundle,readProject,saveAsset}=await import('/src/app/storage.js')
  const {cropReference}=await import('/src/app/reference-images.js')
  const {registration,slot,registerFace}=await import('/src/app/reference-data.js')
  const bin=s=>Uint8Array.from(atob(s),c=>c.charCodeAt(0))
  const doc=await readProject(bin(project))
  const sheet=async data=>{const i=new Image();i.src='data:image/jpeg;base64,'+data;await i.decode();return i}
  const full=await sheet(body),face=await sheet(portrait)
  async function install(image,view,bounds,placement){
    const key=slot(view,image===face)
    let resolve
    const file=new Promise(r=>resolve=r)
    cropReference(image,view,resolve)
    const dialog=document.querySelector('dialog.ref-crop[open]')
    await dialog.querySelector('img').decode()
    const fields=dialog.querySelectorAll('input')
    fields.forEach((input,k)=>input.value=bounds[k])
    fields[0].dispatchEvent(new Event('input'))
    dialog.querySelector('button.primary').click()
    const f=await Promise.race([file,new Promise((_,err)=>setTimeout(()=>err(Error('Crop timed out')),8000))])
    const item=await saveAsset(await f.arrayBuffer(),key+'.png')
    doc.attachments[key]={...item,...placement,flip:false}
  }
  for(const [view,x,w,axis,crown,sole] of [['Front',136,590,430,94,1056],['Side',757,554,1006,101,1056],['Back',1329,588,1621,95,1056]]){
    const y=20,h=1052
    await install(full,view,[x,y,w,h],registration({y:(crown-y)/h},{x:(axis-x-w/2)/h,y:(sole-y)/h},1.689))
  }
  for(const [view,x,w,axis,eye,chin] of [['Front',32,706,400,613,822],['Left',1380,666,1542,610,830]]){
    const y=80,h=942
    const p=registerFace({x:(axis-x-w/2)/h,y:(eye-y)/h-.5},{y:(chin-y)/h-.5},{x:view==='Front'?0:-.095,y:.035},{y:-.066})
    await install(face,view,[x,y,w,h],p)
  }
  const data=await bundle(doc),checked=await readProject(data)
  const result=await new Promise(resolve=>{const reader=new FileReader();reader.onload=()=>resolve(reader.result.split(',')[1]);reader.readAsDataURL(new Blob([data]))})
  return {result,slots:Object.keys(checked.attachments)}
 },{project:bytes('output/'+base+'.humanoit'),body:ref('0173195'),portrait:ref('1127318')})
 fs.writeFileSync('output/'+out+'.humanoit',Buffer.from(result,'base64'))
 console.log(out,slots)
} finally {await browser.close()}
