// Independent narrow phase. Count actual triangle pairs, including roots.
export function inspector(targets,THREE,MeshBVH){
 const identity=new THREE.Matrix4(),groups=['hair','wing','tail','cloth']
 const counts={},rows=[]
 function group(n){return /^Silk|^Halo/.test(n)?'hair':/Wing/.test(n)?'wing':/Tail/.test(n)?'tail':/Amethyst|Bomber|skirt|high tops/.test(n)?'cloth':null}
 for(const [n,a] of targets){
   const k=group(n)
   if(!k)continue
   const g=new THREE.BufferGeometry()
   g.setAttribute('position',new THREE.BufferAttribute(a.p,3))
   g.setIndex(new THREE.BufferAttribute(a.index??a.g.index.array,1))
   const bvh=new MeshBVH(g,{indirect:true,maxLeafTris:5,verbose:false})
   rows.push({k,n,bvh,g})
 }
 return function measure(details=false,firstOnly=false){
   let total=0
   const hits={},pairs={}
   for(let i=0;i<4;i++)for(let j=i+1;j<4;j++)pairs[groups[i]+'-'+groups[j]]=0
   for(const {bvh,g} of rows){bvh.refit();g.computeBoundingBox()}
   for(const a of rows)for(const b of rows){
     if(groups.indexOf(a.k)>=groups.indexOf(b.k)||!a.g.boundingBox.intersectsBox(b.g.boundingBox))continue
     let n=0
     a.bvh.bvhcast(b.bvh,identity,{intersectsTriangles:(x,y)=>{
       if(x.intersectsTriangle(y)){n++;if(firstOnly)return true}
       return false
     }})
     if(n){
       if(details)hits[a.n+' <> '+b.n]=n
       total+=n;pairs[a.k+'-'+b.k]+=n
     }
   }
   return {total,pairs,...(details?{hits}:{})}
 }
}
