import {body,s,m,J} from '../body.mjs'
import {calculate} from '../../humanoit/src/app/models.js'
for(const [name,j] of [['upperarm_l','hand_l'],['lowerarm_l','hand_l'],['head','head'],['spine_03','head'],['thigh_l','foot_l']]){
 for(let i=0;i<3;i++){
   const a=(s.angles[name]??[0,0,0]).slice()
   a[i]+=30
   const q=calculate(body,{...s,angles:{...s.angles,[name]:a}})
   console.log('AXIS',name,i,J(j,q).map(Math.round),Array.from(q.rotations.slice(4*body.jointNames.indexOf(name),4*body.jointNames.indexOf(name)+4)).map(x=>+x.toFixed(3)))
 }
}
