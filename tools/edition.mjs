import fs from 'node:fs'
import {body,s,m} from './body.mjs'
import {api,resolve} from './parts.mjs'
import {trim} from './trim.mjs'
import {hair} from './rig/silk.mjs'
import {dragon} from './dragon.mjs'
import {couture} from './couture.mjs'
import {shoes} from './shoes.mjs'
import {createWardrobe,addGarment,syncRegions} from '../humanoit/src/clothing/wardrobe.js'
import {applyKnifePleats} from '../humanoit/src/clothing/pleated-skirt.js'
import {bundle,readProject,normalizeProject} from '../humanoit/src/app/storage.js'
import {readFileSync} from 'node:fs'
const name=process.argv[2]??'Draft'
s.wardrobe=createWardrobe()
s.name='霜翎 · Lilia 02'
s.head.rawExpression={eyeBlinkL:.27,eyeBlinkR:.26,mouthCornerPullL:.26,mouthCornerPullR:.22,eyeLookUpL:.20,eyeLookUpR:.20}
s.look.pipelineSettings={anime:{highlight:28,shadow:58,ink:72,detailInk:75,faceLight:57,warmth:39,azimuth:-26,elevation:53,bands:65,softness:35}}
Object.assign(s.look,{skin:'#f3cdd4',eyeColor:'#a371e0',hairColor:'#f1e6ff',hair:'none',showHair:false,clothing:true,animeFace:true,drawingFit:true})
const skirt=applyKnifePleats(addGarment(s.wardrobe,'skirt',{name:'Amethyst · Knife pleats'}))
Object.assign(skirt.pattern.pleats,{count:18,depth:31})
for(const p of skirt.pattern.panels){p.points[3].x-=42;p.points[4].x+=42;p.points[3].y-=15;p.points[4].y-=15;p.points[3].cy+=14}
syncRegions(skirt)
for(let [id,r] of Object.entries(skirt.regions)){
 r.material.color='#451f71'
 if(id==='whole')Object.assign(r.fit,{offset:3,length:103,ease:-7})
}
skirt.drape=JSON.parse(fs.readFileSync('work/rig/drape.json'))
const settled=new Float32Array(new Uint8Array(fs.readFileSync('work/rig/settled.bin')).buffer)
trim(api,skirt,settled);shoes(api);couture(api);dragon(api)
const paths=[]
hair({...api,guide:(name,path)=>paths.push({name,path})})
fs.writeFileSync(process.env.LILIA_GUIDES??'work/rig/guides.json',JSON.stringify(paths))
resolve(s.wardrobe)
const doc=await bundle(s)
const test=await readProject(doc)
console.log('Native project',doc.byteLength,test.name,test.wardrobe.items.length,'visible',test.wardrobe.items.filter(q=>q.visible).length,test.look.animeFace)
fs.writeFileSync('output/'+name+'.humanoit',doc)
