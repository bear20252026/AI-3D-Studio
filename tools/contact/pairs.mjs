import assert from 'node:assert/strict'
import fs from 'node:fs'
import * as T from '../../humanoit/node_modules/three/build/three.module.js'
import {MeshBVH} from '../../humanoit/node_modules/three-mesh-bvh/src/index.js'
import {createContacts} from './contacts.mjs'
import {inspector} from './intersections.mjs'
const names=['Silk · Waterfall','Dusk · Wing L','Moonstone · Tail','Bomber  /  Sleeve R']
const cases=[]
function read(p,i){return new T.Vector3().fromArray(p,i*3)}
for(let i=0;i<4;i++)for(let j=i+1;j<4;j++){
 const targets=new Map()
 for(const k of [i,j]){
   const rest=Float32Array.from(k===i?[-.046,1,0,.046,1,0,0,1.09,0]:[0,1.01,-.006,.032,1.068,.007,-.032,1.068,.007])
   targets.set(names[k],{rest,p:rest.slice(),index:Uint32Array.of(0,1,2)})
 }
 const solver=createContacts(targets),check=inspector(targets,T,MeshBVH)
 let maxResidual=0,minMovement=Infinity
 for(let f=0;f<18;f++){
    const m=new T.Matrix4().makeRotationFromEuler(new T.Euler(.138*f,.74*f,-.431*f)).setPosition(.35*f,-.26*f,.09*f)
    const inv=m.clone().invert()
    for(const a of targets.values())for(let l=0;l<3;l++)read(a.rest,l).applyMatrix4(m).toArray(a.p,3*l)
    assert.equal(check().total,1)
    const raw=Array.from(targets.values(),a=>a.p.slice())
    const report=solver.step(inv.elements,[1/24,1/60,1/120][f%3])
    const axis=new T.Vector3(0,0,1).transformDirection(m)
    const signs=Array.from(targets.values(),(a,n)=>read(a.p,0).sub(read(raw[n],0)).dot(axis))
    minMovement=Math.min(minMovement,...signs.map(Math.abs))
    assert(signs[0]*signs[1]<0,'Both sides must move apart')
    maxResidual=Math.max(maxResidual,report.residualMm)
    assert.equal(check().total,0)
    solver.reset()
 }
 cases.push({first:names[i],second:names[j],rotations:18,minMovementMm:minMovement*1000,maxResidualMm:maxResidual})
}
console.log('Verified',cases.length*18,'world transforms. Opposing displacements and zero remaining intersections.')
fs.writeFileSync('output/Contact/pairs.json',JSON.stringify(cases,null,2))
