import fs from 'node:fs'
import * as T from '../../humanoit/node_modules/three/build/three.module.js'
import {MeshBVH} from '../../humanoit/node_modules/three-mesh-bvh/src/index.js'
import {inspector} from './intersections.mjs'
const src=JSON.parse(fs.readFileSync('work/contact/source.json'))
const bytes=a=>new Uint8Array(Buffer.from(a,'base64')).buffer
const targets=new Map(src.meshes.map(({name,rest,index})=>[name,{name,rest:new Float32Array(bytes(rest)),p:new Float32Array(bytes(rest)),index:new Uint32Array(bytes(index))}]))
const measure=inspector(targets,T,MeshBVH)
console.time('base')
const raw=measure(true)
console.timeEnd('base')
console.log(raw)
fs.writeFileSync('output/Contact/baseline.json',JSON.stringify(raw,null,2))
if(process.argv.includes('--solve')){
 const {createContacts}=await import('./contacts.mjs')
 const solver=createContacts(targets)
 for(let i=0;i<3;i++){
    for(const a of targets.values())a.p.set(a.rest)
    console.time('solve')
    const result=solver.step(new T.Matrix4().elements,1/30)
    console.timeEnd('solve')
    console.log(result,measure(true))
 }
}
