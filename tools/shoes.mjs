// ProjectShoes design in the native Humanoit shoeFit frame, mm.
// The two orthographic drawings determine the sneaker outline. Fit the
// last around the Anime preset's ball/ankle axis before mirroring.
export function shoes({part,mesh,tube,ball}) {
  part('Lilac high tops','shoes')
  const leather='#FCF9FF', chalk='#F4EFFD', meshWhite='#EBE4F6', milk='#FFFDFF',
    thread='#B59CCD', ink='#70538D', trim='#CBB3EC', accent='#A774D2',
    deep='#8561AE', tread='#B8A1D9', ice='#DDCEF4', rim='#E8DFFA', liner='#755094'
  const pi=Math.PI,{sin,cos,max,min}=Math
  const clamp=x=>min(1,max(0,x)), mix=(a,b,t)=>a+(b-a)*t
  const xyz=(a,b,t)=>a.map((x,i)=>mix(x,b[i],t))
  const samples=(n,fn)=>Array.from({length:n+1},(_,i)=>fn(i/n,i))
  function patch(color,nu,nv,point,flip=false){
    const vertices=[],faces=[]
    for(let j=0;j<=nv;j++)for(let i=0;i<=nu;i++){
      const q=vertices.push(point(i/nu,j/nv,i,j))-1
      if(i&&j){
        const f=[q-nu-2,q-nu-1,q,q-1]
        faces.push(flip?f.reverse():f)
      }
    }
    mesh(vertices,faces,color)
  }
  function rail(knots){
    const m=knots.map((row,i)=>row.map((x,j)=>{
      const a=knots[i-1],b=knots[i+1]
      const u=a&&(x-a[j])/(row[0]-a[0]),v=b&&(b[j]-x)/(b[0]-row[0])
      return !a?v:!b?u:u*v>0?2*u*v/(u+v):0
    }))
    return z=>{
      const k=max(0,min(knots.length-2,knots.findLastIndex(q=>z>=q[0])))
      const a=knots[k],b=knots[k+1],d=b[0]-a[0],t=clamp((z-a[0])/d),s=1-t
      return a.map((x,j)=>mix(x,b[j],t*t*(3-2*t))+d*t*s*(s*m[k][j]-t*m[k+1][j]))
    }
  }
  // z, lateral centre, half breadth, upper height, opening half gap, welt, outsole
  const rows=[
    [-56,3,5,79,0,13,-21],[-54,3,15,92,0,13,-24],[-49,3,25,104,0,13,-27],
    [-44,3,30,105,12,13,-29],[-35,3,36,102,24,13,-31],[-22,3,40,96,31,13,-31],
    [-5,3,42,90,34,12,-31],[9,4,43,89,34,11,-31],[23,5,44,95,30,10,-29],
    [31,6,44.5,101,23,8,-22],[38,7,45.5,104,12,7,-19],[44,8,46,101,0,6,-20],
    [55,9,47,90,0,5,-26],[68,10,48,75,0,4,-30],[85,10.5,49,61,0,3,-31],
    [109,8,50,47,0,2,-31],[125,5.5,50.5,40,0,2,-31],[140,3,49.5,35,0,3,-31],
    [155,0,46,31,0,5,-30],[171,-4,39,29,0,8,-25],[181,-6,32,28,0,10,-20],
    [189,-8,23.5,26,0,11,-15],[195,-9,13.5,23,0,13,-10],[197,-9.5,6,19,0,14,-7]]
  const last=rail(rows),sides=[-1,1]
  const zs=[rows[0][0]]
  for(let i=1;i<rows.length;i++){
    const a=rows[i-1][0],b=rows[i][0],n=Math.ceil((b-a)/4.7)
    for(let j=1;j<=n;j++)zs.push(mix(a,b,j/n))
  }
  const top=(z,u,s,off=0)=>{
    const [,x,w,h,g,b]=last(z),a=pi*u/2
    return [x+s*(g+(w-g+off)*Math.pow(max(0,cos(a)),.94)),b-2+(h-b+2+off)*Math.pow(sin(a),.78),z]
  }
  for(const s of sides){
    patch(meshWhite,15,zs.length-1,(u,v,i,j)=>top(zs[j],u,s),s<0)
    // Turn the rim down inside the collar and model a separate rolled binding.
    const lip=(z,t)=>{
      const [,x,w,h,g]=last(z)
      return [x+s*(g+2.5*t),h-29*t,z]
    }
    patch(liner,3,28,(u,v)=>lip(mix(-49,44,v),u),s<0)
    tube(samples(30,t=>lip(mix(-49,44,t),0)),3.4,deep,9,1)
    tube(samples(27,t=>top(mix(-49,43,t),.76,s,1.2)),1.25,trim,8,1)
    function panel(c,a,b,f,g,off,grain=4){
      const n=Math.max(6,Math.ceil((b-a)/3.8))
      const p=(t,u)=>{const z=mix(a,b,t);return top(z,mix(f(t,z),g(t,z),u),s,off)}
      patch(c,grain,n,(u,v)=>p(v,u),s<0)
      return p
    }
    const collar=panel(leather,-55,36, t=>.4+.14*t,()=>1,1.25)
    const heel=panel(chalk,-55,39,()=>.02,t=>.49-.38*t**3,1.3)
    const eyestay=panel(leather,30,130,t=>.33+.09*sin(3.8*t),t=>.916-.055*t,2,7)
    const toe=panel(leather,123,197,()=>.01,t=>.3+.18*t+.52*t**5,1.65)
    const edge=(p,u,r=.82,c=thread,n=26)=>tube(samples(n,t=>p(t,u)),r,c,7,1)
    edge(collar,0);edge(heel,1);edge(eyestay,1,.95);edge(eyestay,0,.8);edge(toe,1,.85)
    edge(toe,.89,.38,trim);edge(heel,.9,.38,trim);edge(eyestay,.08,.42,trim)
    // Raised, tapered lilac lightning inlay around the rear quarter.
    const flash=panel(ice,-55,83,t=>.34-.14*t-.092*sin(t*pi),t=>.415+.014*sin(pi*t)-.21*t**1.4,2.95)
    edge(flash,0,.6,deep);edge(flash,1,.54,thread)
    const stripe=(t,u)=>top(mix(78,124,t)+mix(-10,5,u),mix(.015,.39,u),s,2.7)
    patch(chalk,7,12,(u,t)=>stripe(t,u),s<0)
    for(const t of [0,1])tube(samples(11,u=>stripe(t,u)),.72,thread,7,1)
    const diamond=[[59,.374],[39,.205],[59,.071],[79,.22],[59,.374]]
    patch(leather,12,12,(u,v)=>{
      const [z,k]=xyz(xyz(diamond[2],diamond[1],u),xyz(diamond[3],diamond[0],u),v)
      return top(z,k,s,3.86)
    },s<0)
    for(let i=0;i<4;i++){
      tube(samples(7,t=>{const [z,u]=xyz(diamond[i],diamond[i+1],t); return top(z,u,s,4.02)}),1.15,ice,7,1)
    }
  }
  for(const z of [-56,197]){
    const [,x,w,h,g,b]=last(z)
    const pts=samples(30,t=>top(z,1-Math.abs(2*t-1),Math.sign(t-.5)||1))
    const base=pts.push([x,b-2,z])-1
    const faces=samples(29,(_,i)=>z<0?[base,i,i+1]:[base,i+1,i])
    mesh(pts,faces,chalk)
  }
  // Multi-density cupsole. Seat the upper into a grooved return. A cut-out
  // under the instep and upturned front separate heel and forefoot pads.
  const soleLevels=[
    [0,-.955],[.038,-.995],[.11,-1],[.153,-.977],[.182,-.985],
    [.24,-1.01],[.42,-1.035],[.69,-1.04],[.82,-1.003],[.94,-.946],[1,-.91]]
  function sole(z,s,i){
    const [,x,w,h,g,b,y]=last(z),[a,k]=soleLevels[i]
    return [x-s*(w+5)*k,mix(b+1,y+4,a),z+((z-70)/127)**5*3]
  }
  for(const s of sides){
    for(const [from,to,c] of [[0,2,milk],[2,4,thread],[4,8,chalk],[8,10,tread]]){
      patch(c,to-from,zs.length-1,(_,v,i,j)=>sole(zs[j],s,from+i),s>0)
    }
  }
  // Raised heel counter and joined grooves, following the shape of the midsole.
  for(const s of sides) {
    const sidewall=(z,k,raise)=>{
      const i=Math.floor(k),q=xyz(sole(z,s,i),sole(z,s,i+1),k-i)
      q[0]+=s*raise
      return q
    }
    for(const [a,b] of [[-44,-22],[-20,11],[13,28]]){
       const frame=(u,t)=>sidewall(mix(a,b,u)-3.1*t,5.9+1.95*t,1+1.85*sin(u*pi)*sin(t*pi))
       patch(ice,14,4,frame,s>0)
       tube(samples(13,u=>frame(u,.02)),.74,thread,7,1)
       tube(samples(6,t=>frame(.98,t)),.64,thread,7,1)
    }
    tube(samples(20,t=>sidewall(53+52*t,6.6+1.15*cos(pi*t),.9)),.84,ice,7,1)
  }
  for(const i of [0,10]){
    patch(i===0?meshWhite:tread,2,zs.length-1,(u,v,k,j)=>xyz(sole(zs[j],-1,i),sole(zs[j],1,i),u),i===0)
  }
  for(const z of [-56,197]){
    for(const [from,to,c] of [[0,2,milk],[2,4,thread],[4,8,chalk],[8,10,tread]]){
      patch(c,2,to-from,(u,v,i,j)=>xyz(sole(z,-1,j+from),sole(z,1,j+from),u),z>0)
    }
  }
  // Sectioned traction blocks. Flex grooves run across the sole.
  for(const [a,b] of [[-51,-39],[-37,-24],[-22,-8],[-6,9],[11,23],[25,35],[39,52],[54,68],
                        [70,82],[84,96],[98,110],[112,123],[125,137],[139,151],[153,165],[167,178],[180,189],[191,196]]){
    const point=(u,t,q)=>{
      const z=mix(a,b,t),[,x,w,h,g,m,y]=last(z)
      return [x+(u-.5)*2*(w+4)*mix(.96,.912,q),y+6.3*(1-q),z+((z-70)/127)**5*3]
    }
    patch(tread,2,3,(u,v)=>point(u,v,1))
    for(const k of [0,1]){
      patch(tread,1,3,(u,v)=>point(k,v,u),k===1)
      patch(tread,2,1,(u,v)=>point(u,k,v),k===1)
    }
  }
  // The toe bumper wraps back from the front of the lifted outsole.
  for(const s of sides)patch(trim,12,8,(u,v)=>{
    const t=(1-v),a=1.3*u*(1+.4*t),z=197-9*max(0,a-1)
    const i=Math.floor(mix(9,0,v)),q=xyz(sole(z,s,i),sole(z,s,i+1),mix(9,0,v)-i)
    const x=mix(last(z)[1],q[0],min(1,a))
    return [x,q[1],q[2]+.78]
  },s<0)
  // Quilted tongue extends under the laces, then rolls away from the ankle.
  const tongueRail=rail([[35,131,24],[39,126,28],[44,109,30],[57,91,31],[80,66,29],[109,47,25],[121,35,24]])
  const tongue=(z,f,o=0)=>{
    const [,x]=last(z),[,h,w]=tongueRail(z)
    return [x+f*w,h+o+1-5.4*f*f,z-3.5*f*f+o*.64]
  }
  patch(leather,12,26,(u,v)=>tongue(mix(35,121,v),2*u-1),true)
  patch(ice,12,26,(u,v)=>tongue(mix(35,121,v),2*u-1,-4),false)
  for(const s of sides)tube(samples(28,t=>tongue(mix(35,119,t),s,-1.25)),3,trim,8,1)
  tube(samples(12,t=>tongue(35,2*t-1,-1.4)),3,ice,8,1)
  patch(leather,12,1,(u,v)=>tongue(35,2*u-1,-4+4*v))
  patch(trim,6,7,(u,v)=>tongue(36+8*v,.76*u-.38,1.3),true)
  patch(leather,5,5,(u,v)=>tongue(37.2+5.4*v,.64*u-.32,1.6),true)
  // Heel pull loop and leather backing.
  const rear=(u,v)=>[3+24*(u-.5),mix(18,89,v),-57.4+6.6*(u-.5)**2]
  patch(chalk,6,5,rear,true)
  for(const u of [0,1])tube(samples(7,v=>rear(u,v)),.74,thread,7,1)
  const loop=rail([[0,-58.5,52],[.46,-61,102],[.7,-58,110],[.89,-50,110],[1,-48,102]])
  const tab=(u,v)=>{const [,z,y]=loop(v);return [3+18*(u-.5),y,z+2*(u-.5)**2]}
  patch(accent,4,20,tab,true)
  for(const u of [0,1])tube(samples(20,v=>tab(u,v)),1.15,deep,7,1)
  // Metal eyelets bed into the padded facing, followed by six crossed
  // rows of cord. Alternate the over/under register at each crossing.
  const holes=[46,58,72,87,103,119]
  const ringPos=(z,s)=>top(z,.657,s,4.5)
  for(const z of holes)for(const s of sides){
    const ring=samples(16,t=>top(z+3.9*cos(2*pi*t),.657+.051*sin(2*pi*t),s,4.5))
    tube(ring,1.28,ink,7,1)
    tube(ring.map(([x,y,z])=>[x+s*.45,y+.57,z+.28]),.74,ice,6,1)
  }
  function lace(a,b,s,h){
    const from=ringPos(a,s),to=ringPos(b,-s)
    const pts=samples(16,t=>{
      const [x,y,z]=xyz(from,to,t),[,cx,w,hh]=last(z)
      const fl=Math.min(.993,Math.abs(x-cx)/w)
      const surface=top(z,Math.acos(fl**(1/.94))*2/pi,s)[1]
      const pillow=tongue(z,(x-cx)/tongueRail(z)[2])[1]
      const arc=sin(t*pi)
      return [x,mix(y,max(surface+2.9,pillow+2.3),Math.pow(arc,.57))+h*arc**4,z+.6*arc]
    })
    tube(pts,2.36,milk,9,1)
  }
  lace(119,119,1,0)
  for(let i=0;i<holes.length-1;i++)for(const s of sides)lace(holes[i],holes[i+1],s,s>0?4.9:0)
  const knot=[8,109,53]
  for(const s of sides){
    const p=(x,y,z)=>[8+x*s,y,z]
    tube([ringPos(46,s),p(19,103,52),p(9,109,53),knot],2.4,milk,8,3)
    tube([knot,p(15,116,53),p(30,116,45),p(34,110,43),p(30,106,47),p(19,107,52),knot],2.25,milk,9,4)
    tube([knot,p(14,101,57),p(25,96,61),p(30,87,68),p(30,78,78)],2.05,milk,9,4)
    tube([p(30,79,77),p(30,75,82)],2.12,trim,8,1)
  }
  ball(knot,[6,5.6,4.8],milk,14)
}
