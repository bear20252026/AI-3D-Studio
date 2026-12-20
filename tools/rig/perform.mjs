// Operates only on a freshly loaded original Humanoit QA scene.
// All coordinates here are metres. Never write a custom schema to the project.
export default async function prepare({rig,cloth,cues}){
 const c=window.humanoit,s=c.stage,r=s.renderer,gl=r.getContext(),debug=gl.getExtension('WEBGL_debug_renderer_info')
 const gpu=debug&&gl.getParameter(debug.UNMASKED_RENDERER_WEBGL)
 if(!s.figure.animeFaceActive||c.s.look.renderStyle!=='anime'||c.s.look.shade!=='studio'||gl.isContextLost()||/swiftshader|llvmpipe|software adapter/i.test(gpu))throw Error('Full Anime GPU required')
 const moduleText=await (await fetch('/src/studio/stage.js')).text()
 const three=moduleText.match(/import\s+\*\s+as\s+T\s+from\s+["']([^"']+)["']/)?.[1]
 if(!three?.startsWith('/node_modules/'))throw Error('Unable to resolve original Three module')
 const {Bone,Skeleton,Vector3:V,Matrix4:M,Quaternion:Q}=await import(three)
 const {calculate}=await import('/src/app/models.js')
 const {meshPattern}=await import('/src/clothing/pattern.js')
 const {patternSurface,measurePattern}=await import('/src/clothing/loose.js')
 const {displayMesh}=await import('/src/clothing/loose-surface.js')
 const {bodyColliders}=await import('/src/clothing/cloth-contact.js')
 const item=c.s.wardrobe.items.find(i=>i.type==='skirt'),pattern=meshPattern(item.pattern,{body:c.body,frame:c.model,item,layer:0})
 const fabric=patternSurface(pattern,item),display=displayMesh(fabric,pattern)
 const base={joints:c.model.joints.slice(),rotations:c.model.rotations.slice()},targets=new Map()
 const wear=new Set(c.s.wardrobe.items.map(o=>o.name))
 s.scene.updateMatrixWorld(true)
 s.scene.traverse(o=>{
   if(!o.isMesh||!wear.has(o.name))return
   if(!o.matrixWorld.equals(new M()))throw Error('Local transform '+o.name)
   const g=o.geometry,attr=g.attributes.position
   targets.set(o.name,{o,g,attr,name:o.name,p:attr.array,rest:attr.array.slice()})
 })
 if(targets.size!==24||display.attrs.position.length!==targets.get(item.name).p.length)throw Error('Unexpected surface count')
 const mat=(m,j)=>{
   const n=c.body.jointNames.indexOf(j)
   if(n<0)throw Error(j)
   const q=new Q().fromArray(m.rotations,n*4).multiply(new Q().fromArray(base.rotations,n*4).invert()).normalize()
   const d=new V().fromArray(m.joints,3*n).sub(new V().fromArray(base.joints,3*n).applyQuaternion(q))
   return new M().makeRotationFromQuaternion(q).setPosition(d)
 }
 const chains=[rig.locks,rig.tail,...rig.wings].map(({bones:keys,anchor})=>{
   const bones=keys.map(b=>Object.assign(new Bone(),{name:b.name}))
   for(const [j,b] of keys.entries()){
     const node=bones[j];node.position.fromArray(b.at)
     if(b.parent>=0){bones[b.parent].add(node);node.position.sub(new V(...keys[b.parent].at))}
   }
   const root=bones[0];root.updateMatrixWorld(true)
   const skel=new Skeleton(bones)
   root.matrixAutoUpdate=false
   return {keys,skel,anchor,step(k,m){
     for(const [i,b] of keys.entries()){
       if(b.pos)bones[i].position.fromArray(b.pos,k*3)
       if(b.rot)bones[i].quaternion.fromArray(b.rot,k*4).normalize()
     }
     root.updateMatrix();root.matrix.premultiply(mat(m,anchor));root.updateMatrixWorld(true);skel.update()
     if(!skel.boneMatrices.every(Number.isFinite))throw Error('Invalid palette '+anchor)
   }}
 })
 function nearest(a,x,y,z,count,mask){
   const ds=new Float64Array(count).fill(Infinity),ids=new Int32Array(count)
   for(let i=0;i<a.length;i+=3){
     if(mask&&!mask[i/3])continue
     const d=(a[i]-x)**2+(a[i+1]-y)**2+(a[i+2]-z)**2
     if(d>=ds[count-1])continue
     let j=count-1
     for(;j>0&&ds[j-1]>d;j--){ds[j]=ds[j-1];ids[j]=ids[j-1]}
     ds[j]=d;ids[j]=i/3
   }
   return {ids,ds}
 }
 function skin(mesh,idx){
   const {rest}=mesh,{keys}=chains[idx],hair=rig.locks
   const ids=new Uint16Array(rest.length/3*4),w=new Float32Array(ids.length)
   const mask=idx===0?Uint8Array.from({length:hair.guide.length/3},(_,i)=>hair.labels[Math.floor(i/24)]===mesh.name):null
   for(let i=0,t=0;i<rest.length;i+=3,t+=4){
     const x=rest[i],y=rest[i+1],z=rest[i+2]
     if(idx===0){
       const nb=nearest(hair.guide,x,y,z,5,mask),votes=new Float64Array(keys.length)
       for(let a=0;a<5;a++){
         const influence=1/(nb.ds[a]+.000068)**2
         for(let j=nb.ids[a]*4;j<nb.ids[a]*4+4;j++)votes[hair.indices[j]]+=influence*hair.weights[j]
       }
       const order=Array.from(votes.keys()).slice(1).sort((a,b)=>votes[b]-votes[a]).slice(0,3)
       const total=order.reduce((a,b)=>a+votes[b],votes[0])
       if(!total)throw Error('Hair weights '+mesh.name)
       // Root falloff. Leave the scalp fitted; short wisps have less leverage.
       const smooth=u=>(u=Math.max(0,Math.min(1,u)))*u*(3-2*u)
       const crown=mesh.name.endsWith('Crown'),fringe=mesh.name.endsWith('Fringe')
       const flex=crown?.064*smooth((1.61-y)/.147):
         fringe?.145*smooth((1.671-y)/.14)+.18*smooth((y-1.706)/.052):
         (z>.053?.52:1)*smooth((1.584-y)/.34)
       w[t]=1
       for(let j=0;j<3;j++){ids[t+j+1]=order[j];w[t+j+1]=flex*votes[order[j]]/total;w[t]-=w[t+j+1]}
     }else if(idx>=2){
       // The leading edge and the three rays delimit adjacent panels.
       // Slice each ray at this height and interpolate its two joint weights.
       const smooth=t=>(t=Math.max(0,Math.min(1,t)))*t*(3-2*t)
       const ribs=[[3,2,1,0],[3,4,5,6],[3,7,8,9],[3,10,11,12]]
       const at=ribs.map((ray,r)=>{
         let j=0
         while(j<2&&y<keys[ray[j+1]].at[1])j++
         const i0=ray[j],i1=ray[j+1],a=keys[i0].at,b=keys[i1].at
         const f=Math.max(0,Math.min(1,(a[1]-y)/(a[1]-b[1])))
         return {x:Math.abs(a[0]*(1-f)+b[0]*f),f,i0,i1}
       })
       let ray=0
       while(ray<2&&Math.abs(x)>at[ray+1].x)ray++
       const l=at[ray],b=at[ray+1],u=smooth((Math.abs(x)-l.x)/Math.max(.0001,b.x-l.x))
       ids.set([l.i0,l.i1,b.i0,b.i1],t)
       w.set([(1-u)*(1-l.f),(1-u)*l.f,u*(1-b.f),u*b.f],t)
     }else{
       let best=Infinity
       for(let j=0;j<keys.length-1;j++){
         const [u,v,h]=keys[j].at,[a,b,f]=keys[j+1].at,dx=a-u,dy=idx===1?b-v:0,dz=idx===1?f-h:0
         const l=Math.max(0,Math.min(1,((x-u)*dx+(y-v)*dy+(z-h)*dz)/(dx*dx+dy*dy+dz*dz)))
         const d=(x-u-dx*l)**2+(idx===1?(y-v-dy*l)**2+(z-h-dz*l)**2:0)
         if(d>=best)continue
         best=d;ids[t]=j;ids[t+1]=j+1;w[t+1]=l;w[t]=1-l
       }
     }
   }
   Object.assign(mesh,{idx,ids,w,slots:4})
 }
 function deform({idx,ids,w,p,rest}){
   const a=chains[idx].skel.boneMatrices
   for(let i=0,t=0;i<p.length;i+=3,t+=4){
     const x=rest[i],y=rest[i+1],z=rest[i+2]
     let u=0,v=0,h=0
     for(let b=t;b<t+4;b++){
       if(!w[b])continue
       const j=ids[b]*16
       u+=w[b]*(a[j]*x+a[j+4]*y+a[j+8]*z+a[j+12])
       v+=w[b]*(a[j+1]*x+a[j+5]*y+a[j+9]*z+a[j+13])
       h+=w[b]*(a[j+2]*x+a[j+6]*y+a[j+10]*z+a[j+14])
     }
     p[i]=u;p[i+1]=v;p[i+2]=h
   }
 }
 const unpack=x=>new Float32Array(Uint8Array.from(atob(x),c=>c.charCodeAt(0)).buffer)
 for(const [name,part] of Object.entries(cloth)){
   const origin=part.origin=unpack(part.origin),n=origin.length,raw=unpack(part.keys),keys=part.keys=raw.slice()
   if(raw.length!==n*50)throw Error(name)
   // Preserve the authored puffy construction, transport animated NeDO
   // residuals about their mean drape with a 3-sample temporal filter.
   if(part.pose){
     const pose=unpack(part.pose)
     for(let j=0;j<n;j++){
       const D=k=>raw[((k+50)%50)*n+j]-pose[((k+50)%50)*n+j]
       let mean=0
       for(let i=0;i<50;i++)mean+=D(i)/50
       for(let i=0;i<50;i++)keys[i*n+j]=pose[i*n+j]+.5*D(i)+.25*(D(i-1)+D(i+1))-mean
     }
   }
   part.at=new Float32Array(n)
   part.sample=k=>{
     const t=k/3,i=Math.floor(t),a=t-i,b=1-a
     for(let j=0;j<n;j++)part.at[j]=keys[i*n+j]*b+keys[((i+1)%50)*n+j]*a
   }
 }
 function bindFabric(mesh,label){
   const {rest}=mesh,{origin}=cloth[label],slots=label==='skirt'?4:8
   const ids=new Uint16Array(rest.length/3*slots),w=new Float32Array(ids.length)
   for(let i=0,t=0;i<rest.length;i+=3,t+=slots){
     const {ids:nb,ds}=nearest(origin,rest[i],rest[i+1],rest[i+2],slots)
     let sum=0
     for(let a=0;a<slots;a++){ids[t+a]=nb[a];w[t+a]=1/(ds[a]+(slots===4?.000019:.00032))**1.4;sum+=w[t+a]}
     for(let a=0;a<slots;a++)w[t+a]/=sum
   }
   Object.assign(mesh,{label,ids,w,slots})
 }
 function follow({rest,p,label,slots,ids,w}){
   const {at,origin}=cloth[label]
   for(let i=0,t=0;i<rest.length;i+=3,t+=slots){
     for(let h=0;h<3;h++){
       let x=rest[i+h]
       for(let j=t;j<t+slots;j++){const b=ids[j]*3+h;x+=w[j]*(at[b]-origin[b])}
       p[i+h]=x
     }
   }
 }
 for(const [name,a] of targets){
   if(name.startsWith('Silk'))skin(a,0)
   else if(name.includes('Tail'))skin(a,1)
   else if(name.includes('Wing'))skin(a,name.endsWith('R')?2:3)
   else if(name.includes('piping'))bindFabric(a,'skirt')
   else if(/Glacier|Rosette/.test(name))bindFabric(a,'shell')
   else if(/Mock/.test(name))bindFabric(a,'knit')
   else if(/Sleeve/.test(name))bindFabric(a,name.endsWith('R')?'arm-1':'arm1')
   else if(/horn|ear|Halo/.test(name))a.anchor='head'
   else if(name.includes('belt'))a.anchor='spine_01'
   else if(name.includes('tops'))a.anchor='foot_l'
   else if(name!==item.name)throw Error('Unbound '+name)
 }
 const toB64=a=>{
   const bytes=new Uint8Array(a.buffer,a.byteOffset,a.byteLength)
   let s=''
   for(let i=0;i<bytes.length;i+=16384)s+=String.fromCharCode(...bytes.subarray(i,i+16384))
   return btoa(s)
 }
 window.binding=()=>Array.from(targets.values()).filter(a=>a.ids).map(({name,idx,ids,w,slots,label})=>({name,idx,label,slots,ids:toB64(ids),w:toB64(w)}))
 const before=new Map()
 window.perform=(k,angle,y,h,dx)=>{
   const cue=cues[k],m=calculate(c.body,{...c.s,angles:cue.angles,translations:cue.translations,head:{...c.s.head,rawExpression:cue.expression}})
   s.figure.update(m,s.pipeline.look)
   if(!s.figure.animeFaceActive)throw Error('Anime inactive')
   for(const ch of chains)ch.step(k,m)
   for(const part of Object.values(cloth))part.sample(k)
   fabric.positions.set(cloth.skirt.at)
   const tree=bodyColliders(c.body,m)[0].tree
   measurePattern(fabric,pattern.positions,tree);display.sync(tree,[])
   const delta={},movement={},v=new V()
   for(const [name,a] of targets){
     const {attr,p,g,rest,anchor}=a
     if(a.idx!==undefined)deform(a)
     else if(a.label)follow(a)
     else if(anchor){
       const A=mat(m,anchor),B=anchor==='foot_l'?mat(m,'foot_r'):A
       for(let i=0;i<p.length;i+=3)v.fromArray(rest,i).applyMatrix4(rest[i]>=0?A:B).toArray(p,i)
     }else for(const [key,values] of Object.entries(display.attrs)){
       if(key==='normal')continue
       const dest=g.attributes[key];dest.array.set(values);dest.needsUpdate=true
     }
     if(!p.every(Number.isFinite))throw Error('NaN '+name)
     attr.needsUpdate=true;g.computeVertexNormals();g.computeBoundingSphere()
     const prev=before.get(name)??p.slice(),A=mat(m,a.idx===undefined?'pelvis':chains[a.idx].anchor)
     let step=0,local=0
     for(let i=0;i<p.length;i+=3){
       const d=(p[i]-prev[i])**2+(p[i+1]-prev[i+1])**2+(p[i+2]-prev[i+2])**2
       if(d>step)step=d
       if(a.idx!==undefined){
         v.fromArray(rest,i).applyMatrix4(A)
         local=Math.max(local,(p[i]-v.x)**2+(p[i+1]-v.y)**2+(p[i+2]-v.z)**2)
       }
     }
     prev.set(p);before.set(name,prev);delta[name]=+(Math.sqrt(step)*1000).toFixed(3)
     if(a.idx!==undefined)movement[name]=+(Math.sqrt(local)*1000).toFixed(3)
   }
   const cam=s.camera,d=h/(2*Math.tan(cam.fov*Math.PI/360)),u=angle*Math.PI/180
   s.orbit.target.set(Math.cos(u)*dx,y,.02-Math.sin(u)*dx)
   cam.position.copy(s.orbit.target).add(new V(Math.sin(u)*d,0,Math.cos(u)*d))
   cam.lookAt(s.orbit.target);s.orbit.update();r.shadowMap.needsUpdate=true
   s.render({studioOnly:true})
   if(gl.isContextLost())throw Error('GPU context lost')
   const png=r.domElement.toDataURL('image/png').split(',')[1]
   return {k,delta,movement,png}
 }
 return {gpu,vertices:[...targets.values()].reduce((n,o)=>n+o.p.length/3,0),chains:chains.map(c=>c.keys.length),size:[r.domElement.width,r.domElement.height]}
}
