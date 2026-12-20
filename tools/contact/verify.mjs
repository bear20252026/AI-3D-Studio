import fs from 'node:fs'
import {fileURLToPath} from 'node:url'
import inspect from '../rig/inspect.mjs'
const root=fileURLToPath(new URL('../../',import.meta.url))
export default async function run(page,[mode='static',...options],log){
 const ver=Date.now(),path='/lilia-'+ver+'/'
 await page.route('**'+path+'*.mjs',route=>{
   const name=new URL(route.request().url()).pathname.split('/').at(-1)
   if(!['contacts.mjs','intersections.mjs','bridge.mjs','fitting.mjs','save.mjs'].includes(name))return route.abort()
   return route.fulfill({contentType:'application/javascript',body:fs.readFileSync(root+'tools/contact/'+name,'utf8')})
 })
 if(mode==='fit'){
   const data=fs.readFileSync(root+'output/Lilia-Motion.humanoit').toString('base64')
   const {file,...result}=await page.evaluate(async ({path,data})=>(await import(path+'save.mjs')).fit(data),{path,data})
   fs.writeFileSync(root+'output/Lilia-Contact.humanoit',Buffer.from(file,'base64'))
   fs.writeFileSync(root+'output/Contact/fit.json',JSON.stringify(result,null,2))
   log('SAVED',result.layers,JSON.stringify(result.after))
   return
 }
 if(!options.includes('loaded'))await inspect(page,['Lilia-Contact'],()=>{})
 if(mode==='static'){
   const data=await page.evaluate(async path=>{
     const {createContacts}=await import(path+'contacts.mjs')
     const c=humanoit,s=c.stage,targets=new Map(),wanted=new Set(c.s.wardrobe.items.map(i=>i.name))
     s.scene.traverse(o=>{if(o.isMesh&&wanted.has(o.name)){const p=o.geometry.attributes.position.array;targets.set(o.name,{p,rest:p.slice(),g:o.geometry})}})
     const solver=createContacts(targets)
     const report=solver.step([1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1])
     for(const {g} of targets.values()){g.attributes.position.needsUpdate=true;g.computeVertexNormals();g.computeBoundingSphere()}
     return report
   },path)
   log('static',JSON.stringify(data.moved))
   for(const angle of [0,90,145,180]){
     const png=await page.evaluate(angle=>{
       const s=humanoit.stage,cam=s.camera,rad=angle*Math.PI/180,d=1.49/(2*Math.tan(cam.fov*Math.PI/360))
       s.orbit.target.set(0,1.15,-.068);cam.position.copy(s.orbit.target);cam.position.x+=Math.sin(rad)*d;cam.position.z+=Math.cos(rad)*d
       cam.lookAt(s.orbit.target);s.orbit.update();s.renderer.shadowMap.needsUpdate=true;s.render({studioOnly:true})
       return s.renderer.domElement.toDataURL('image/png').split(',')[1]
     },angle)
     fs.writeFileSync(root+'work/contact/s'+angle+'.png',Buffer.from(png,'base64'))
   }
   return
 }
 const folder=process.env.LILIA_OUT??root+'output/Contact/',read=n=>JSON.parse(fs.readFileSync(folder+n+'.json')),bytes=n=>fs.readFileSync(folder+n+'.f32').toString('base64')
 const {frames:cues,samples}=read('poses'),rig=read('rig'),cloth={}
 for(const name of ['shell','knit','arm1','arm-1','skirt'])cloth[name]={
    origin:name==='skirt'?fs.readFileSync(root+'work/rig/settled.bin').toString('base64'):bytes(name+'-rest'),
    keys:bytes(name),pose:name==='skirt'?null:bytes(name+'-pose')}
 const info=await page.evaluate(async ({path,inputs})=>(await import(path+'bridge.mjs')).default(inputs),{path,inputs:{rig,cloth,cues,samples}})
 log('Coupled',info)
 if(mode==='native'){
   const {auditClip}=await import('./native-clip.mjs')
   return auditClip(page,folder,log)
 }
 const test=mode==='test',out=process.env.LILIA_FRAMES??root+'work/contact/',logs=[]
 if(!test){
    const bindings=await page.evaluate(()=>window.binding())
    const chunks=[],table=[]
    let offset=0
    for(const {ids,w,...meta} of bindings){
      const indices=Buffer.from(ids,'base64'),weights=Buffer.from(w,'base64')
      table.push({...meta,vertices:indices.length/(meta.slots*2),indexOffset:offset,weightOffset:offset+indices.length})
      chunks.push(indices,weights);offset+=indices.length+weights.length
    }
    fs.writeFileSync(folder+'weights.bin',Buffer.concat(chunks))
    fs.writeFileSync(folder+'bindings.json',JSON.stringify({table},null,2))
 }
 const frames=test?[0,25,46,70,94,114,136,156,181].filter(k=>k<cues.length):cues.map((_,k)=>k)
 fs.mkdirSync(out+'frames',{recursive:true})
 fs.mkdirSync(out+'rear',{recursive:true})
 for(const k of frames){
   const u=k/(cues.length-1),angle=test?[8,50,-34,0,93,148,10,180,30][frames.indexOf(k)]:13+24*Math.sin(2*Math.PI*u)
   const {png,rear,...row}=await page.evaluate(input=>window.perform(...input),[k,angle,.865,2.23,.134*Math.sin(angle*Math.PI/180),true,!test])
   const id=String(k).padStart(5,'0')+'.png'
   fs.writeFileSync(out+(test?'check'+k+'.png':'frames/'+id),Buffer.from(png,'base64'))
   if(rear)fs.writeFileSync(out+'rear/'+id,Buffer.from(rear,'base64'))
   if(test||!(k%15)||row.after.total)log('frame',k,'intersections',row.raw?.total,row.after.total,'ms',row.solveMs.toFixed(1),'max mm',Math.max(...Object.values(row.contact.moved)))
   if(png.length<30000||(!test&&rear.length<30000))throw Error('Missing render '+k)
   logs.push(row)
 }
 fs.writeFileSync(test?out+'test.json':folder+'measurements.json',JSON.stringify({info,logs}))
 if(logs.some(r=>r.after.total||r.contact.residualMm>.01))throw Error('Contact audit failed')
}
