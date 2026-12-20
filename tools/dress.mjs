import fs from 'node:fs'
import {body,s,m} from './body.mjs'
import {api,resolve} from './parts.mjs'
import {trim} from './trim.mjs'
import {hair} from './hair.mjs'
import {dragon} from './dragon.mjs'
import {couture} from './couture.mjs'
import {shoes} from './shoes.mjs'
import {createWardrobe,addGarment,syncRegions} from '../humanoit/src/clothing/wardrobe.js'
import {applyKnifePleats} from '../humanoit/src/clothing/pleated-skirt.js'
import {bundle,readProject,normalizeProject} from '../humanoit/src/app/storage.js'
import {readFileSync} from 'node:fs'
const name=process.argv[2]??'Draft'
s.wardrobe=createWardrobe()
s.name='霜翎 · Lilia'
s.head.rawExpression={eyeBlinkL:.22,eyeBlinkR:.22,mouthCornerPullL:.49,mouthCornerPullR:.44,eyeLookUpL:.175,eyeLookUpR:.175}
s.look.pipelineSettings={anime:{highlight:34,shadow:61,ink:66,detailInk:66,faceLight:64,warmth:45,azimuth:-26,elevation:53,bands:65,softness:35}}
Object.assign(s.look,{skin:'#f5d0d1',eyeColor:'#a371e0',hairColor:'#f1e6ff',hair:'none',showHair:false,clothing:true,animeFace:true,drawingFit:true})
const skirt=applyKnifePleats(addGarment(s.wardrobe,'skirt',{name:'Amethyst · Knife pleats'}))
Object.assign(skirt.pattern.pleats,{count:18,depth:31})
for(const p of skirt.pattern.panels){p.points[3].x-=42;p.points[4].x+=42;p.points[3].y-=15;p.points[4].y-=15;p.points[3].cy+=14}
syncRegions(skirt)
for(let [id,r] of Object.entries(skirt.regions)){
 r.material.color='#451f71'
 if(id==='whole')Object.assign(r.fit,{offset:3,length:103,ease:-7})
}
trim(api,skirt);shoes(api);couture(api);dragon(api);hair(api)
resolve(s.wardrobe)
const doc=await bundle(s)
const test=await readProject(doc)
console.log('Native project',doc.byteLength,test.name,test.wardrobe.items.length,'visible',test.wardrobe.items.filter(q=>q.visible).length,test.look.animeFace)
fs.writeFileSync('output/'+name+'.humanoit',doc)
fs.writeFileSync('work/proof.job',name+' '+(process.argv.slice(3).join(' ')||'front quarter face right back'))
