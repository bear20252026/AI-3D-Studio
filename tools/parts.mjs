// Native Humanoit wardrobe geometry. Author in millimetres in the fitted pose.
import {Quaternion,Vector3} from '../humanoit/node_modules/three/build/three.module.js'
import {createGarment,addGarment,createWardrobe} from '../humanoit/src/clothing/wardrobe.js'
import {body,m,ref,s,J} from './body.mjs'
const {PI,cos,sin,abs,round,sqrt}=Math, tau=2*PI, V=p=>new Vector3(...p)
export const curve=(paths,n=4)=>{
 let out=[]
 for(let j=0;j<paths.length-1;j++){
  const a=paths[Math.max(0,j-1)],b=paths[j],c=paths[j+1],d=paths[Math.min(paths.length-1,j+2)]
  for(let k=0;k<n;k++){const t=k/n
   out.push(b.map((v,i)=>v+.5*t*((c[i]-a[i])+t*((2*a[i]-5*v+4*c[i]-d[i])+t*(3*(v-c[i])+d[i]-a[i])))))
  }
 }
 return [...out,paths.at(-1)]
}
const bins=[]
let bin
export function part(name,anchor){bin={name,anchor,colors:new Map()};bins.push(bin)}
export function mesh(verts,faces,color){
 if(!/^#[a-fA-F0-9]{6}$/.test(color))throw Error('bad color '+color+' on '+bin.name)
 let target=bin.colors.get(color)
 if(!target){target={positions:[],indices:[],region:'dye'+color.slice(1)};bin.colors.set(color,target)}
 const {positions,indices}=target,index=new Map()
 function add(id){
   if(!index.has(id)){index.set(id,positions.length/3);positions.push(...verts[id])}
   return index.get(id)
 }
 for(const ids of faces)for(let i=1;i<ids.length-1;i++){
  let [a,b,c]=[ids[0],ids[i],ids[i+1]]
  if(V(verts[b]).sub(V(verts[a])).cross(V(verts[c]).sub(V(verts[a]))).lengthSq()<.000001)continue
  indices.push(add(a),add(b),add(c))
 }
}
export function sweep(points,color,n=12,steps=4,initial=[1,0,0],fn=null){
 const path=curve(points,steps),v=[],f=[],len=path.length
 let axis=V(initial).normalize(),last
 for(let j=0;j<len;j++){
  const row=path[j],p=V(row),u=j/(len-1)
  const d=V(path[Math.min(j+1,len-1)]).sub(V(path[Math.max(j-1,0)])).normalize()
  if(last)axis.applyQuaternion(new Quaternion().setFromUnitVectors(last,d))
  axis.addScaledVector(d,-axis.dot(d))
  if(axis.length()<.01)axis.crossVectors(d,abs(d.y)<.9?V([0,1,0]):V([0,0,1]))
  axis.normalize();last=d
  const b=d.clone().cross(axis).normalize()
  for(let i=0;i<n;i++){
   const a=i*tau/n,x=cos(a)*Math.max(.055,row[3]),y=sin(a)*Math.max(.055,row[4]??row[3])
   const off=fn?fn(a,u,row):[x,y,0]
   v.push(p.clone().addScaledVector(axis,off[0]).addScaledVector(b,off[1]).addScaledVector(d,off[2]||0).toArray())
   if(j){let l=(j-1)*n+i,r=(j-1)*n+(i+1)%n; f.push([l,r,r+n,l+n])}
  }
 }
 for(let i=1;i<n-1;i++){f.push([0,i+1,i],[(len-1)*n,(len-1)*n+i,(len-1)*n+i+1])}
 mesh(v,f,color)
}
export function tube(points,radii,color,n=9,steps=4){
 sweep(points.map((p,i)=>[...p,Array.isArray(radii)?radii[i]:radii]),color,n,steps)
}
export function ball(c,r,col,n=16){
 if(typeof r==='number')r=[r,r,r]
 const m=Math.max(5,round(n*.6)),v=[],f=[]
 for(let j=0;j<=m;j++){
  let a=PI*(j/m-.5),s=cos(a)
  for(let i=0;i<n;i++){
   let b=i*tau/n
   v.push([c[0]+r[0]*s*sin(b),c[1]+r[1]*sin(a),c[2]+r[2]*s*cos(b)])
   if(j){let l=(j-1)*n+i,k=(j-1)*n+(i+1)%n;f.push([l,k,k+n,l+n])}
  }
 }
 mesh(v,f,col)
}
export function box(c,r,col){
 const v=[[-1,-1,-1],[1,-1,-1],[1,1,-1],[-1,1,-1],[-1,-1,1],[1,-1,1],[1,1,1],[-1,1,1]].map(a=>a.map((x,i)=>c[i]+x*r[i]/2))
 const faces=[[3,2,1,0],[4,5,6,7],[0,1,5,4],[1,2,6,5],[2,3,7,6],[3,0,4,7]]
 for(const face of faces)mesh(face.map(i=>v[i]),[[0,1,2,3]],col)
}
export const api={part,mesh,tube,ball,box,sweep,curve}
export function resolve(wardrobe){
 for(const {name,anchor,colors} of bins){
  if(!colors.size)continue
  const shoes=anchor==='shoes',id=body.jointNames.indexOf(anchor)
  if(!shoes&&id<0)throw Error(anchor)
  const inv=new Quaternion().fromArray(ref.rotations,4*id).normalize().multiply(new Quaternion().fromArray(m.rotations,4*id).normalize().invert())
  const center=V(J(anchor)),parts=[]
  for(const [color,p] of colors){
    if(!p.indices.length)continue
    const xyz=p.positions,pt=new Vector3()
    for(let i=0;i<xyz.length;i+=3){
     pt.fromArray(xyz,i)
     if(!shoes)pt.sub(center).applyQuaternion(inv).multiplyScalar(169/m.stature)
     const t=pt.toArray().map(x=>round(x*1000)/1000)
     xyz[i]=t[0];xyz[i+1]=t[1];xyz[i+2]=t[2]
    }
    parts.push(p)
  }
  const type=shoes?'projectShoes':'projectProp'
  const geometry={version:1,...(shoes?{closed:true}:{anchor}),parts}
  let total=parts.reduce((a,p)=>a+p.positions.length/3,0)
  console.log(name,anchor,total,parts.length)
  const g=addGarment(wardrobe,type,{geometry,name})
  for(const [color,p] of colors){
    if(!g.regions[p.region])continue
    let mat=g.regions[p.region].material
    mat.color=color;mat.roughness=/Silver|Chain|Halo|Clasp|Hardware/i.test(name)?.27:.6
  }
  g.regions.whole.material.color=colors.keys().next().value
 }
}

