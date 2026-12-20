import fs from 'node:fs'
import {fileURLToPath} from 'node:url'
const folder=fileURLToPath(new URL('../../output/Contact/',import.meta.url))
export function viewer(dir=folder){
 const {logs}=JSON.parse(fs.readFileSync(dir+'measurements.json'))
 const {fps}=JSON.parse(fs.readFileSync(dir+'poses.json'))
 const payload=JSON.stringify({fps,frames:logs.map(r=>[r.raw.total,r.after.total,+Math.max(...Object.values(r.delta)).toFixed(2),...Object.values(r.raw.pairs),...Object.values(r.after.pairs)])})
 const tpl=fs.readFileSync(fileURLToPath(new URL('./player.html',import.meta.url)),'utf8')
 fs.writeFileSync(dir+'index.html',tpl.replace('__DATA__',payload))
}
if(fileURLToPath(import.meta.url)===process.argv[1])viewer()
