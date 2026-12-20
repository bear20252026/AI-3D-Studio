// Dynamic, two-sided garment/appendage contacts for a layered character.
// Units are metres. Inputs are CURRENT skinned positions, not sample indices.
// +D is local dorsal. Every triangle contributes its complete XY footprint.
// No global scene, animation clip, engine, file or clock dependency.
const {min,max,floor,abs,hypot,exp}=Math
const labels=['hair','cloth','hair','wing','tail','hair']
const mass=[1,.055,.82,.31,.23,1] // inverse masses
const order=[1,0,2,3,4,5]
const pair=(i,j)=>['hair','wing','tail','cloth'].filter(x=>x===labels[i]||x===labels[j]).join('-')
const pairs=['hair-wing','hair-tail','hair-cloth','wing-tail','wing-cloth','tail-cloth']
export function partition(name,rest,t){
 const n=rest.length/3,k=new Uint8Array(n)
 if(name.includes('Wing'))return k.fill(3)
 if(name.includes('Tail'))return k.fill(4)
 if(/^Halo/.test(name))return k
 if(!/^Silk/.test(name))return /skirt|Amethyst|Bomber|high tops/.test(name)?k.fill(1):null
 if(/Waterfall|Cascades/.test(name))return k.fill(5)
 if(/Fringe/.test(name))return k
 // Preserve the side of each connected lock under head rotation.
 const root=Int32Array.from({length:n},(_,i)=>i)
 function find(x){while(root[x]!==x)x=root[x]=root[root[x]];return x}
 for(let j=0;j<t.length;j+=3){
   const a=find(t[j]);root[find(t[j+1])]=a;root[find(t[j+2])]=a
 }
 const low=new Float32Array(n).fill(Infinity),z=new Float32Array(n)
 for(let i=0;i<n;i++){
   const j=find(i)
   if(low[j]>rest[i*3+1]){low[j]=rest[i*3+1];z[j]=rest[i*3+2]}
 }
 for(let i=0;i<n;i++)k[i]=z[find(i)]>.09||low[find(i)]>1.415?0:2
 return k
}
export function createContacts(targets,{cell=.009,clearance=.0025,partitioner=partition}={}){
 if(!(cell>=.003&&cell<.08&&clearance>=.0001))throw RangeError('Invalid length')
 const data=[],layer=labels.map(()=>[])
 const F=n=>new Float32Array(n)
 for(const [name,a] of targets){
   const p=a.p,rest=a.rest,t=a.index??a.g.index.array
   const k=partitioner(name,rest,t)
   if(!k)continue
   if(p.length!==rest.length||k.length*3!==p.length||!t.length)throw Error('Invalid topology '+name)
   const n=k.length,idx=labels.map(()=>[]),o={p,k,name,rest,n,x:F(n),y:F(n),z:F(n),xl:F(n),xh:F(n),yl:F(n),yh:F(n),delta:F(n),previous:F(n)}
   for(let i=0;i<n;i++)idx[k[i]].push(i)
   for(let j=0;j<t.length;j+=3)if(k[t[j]]!==k[t[j+1]]||k[t[j]]!==k[t[j+2]])throw Error('Split triangle '+name)
   for(let j=0;j<idx.length;j++)if(idx[j].length)layer[j].push([o,Uint32Array.from(idx[j])])
   data.push({...o,t})
 }
 let W,H,N,fields,ready=false
 function allocate(w,h){
   W=w;H=h;N=w*h
   if(N>2000000)throw RangeError('Implausible local size; verify metres and root transform')
   fields=labels.map(()=>({lo:F(N),hi:F(N),plus:F(N),minus:F(N),guard:F(N),history:F(N)}))
 }
 // Compute each vertex's incident triangles' conservative projected support.
 // Substitution of a representative point here would miss edge/edge crossings.
 function support(o,ox,oy){
   const {n,x,y,xl,xh,yl,yh,t}=o
   for(let j=0;j<n;j++){
     const u=x[j]=x[j]/cell+ox,v=y[j]=y[j]/cell+oy
     xl[j]=xh[j]=floor(u);yl[j]=yh[j]=floor(v)
   }
   for(let j=0;j<t.length;j+=3){
     const a=t[j],b=t[j+1],c=t[j+2]
     const l=floor(min(x[a],x[b],x[c])),r=floor(max(x[a],x[b],x[c]))
     const u=floor(min(y[a],y[b],y[c])),d=floor(max(y[a],y[b],y[c]))
     xl[a]=min(xl[a],l);xl[b]=min(xl[b],l);xl[c]=min(xl[c],l)
     xh[a]=max(xh[a],r);xh[b]=max(xh[b],r);xh[c]=max(xh[c],r)
     yl[a]=min(yl[a],u);yl[b]=min(yl[b],u);yl[c]=min(yl[c],u)
     yh[a]=max(yh[a],d);yh[b]=max(yh[b],d);yh[c]=max(yh[c],d)
   }
 }
 function envelope(j){
   const {lo,hi}=fields[j];lo.fill(Infinity);hi.fill(-Infinity)
   for(const [o,ids] of layer[j]){
     const {xl,xh,yl,yh,z,delta}=o
     for(let k=0;k<ids.length;k++){
       const i=ids[k],d=z[i]+delta[i]
       for(let y=yl[i];y<=yh[i];y++)for(let b=y*W+xl[i],end=y*W+xh[i];b<=end;b++){
         if(d<lo[b])lo[b]=d
         if(d>hi[b])hi[b]=d
       }
     }
   }
 }
 // Smooth spatial falloff: two chamfer sweeps spread a bound over adjacent
 // cells, never reducing an existing contact. Coordinates remain continuous.
 function spread(f,slope){
   const s=slope*cell,q=s*1.4142
   for(let b=W+1;b<N-W-1;b++)f[b]=max(f[b],f[b-1]-s,f[b-W]-s,f[b-W-1]-q,f[b-W+1]-q)
   for(let b=N-W-2;b>=W+1;b--)f[b]=max(f[b],f[b+1]-s,f[b+W]-s,f[b+W+1]-q,f[b+W-1]-q)
 }
 function value(f,x,y){
   const i=floor(x),j=floor(y),t=x-i,u=y-j,k=j*W+i
   return (f[k]*(1-t)+f[k+1]*t)*(1-u)+(f[k+W]*(1-t)+f[k+W+1]*t)*u
 }
 function step(local,dt=1/60){
   if(!(dt>0&&Number.isFinite(dt)&&local.length===16))throw Error('Positive dt and rigid world-to-chest matrix required')
   const e=local
   let x0=Infinity,x1=-Infinity,y0=Infinity,y1=-Infinity
   const relax=ready?exp(-dt/.087):0
   for(const o of data){
     const {p,n,x,y,z,delta,previous}=o
     for(let i=0,t=0;i<n;i++,t+=3){
       const a=p[t],b=p[t+1],c=p[t+2]
       const u=x[i]=e[0]*a+e[4]*b+e[8]*c+e[12]
       const v=y[i]=e[1]*a+e[5]*b+e[9]*c+e[13]
       z[i]=-(e[2]*a+e[6]*b+e[10]*c+e[14])
       x0=min(x0,u);x1=max(x1,u);y0=min(y0,v);y1=max(y1,v)
       delta[i]=previous[i]*relax
     }
   }
   if(!Number.isFinite(x0+x1+y0+y1))throw Error('Invalid pose')
   const ox=5-floor(x0/cell),oy=5-floor(y0/cell),w=ox+6+floor(x1/cell),h=oy+6+floor(y1/cell)
   if(!W||W<w||H<h)allocate(max(W||0,w+12),max(H||0,h+12))
   for(const o of data)support(o,ox,oy)
   const impulses=Object.fromEntries(pairs.map(k=>[k,{cells:0,a:0,b:0}]))
   for(let i=0;i<6;i++){envelope(i);fields[i].plus.fill(0);fields[i].minus.fill(0)}
   // Position-based contact impulses. C>=0. Two finite inverse masses,
   // never treat the coat, hair, membranes or tail as an infinite-mass wall.
   for(let i=0;i<6;i++)for(let j=i+1;j<6;j++){
     if(labels[i]===labels[j])continue
     const a=fields[i],b=fields[j],row=impulses[pair(i,j)],w=mass[i]+mass[j]
     for(let k=0;k<N;k++){
       const overlap=a.hi[k]+clearance-b.lo[k]
       if(!(overlap>0))continue
       const da=min(overlap*mass[i]/w,i===1?.0035:.024),db=min(overlap*mass[j]/w,j===1?.0035:.024)
       a.minus[k]=max(a.minus[k],da);b.plus[k]=max(b.plus[k],db)
       row.cells++;row.a=max(row.a,da);row.b=max(row.b,db)
     }
   }
   const moved={},drivers={}
   for(let j=0;j<6;j++){
     const {plus,minus}=fields[j]
     spread(plus,.21);spread(minus,.21)
     const limit=j===1?.0055:.048
     for(const [o,ids] of layer[j]){
       const {x,y,delta}=o
       for(const i of ids){
         const change=value(plus,x[i],y[i])-value(minus,x[i],y[i])
         delta[i]=max(-max(limit,-delta[i]),min(max(limit,delta[i]),delta[i]+change))
       }
     }
   }
   // Reconcile multi-contact conflicts. Ordered residual projection gives
   // a strictly positive gap even at discontinuous pose changes.
   const done=[],ramp=[null,null,null,new Float32Array(N),new Float32Array(N)]
   for(const j of order){
     if(done.length){
       const f=fields[j].guard;f.fill(0)
       // Anticipatory clearance slopes across the silhouettes so a new
       // wing or scale entering the column cannot switch on at full depth.
       if(j===5)for(const l of [3,4]){ramp[l].set(fields[l].hi);spread(ramp[l],l===3?.98:1.75)}
       const sign=j===0?-1:1
       for(const [o,ids] of layer[j]){
         const {xl,xh,yl,yh,x,y,z,delta}=o
         for(let k=0;k<ids.length;k++){
           const i=ids[k]
           let bound=-Infinity,from=-1
           const depth=Math.min(1,Math.max(0,(z[i]-.165)/.085))
           const anticipate=z[i]-clearance+.040*depth*depth*(3-2*depth)
           for(let b=0;b<done.length;b++){
             const l=done[b]
             if(labels[l]===labels[j])continue
             const arr=sign>0?fields[l].hi:fields[l].lo
             for(let v=yl[i];v<=yh[i];v++)for(let p=v*W+xl[i],end=v*W+xh[i];p<=end;p++){
               let candidate=sign*arr[p]
               if(j===5&&ramp[l])candidate=max(candidate,min(anticipate,ramp[l][p]))
               if(candidate>bound){bound=candidate;from=l}
             }
           }
           const push=bound+clearance-sign*(z[i]+delta[i])
           if(push>0){
             if(!drivers[j]||drivers[j].push<push)drivers[j]={from,push,point:[(x[i]-ox)*cell,(y[i]-oy)*cell,z[i]],bound}
             const t=floor(x[i])+W*floor(y[i])
             f[t]=max(f[t],push);f[t+1]=max(f[t+1],push);f[t+W]=max(f[t+W],push);f[t+W+1]=max(f[t+W+1],push)
           }
         }
       }
       spread(f,j===4?.38:j===3?.50:.63)
       for(const [o,ids] of layer[j])for(const i of ids)o.delta[i]+=sign*value(f,o.x[i],o.y[i])
     }
     envelope(j);done.push(j)
   }
   let residual=0
   for(let i=0;i<6;i++)for(let j=i+1;j<6;j++)if(labels[i]!==labels[j]){
     const a=fields[i].hi,b=fields[j].lo
     for(let k=0;k<N;k++)residual=max(residual,a[k]+clearance-b[k])
   }
   for(const {name,p,n,previous,delta} of data){
     let peak=0
     for(let i=0,t=0;i<n;i++,t+=3){
       const v=delta[i];peak=max(peak,abs(v))
       p[t]-=e[2]*v;p[t+1]-=e[6]*v;p[t+2]-=e[10]*v
       previous[i]=v
     }
     moved[name]=Math.round(peak*10000)/10
   }
   ready=true
   return {impulses,moved,drivers,residualMm:residual*1000}
 }
 return {step,reset(){ready=false;for(const o of data)o.previous.fill(0)}}
}
