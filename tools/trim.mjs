// Topstitched ribbons traced over the actual Humanoit knife-pleat grid.
// The pattern itself remains editable. Hide this trim to change the hem or fold count.
import {pleatedMesh} from '../humanoit/src/clothing/pattern-pleats.js'
import {m,body} from './body.mjs'
export function trim({part,mesh,tube},item,settled){
 const {rowWidth:w,positions:raw}=pleatedMesh(item.pattern,{body,frame:m,item})
 const p=settled??raw
 const n=p.length/6/w
 part('Amethyst  /  Pleat piping','pelvis')
 for(let s=0;s<2;s++){
   const get=(j,i)=>Array.from(p.slice(3*((j+s*n)*w+i),3*((j+s*n)*w+i)+3),v=>v*1000)
   for(let k=2;k<w;k+=5){
     const v=[],f=[],piping=[]
     for(let j=1;j<n;j++){
       const t=j/(n-1)
       const u=get(j,k),b=get(j,k-1)
       const a=Math.atan2(u[0],u[2]-44)
       const at=(f,d)=>[u[0]+(b[0]-u[0])*f+d*Math.sin(a),u[1]+(b[1]-u[1])*f,u[2]+(b[2]-u[2])*f+d*Math.cos(a)]
       const r=at(0,1.6),q=at(.19+.17*t,1.4)
       v.push(r,q)
       if(j>1){const i=v.length-4;f.push([i,i+1,i+3,i+2])}
       piping.push(r)
     }
     mesh(v,f,'#35155a')
     tube(piping,1.35,'#291547',7,1)
   }
   for(let k=0;k<w-1;k+=5){
     const hem=[0,1,2,3,4,5].map(i=>get(n-1,k+i))
     tube(hem,1.25,'#2f194e',7,1)
   }
 }
}
