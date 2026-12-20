import fs from 'node:fs'
import {fileURLToPath} from 'node:url'
import assert from 'node:assert/strict'
import {zipSync,unzipSync} from '../../humanoit/node_modules/fflate/esm/index.mjs'
process.chdir(fileURLToPath(new URL('../../',import.meta.url)))
const list=['Render-Motion.cmd','Render-Humanoit.cmd','output/动态预览.html','output/动态工程说明.md','output/Lilia-Motion.humanoit','output/Lilia-Motion.mp4','output/Lilia-Motion-orbit.mp4','output/Lilia-Motion-portrait.mp4']
for(const dir of ['output/Lilia-Motion-views','output/Motion'])for(const entry of fs.readdirSync(dir))list.push(dir+'/'+entry)
for(const file of ['edition','trim','body','parts','shoes','couture','dragon','render','references'])list.push('tools/'+file+'.mjs')
for(const file of ['audit','bake','cages','encode','inspect','move','perform','play','run','silk','skeleton'])list.push('tools/rig/'+file+'.mjs')
for(const file of ['drape.json','settled.bin','guides.json'])list.push('work/rig/'+file)
const files={}
for(const f of list){
 const bytes=fs.readFileSync(f)
 assert(bytes.length)
 files[f]=[new Uint8Array(bytes),{level:/\.(png|mp4|humanoit)$/.test(f)?0:6}]
}
const name='output/Lilia-Motion-Kit.zip'
fs.writeFileSync(name,zipSync(files))
const unpacked=unzipSync(fs.readFileSync(name))
for(const f of list)assert.deepEqual(unpacked[f],files[f][0],f)
console.log('Validated archive',name,fs.statSync(name).size,'bytes',list.length,'entries')
