// Garment block in Humanoit world millimetres. All panels share the same
// section curves; trim and appliques are evaluated in their cloth coordinates.
export function couture({part, mesh, tube, ball, box,capture}) {
  const {sin,cos,abs,min,max,pow,PI,exp,sqrt,asin}=Math, tau=2*PI
  const silk='#fffaff', snow='#f8f4ff', seam='#bfa5e2',shade='#aa8dcf', lilac='#dfccf3'
  const ink='#392054', blackberry='#361963', plum='#49276d',knit='#543381'
  const grape='#9651ef', amethyst='#7134c3',lime='#edfc51'
  const silver='#ece4f9', gun='#8f7da7', onyx='#28183e'
  const clamp=(t,a=0,b=1)=>max(a,min(t,b))
  const mix=(a,b,t)=>a.map((x,i)=>x+(b[i]-x)*t)
  const add=(a,b)=>a.map((x,i)=>x+b[i])
  const bell=x=>exp(-x*x)
  const ray=(pts,r,col=seam,n=6)=>tube(pts,r,col,n,1)
  const trace=(fn,n=28)=>Array.from({length:n+1},(_,i)=>fn(i/n))
  const edge=(fn,r,col,n=28,s=6)=>ray(trace(fn,n),r,col,s)
  function patch(nx,ny,fn,col,flip=false,loop=false){
    const vs=[],fs=[],w=loop?nx:nx+1
    for(let j=0;j<=ny;j++)for(let i=0;i<w;i++){
      vs.push(fn(i/nx,j/ny))
      if(j&&(loop||i<nx)){
        const p=(j-1)*w+i,q=(j-1)*w+(i+1)%w
        fs.push(flip?[p,p+w,q+w,q]:[p,q,q+w,p+w])
      }
    }
    mesh(vs,fs,col)
  }
  // Spline cross sections [height, width, rear, front, centre, ...]
  const profile=rows=>y=>{
    let i=0
    while(i+2<rows.length&&rows[i+1][0]<y)i++
    const a=rows[i],b=rows[i+1],pre=rows[i-1]||a,post=rows[i+2]||b
    const d=b[0]-a[0],t=clamp((y-a[0])/d),w=1-t
    return a.map((v,k)=>v*w*w*(1+2*t)+b[k]*t*t*(1+2*w)+t*w*d*
      ((b[k]-pre[k])/(b[0]-pre[0])*w-(post[k]-v)/(post[0]-a[0])*t))
  }
  function ellipse(row,a,h=0,s=1,p=.78){
    const [y,r,b,f,c=0]=row,v=cos(a)
    return [s*(c+(r+h)*sin(a)),y,(b+f)*.5+((f-b)*.5+h)*Math.sign(v)*pow(abs(v),p)]
  }
  const byX=(row,x,p=.78)=>ellipse(row,asin(clamp(x/row[1],-.999,.999)),0,1,p)[2]
  function loopAt([x,y,z],rx,ry,col,r=1.3,twist=0){
    edge(t=>[x+rx*cos(t*tau)*cos(twist),y+ry*sin(t*tau),z+rx*cos(t*tau)*sin(twist)],r,col,14,6)
  }
  function links(pts,thickness=1){
    for(let i=0;i+1<pts.length;i++){
      let [x,y,z]=mix(pts[i],pts[i+1],.5)
      const [dx,dy,dz]=pts[i+1].map((v,k)=>(v-pts[i][k])*.72)
      const w=2.3*thickness/Math.hypot(dx,dy),k=i%2?.61:1
      edge(t=>[x+dx*cos(t*tau)+dy*w*sin(t*tau)*k,y+dy*cos(t*tau)-dx*w*sin(t*tau)*k,
        z+dz*cos(t*tau)+(i%2?1.75:0)*sin(t*tau)*thickness],.84*thickness,i%2?gun:silver,9,5)
    }
  }
  function diamond([x,y,z],w,h){
    const pts=[[x,y+h,z],[x+w,y,z+1],[x,y-h,z+2],[x-w,y,z+1],[x,y+h,z]]
    ray(pts,3.15,ink,7)
    ray(pts.map(p=>add(p,[0,0,2])),2.5,silver,8)
    ball([x,y,z+3],[2,4,2],lilac,8)
  }

  part('Amethyst  /  Mock neck','spine_03')
  const base=profile([
    [1058,113,-25,157],[1087,112,-28,159],[1114,115,-34,162],
    [1154,127,-45,167],[1172,136,-50,168],[1194,147,-54,181],
    [1216,153,-58,188],[1240,161,-63,185],[1268,165,-68,170],
    [1298,168,-69,150],[1326,167,-64,124],[1352,155,-59,112],
    [1370,150,-54,95],[1383,120,-47,82],[1390,96,-43,78],[1395,77,-41,76],[1401,63,-38,76],[1411,56,-37,75]
  ])
  const sweater=(a,y)=>{
    const row=base(y),u=sin(a),front=clamp(cos(a)*2)
    const ripple=front*(3.7*bell((y-1118-37*u)/5)+3.1*bell((y-1148+41*u)/6)+
      3.7*bell((y-1173+13*u)/6)+1.7*bell((y-1359+5*u)/4))
    const p=ellipse(row,a,ripple,1,.68)
    p[2]+=front*bell((y-1223)/59)*(8*bell((abs(u)-.51)/.31)-2*bell(u/.16))
    return p
  }
  capture?.('knit',sweater)
  patch(72,82,(u,t)=>sweater(tau*u,1058+353*t),blackberry,false,true)
  const collar=profile([[1374,94,-51,94],[1385,83,-47,87],[1396,65,-45,84],[1403,59,-42,79],[1418,60,-43,78],[1421,57,-40,76]])
  const roundneck=(a,y)=>ellipse(collar(y),a,1.4*cos(2*a)+.4*sin(58*a))
  patch(120,15,(u,t)=>roundneck(u*tau,1374+47*t),plum,false,true)
  edge(u=>roundneck(u*tau,1420),2.3,knit,80)
  patch(72,1,(u,v)=>ellipse(collar(1421),u*tau,-14*v),ink,false,true)
  // Polished V necklace draped against knit
  for(const s of [-1,1]){
    links(trace(t=>{
      const y=1306+70*t,x=s*66*t
      return [x,y,byX(base(y),x,.68)+4]
    },19))
  }
  loopAt([0,1304,148],3.5,5,silver)
  diamond([0,1289,158],9,12)
  tube([[0,1277,168],[0,1272,173],[0,1263,178]],[2,4,.3],silver,6,1)

  part('Amethyst  /  Utility belt','spine_03')
  const strap=(a,y,h=0)=>ellipse([y,128,-42,168],a,h)
  patch(96,5,(u,v)=>strap(tau*u,1063+35*v,v===0||v===1?-2:0),ink,false,true)
  for(const y of [1064,1097])edge(u=>strap(u*tau,y,-1),1.45,plum,88)
  for(const a of [-2.5,-1.5,-.53,.45,1.5,2.5])patch(4,4,(u,v)=>strap(a+.086*(u-.5),1061+39*v,1.3+2*sin(PI*v)),knit)
  for(let i=-2;i<3;i++) {
    const a=(i<0?i-2:i+3)*.084
    ball(strap(a,1080,0),[2.2,2.3,1.6],onyx,8)
  }
  box([0,1080,169],[41,34,6],onyx)
  for(const k of [-1,1]){
    box([17*k,1080,174],[5,37,6],silver)
    box([0,1080+16*k,174],[31,5,6],silver)
    box([14*k,1080,178],[13,2.7,4],gun)
  }
  // Belt charm, chain and fringe
  box([-38,1080,167],[7,40,6],silver)
  loopAt([-38,1058,170],6,7,silver,1.7)
  links(trace(t=>[-38-3*t,1053-16*t,171+7*t],3))
  diamond([-41,1021,181],11,16)
  loopAt([-42,999,186],4,5,silver)
  tube([[-42,994,187],[-42,985,190],[-44,948,198]],[3.4,4.4,8],silver,9,1)
  for(const dx of [-1,1])ray([[-42+dx,989,194],[-44+4*dx,949,205]],.7,gun)
  links(trace(t=>[-43-53*t,1003-21*t-18*sin(PI*t),194+3*t],13))



  // Sculpted coat sections. Last value is the half-opening at the zip.
  const coat=profile([
    [858,221,-146,229,0,111],[883,217,-145,228,0,106],
    [908,213,-141,225,0,101],[919,222,-145,231,0,99],
    [950,219,-137,229,0,91],[985,200,-126,217,0,85],
    [1020,177,-106,197,0,80],[1064,156,-84,188,0,71],
    [1108,153,-83,187,0,65],[1159,164,-88,202,0,61],
    [1209,174,-92,226,0,60],[1241,179,-91,222,0,63],
    [1276,188,-89,203,0,78],[1322,195,-82,159,0,91],
    [1355,176,-73,133,0,98],[1376,145,-68,114,0,92],
    [1393,94,-64,106,0,61],[1404,73,-61,98,0,46]
  ])
  for(const s of [-1,1]){
    part('Bomber  /  Glacier shell '+(s>0?'L':'R'),'spine_03')
    const shell=(u,y,d=0)=>{
      const row=coat(y),p=asin(row[5]/row[1]),a=p+u*(PI-p)
      const fold=sin(u*PI)*(
        (3.9*sin(a*11+y*.018)+1.7*cos(a*19-y*.015))*(.6+bell((y-930)/74))+
        6*bell((y-990+31*cos(a*6))/12)-5*bell((y-1020-25*sin(4*a))/11)+
        4.5*bell((y-1148+82*cos(a*3))/17))*clamp((y-907)/15)
      const v=ellipse(row,a,d+fold,s,.7)
      v[1]+=clamp((930-y)/26)*7*sin(a-1.4)
      return v
    }
    capture?.('shell'+s,shell)
    patch(58,96,(u,v)=>shell(u,907+497*v),snow,s<0)
    patch(118,9,(u,v)=>shell(u,858+50*v,1.1*cos(u*tau*58)),plum,s<0)
    patch(8,9,(u,v)=>shell(u*.075,858+50*v,2.5),snow,s<0)
    for(const y of [858,908])edge(u=>shell(u,y,1),2,y===858?ink:shade,62)
    for(let j=0;j<55;j++){
      let u=.081+.918*j/55
      edge(t=>shell(u,859+48*t,1.85),1.18,'#493069',7,5)
    }
    // Fabric return: outer seam to the inner edge of the shell
    patch(58,1,(u,v)=>shell(u,858,-v*7),ink,s>0)
    patch(44,1,(u,v)=>shell(u,1404,-v*6),amethyst,s<0)
    edge(u=>shell(u,1404),2.3,grape,50)
    edge(t=>shell(.046,865+459*t,1.8),1,seam,78)
    edge(t=>shell(.28,912+454*t,1.8),1.1,lilac,78)
    edge(t=>shell(.7,911+462*t,1.8),1.15,lilac,78)
    // Angled welt pockets and crystalline shell inserts
    const stripe=(u0,y0,u1,y1,w,col,d=2)=>{
      patch(5,28,(u,v)=>shell(u0+(u1-u0)*v+w*(u-.5),y0+(y1-y0)*v,d),col,s<0)
    }
    stripe(.043,957,.202,1052,.046,ink,2)
    stripe(.043,957,.202,1052,.032,grape,3.6)
    stripe(.043,957,.202,1052,.010,amethyst,4.4)
    stripe(.212,1049,.29,1116,.108,grape)
    stripe(.212,1057,.29,1124,.016,amethyst,3)
    for(let k=0;k<2;k++)stripe(.2+k*.041,1243,.23+k*.041,1360,.023,grape)
    const accent=(u0,u1,u2,y0,y1,col)=>{
      patch(6,16,(u,v)=>shell(u0+(u1-u0)*v+(u2-u0)*(1-v*.997)*u,y0+(y1-y0)*v,2.6),col,(u2-u0)*(y1-y0)*s<0)
    }
    accent(.062,.105,.127,1133,1200,lilac)
    accent(.09,.162,.15,1089,1140,seam)
    accent(.126,.205,.18,955,928,lilac)
    accent(.62,.84,.82,945,992,seam)
    accent(.84,.96,.995,944,991,lilac)
    accent(.63,.66,.73,1118,1262,lilac)
    // Starboard collar rolled down; port collar stands open.
    const lapel=(u,t)=>{
      const y=1237+161*t,pt=shell(0,y,3)
      const outer=s<0?[-71-87*sin(t*PI*.54),y+12*sin(PI*t),pt[2]+8+30*t]:
        [148-65*t+7*sin(PI*t),y+39*(1-t),pt[2]+9-4*t]
      const p=mix(pt,outer,u)
      p[2]+=11*sin(u*PI)
      if(s<0)p[1]+=13*u*t
      return p
    }
    patch(12,38,lapel,s<0?grape:silk,s<0)
    edge(t=>lapel(1,t),2.4,s<0?amethyst:seam,38)
    edge(u=>lapel(u,0),2,s<0?amethyst:seam)
    edge(u=>lapel(u,1),2,s<0?amethyst:seam)
    edge(t=>add(lapel(.91,t),[0,0,1]),.91,s<0?lilac:shade)
    const snap=lapel(.78,s<0?.84:.075)
    ball(add(snap,[0,0,2]),[7,7,4],gun,10)
    ball(add(snap,[0,0,6]),[4,4,2],silver,10)
    // Zip facing, metal teeth and slider
    const end=s<0?1249:1256
    edge(t=>shell(0,858+(end-858)*t,2),4.35,onyx,88,8)

    if(s<0){
      edge(t=>lapel(1,t),3.8,ink,41,8)
      for(let j=0;j<=27;j++)box(add(lapel(1,j/27),[0,0,2]),[5.9,3.9,4.2],silver)
    }
    const n=Math.round((end-858)/7)
    for(let i=0;i<n;i++){
      const p=add(shell(0,862+(end-858)*i/n,3),[-1.5*s,0,2.5])
      box(p,[6.1,3.9,4.2],silver)
    }
    if(s===1){
      const p=add(shell(0,859,5),[0,0,6])
      box(p,[16,23,9],gun)
      box(add(p,[0,1,6]),[8,18,5],silver)
      loopAt(add(p,[0,-13,6]),6,8,silver,2)
      const tape=[add(p,[0,-20,5]),add(p,[2,-29,8]),add(p,[10,-73,13])]
      ray(tape,[6,7,9],ink,6)
      ray(tape.map(q=>add(q,[0,0,3])),[4.6,5.8,7.5],lime,6)
    }
  }

  part('Bomber  /  Rosette','spine_03')
  const pin=[111,1207,199]
  ball(pin,[14,14,5],ink,16)
  for(let j=0;j<5;j++){
    const a=j*tau/5
    const strand=t=>{
      const u=10.5+10.5*cos(t*tau),v=6+7*sin(t*tau)
      const dx=u*cos(a)-v*sin(a),dy=u*sin(a)+v*cos(a)
      return add(pin,[.91*dx,dy,9-.48*dx+.05*dy+3*sin(t*tau+.6)])
    }
    edge(strand,4.9,ink,24,8)
    edge(t=>add(strand(t),[0,0,2]),3.5,silk,24,8)
  }


  // Raglan sleeves and storm cuffs. A set-in curve near the shoulder, a
  // horizontal bicep section and slanted lower cuff share the same axis.
  const arm=profile([
    [892,36,-3,88,307],[902,37,0,86,304],[939,37,-10,78,288],
    [950,40,-14,79,283],[965,59,-41,99,277],[982,64,-50,100,270],
    [1021,77,-73,113,258],[1055,75,-70,100,243],
    [1092,63,-69,90,223],[1122,70,-83,99,211],[1154,61,-67,87,203],
    [1191,64,-64,87,190],[1246,64,-61,89,176],
    [1296,65,-57,94,161],[1333,61,-52,90,151],[1359,47,-38,76,140],
    [1378,27,-18,48,121],[1388,6,8,24,106]
  ])
  for(const s of [-1,1]){
    part('Bomber  /  '+(s>0?'Sleeve & flight pocket':'Sleeve R'),'spine_03')
    const sleeve=(a,y,d=0)=>{
      const r=arm(y),k=clamp((y-946)/20)*clamp((1205-y)/110)
      const wrinkle=(5*sin(5*a+.026*y+s)+2.9*cos(8*a-.011*y)+
        9*bell((y-1057+36*sin(3*a+s))/12)-7*bell((y-1077+25*sin(3*a+s))/11)+
        8*bell((y-987-24*cos(3*a))/12)-6*bell((y-1005-24*cos(3*a))/9)+
        5*bell((y-1125+26*cos(2*a))/13))*k
      const p=ellipse(r,a,d+wrinkle,s,.92)
      const shift=clamp((1100-y)/138)*.29*(abs(p[0])-r[4])
      p[1]+=shift
      const reach=clamp((1328-y)/424)
      p[0]+=s*(-.41*shift-31*reach)
      p[1]-=8*reach
      p[2]+=15*reach
      return p
    }
    capture?.('arm'+s,sleeve)
    patch(52,90,(u,t)=>sleeve(u*tau,945+t*443),snow,s<0,true)
    const cuff=(u,t)=>sleeve(u*tau,895+55*t,1.1*cos(u*36*tau))
    patch(144,8,cuff,plum,s<0,true)
    for(const k of [0,1])edge(u=>cuff(u,k),2,k?knit:ink,72)
    patch(72,1,(u,t)=>sleeve(u*tau,895,-14*t),ink,s>0,true)
    // Double shoulder piping
    for(const h of [0,17]) {
      const mark=(u,t)=>sleeve(-1.26+3.85*t,1281+34*sin(PI*t)+h+u*7,2)
      patch(3,48,mark,grape,s>0)
    }
    for(const a of [-1.14,2.69]){
      edge(t=>sleeve(a,956+345*t,1.5),1.12,seam,70)
    }
    // Wrapped dart-shaped print defined as paired boundaries in (azimuth,y)
    const flash=(pts,col,d=2.25)=>{
      for(let i=0;i+1<pts.length;i++){
        const lo=pts[i],hi=pts[i+1]
        const f=(u,v)=>{
          const [y,a,b]=mix(lo,hi,v)
          return sleeve(a+(b-a)*u,y,d)
        }
        patch(10,Math.ceil((hi[0]-lo[0])/4)+3,f,col,s<0)
      }
    }
    flash([[1149,-1.03,-1.01],[1206,-1.21,-.65],[1263,-1.04,-.39],[1282,-.69,-.68]],grape)
    flash([[1159,1.18,1.2],[1184,1.01,2.13],[1242,.95,2.17],[1262,1.84,1.85]],grape)
    flash([[1076,-.31,-.30],[1115,-.76,.01],[1151,-.54,-.52]],lilac)
    flash([[1097,.29,.31],[1137,.23,.79],[1164,.65,.66]],shade)
    flash([[1102,.77,.79],[1160,.91,1.72],[1172,1.53,1.54]],seam)
    flash([[1004,-.92,-.91],[1049,-.50,-.26],[1076,-1.08,-.62],[1089,-1.53,-1.51]],seam)
    flash([[1016,.14,.16],[1054,.47,.92],[1070,.05,.7],[1093,-.26,-.24]],lilac)
    flash([[961,.61,.62],[982,.36,1.44],[1029,.45,1.88],[1053,1.53,1.55]],grape)
    flash([[995,.86,.87],[1029,1.38,1.86],[1053,1.53,1.55]],amethyst,3.8)
    flash([[971,-.92,-.91],[999,-.48,-.33],[1016,.1,.11]],shade)
    flash([[969,2.12,2.13],[1032,1.64,2.86],[1088,2.52,2.53]],lilac)
    flash([[1097,2.25,2.26],[1155,1.91,3.04],[1171,2.11,2.12]],shade)
    flash([[991,3.13,3.14],[1042,2.62,3.87],[1092,3.83,3.84]],grape)

    if(s===1){
      // A volume with gusseted sides, reinforced entry, zipper and D-ring
      const pouch=(u,t,d=0)=>sleeve(.29+u*1.37,1140+t*98,14+5*sin(u*PI)+d)
      patch(14,23,(u,t)=>pouch(u,t),amethyst)
      for(const k of [0,1]){
        patch(3,23,(u,t)=>pouch(k,t,(u-1)*14),plum,k===1)
        patch(14,3,(u,t)=>pouch(u,k,(t-1)*14),plum,k===1)
        edge(u=>pouch(k,u),1.9,ink)
        edge(u=>pouch(u,k),1.9,ink)
      }
      patch(12,5,(u,t)=>pouch(u,.79+.21*t,3),grape)
      for(const off of [.19,.82])edge(t=>pouch(off,t,3),1.18,plum)
      edge(t=>pouch(.225,t,4),2.2,silver)
      const pull=add(pouch(.225,.83,5),[5,0,4])
      box(pull,[10,16,8],gun)
      loopAt(add(pull,[1,-7,4]),4,7,silver,1.7,-.5)
      const tab=[add(pull,[4,-11,5]),add(pull,[8,-29,7]),add(pull,[16,-53,8])]
      ray(tab,[5,6.5,8.5],ink,6)
      ray(tab.map(p=>add(p,[2,0,2.7])),[3,4.5,6.5],lime,6)
      const ring=add(pouch(.59,0,3),[8,-28,2])
      patch(9,5,(u,t)=>mix(pouch(.59+(u-.5)*.14,.12,4),add(ring,[5*(u-.5),8,-18*(u-.5)]),t),amethyst,true)
      box(add(ring,[-2,16,1]),[10,26,18],amethyst)
      box(add(ring,[1,29,1]),[8,6,22],silver)
      loopAt(ring,12,12,silver,3,-1.13)
    }
  }
}
