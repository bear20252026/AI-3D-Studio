// Full-resolution indexed normals. Area weighting matches BufferGeometry.
export function normals(g){
 const {position,normal}=g.attributes
 if(!g.index||!normal||position.isInterleavedBufferAttribute||normal.isInterleavedBufferAttribute)return g.computeVertexNormals()
 const a=position.array,n=normal.array,t=g.index.array
 n.fill(0)
 for(let i=0;i<t.length;i+=3){
   const j=t[i]*3,k=t[i+1]*3,l=t[i+2]*3
   const A=a[k]-a[j],B=a[k+1]-a[j+1],C=a[k+2]-a[j+2],D=a[l]-a[j],E=a[l+1]-a[j+1],F=a[l+2]-a[j+2]
   const x=B*F-C*E,y=C*D-A*F,z=A*E-B*D
   n[j]+=x;n[k]+=x;n[l]+=x;n[j+1]+=y;n[k+1]+=y;n[l+1]+=y;n[j+2]+=z;n[k+2]+=z;n[l+2]+=z
 }
 for(let i=0;i<n.length;i+=3){
   const x=n[i],y=n[i+1],z=n[i+2],d=1/Math.sqrt(x*x+y*y+z*z||1)
   n[i]=x*d;n[i+1]=y*d;n[i+2]=z*d
 }
 normal.needsUpdate=true
}
// Approximate each horizontal section of the *posed full body* by its convex
// support planes. Keep the skirt and jacket outside them even during WS latency.
export function envelope(bind,size){
 const H=39,N=40,K=96,ref=.043*size,idx=[],sin=[],cos=[],planes=new Float32Array(H*N),radii=new Float32Array(H*K)
 const row=y=>(y/size-.59)*62
 for(let i=0;i<bind.length;i+=3)if(bind[i+1]<1.27*size&&bind[i+1]>.24*size&&Math.abs(bind[i])<(bind[i+1]>size*.98?.139:.181)*size)idx.push(i)
 for(let i=0;i<N;i++){sin.push(Math.sin(i*Math.PI*2/N));cos.push(Math.cos(i*Math.PI*2/N))}
 const factors=new Float32Array(K*N)
 for(let a=0;a<K;a++)for(let k=0;k<N;k++)factors[a*N+k]=1/Math.max(.01,Math.cos((a/K-k/N)*2*Math.PI))
 function update(body){
   planes.fill(.048*size)
   for(const i of idx){
     const h=Math.round(row(body[i+1]))
     if(h<0||h>=H)continue
     const x=body[i],z=body[i+2]-ref
     for(let k=0;k<N;k++){
       const j=h*N+k
       planes[j]=Math.max(planes[j],x*sin[k]+z*cos[k])
     }
   }
   for(let h=0;h<H;h++)for(let a=0;a<K;a++){
     let bound=5
     for(let k=0;k<N;k++){
       const j=h*N+k
       const hmax=Math.max(planes[j],planes[j-N]||0,planes[j+N]||0,planes[j+2*N]||0,planes[j-2*N]||0)
       bound=Math.min(bound,hmax*factors[a*N+k])
     }
     radii[h*K+a]=bound
   }
 }
 function wrap(p,pad){
   for(let j=0;j<p.length;j+=3){
     const h=row(p[j+1])
     if(h<0||h>H-1.01)continue
     const x=p[j],z=p[j+2]-ref,l=Math.sqrt(x*x+z*z),a=(Math.atan2(x,z)/(2*Math.PI)+1)*K%K
     const k=a|0,i=(h|0)*K+k,b=(h|0)*K+(k+1)%K
     const lo=radii[i]+(radii[b]-radii[i])*(a-k),hi=radii[i+K]+(radii[b+K]-radii[i+K])*(a-k)
     const limit=lo+(hi-lo)*(h%1)+pad*size
     // A soft minimum spacing prevents stacked trim from collapsing onto the
     // same depth as the jacket when contact projects several layers at once.
     const radius=l>limit+.018?l:limit+.006*Math.log1p(Math.exp((l-limit)/.006))
     if(l>=radius||l<.01)continue
     p[j]=x*radius/l;p[j+2]=ref+z*radius/l
   }
 }
 return {update,wrap}
}
