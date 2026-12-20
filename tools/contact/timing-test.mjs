import assert from 'node:assert/strict'
import fs from 'node:fs'
import {timeline,example} from './action.mjs'
const doc={head:{rawExpression:{}},angles:{},translations:{}}
const salute=JSON.parse(fs.readFileSync('tools/contact/salute.json'))
const records=[]
for(const [clip,count] of [[salute,61],[example(),211],[{fps:60,keys:[{t:0},{t:12.7,tail:3}]},763]]){
 const {frames,at,duration}=timeline(doc,clip)
 assert.equal(frames.length,count)
 assert.equal(frames.at(-1).t,duration)
 for(const k of clip.keys)assert.equal(at(k.t).tail,k.tail??0)
 const len=Math.ceil(duration*10)+1,covered=new Int32Array(len)
 for(let start=0;start<len;start+=32){
    for(let i=start;i<Math.min(len,start+39);i++)covered[i]++
    if(start+39>=len)break
 }
 assert(covered.every(x=>x===1||x===2))
 records.push({duration,count,fps:clip.fps,samples:len,shared:covered.filter(n=>n===2).length})
}
assert.throws(()=>timeline(doc,{fps:30,keys:[{t:0},{t:0}]}))
console.log(records)
fs.writeFileSync('output/Contact/timing.json',JSON.stringify(records,null,2))
