import {Vector3} from '../humanoit/node_modules/three/build/three.module.js'
const {PI,cos,sin,pow,max,min,abs,sqrt}=Math,tau=PI*2,lav='#d2b5f5',edge='#8968b6',ink='#674893',light='#fffaff'
const times=(n,f)=>Array.from({length:n},(_,i)=>f(i))
export function dragon({part,mesh,tube,ball,curve,sweep}){
 for(const s of [-1,1]){
  const m=p=>p.map(([x,...rest])=>[x*s,...rest])
  const name=s===1?'L':'R'
  part('Ivory horn · '+name,'head')
  let path=curve(m([[79,1596,23,25],[110,1624,25,32],[121,1650,25,27],[111,1677,24,22],[98,1700,22,18],[97,1724,21,13],[107,1747,33,7],[127,1760,48,.2]]),6)
  const at=(u,a,r,t=0)=>{
   let k=u*(path.length-1),i=Math.min(path.length-2,Math.floor(k)),d=k-i
   let [x,y,z,w]=path[i].map((p,j)=>p+(path[i+1][j]-p)*d)
   let dx=path[i+1][0]-path[i][0],dy=path[i+1][1]-path[i][1],l=Math.hypot(dx,dy)
   return [x+w*r*dy/l*cos(a)+dx/l*t,y-w*r*dx/l*cos(a)+dy/l*t,z+w*r*sin(a)]
  }
  const count=12,n=16
  for(let j=0;j<count;j++){
   let v=[],f=[]
   for(let h of [0,.09,.48,.92,1]){
    for(let i=0;i<n;i++){
     let a=i*tau/n+.1*j,u=(j+h)/count,rad=(h===0?.97:h===.09?1.12:h===.48?1.055:1)
     v.push(at(u,a,rad,(i%2===0?1:-1)*2.55*sin(PI*u)))
     let k=v.length-i-1,x=k+i,y=k+(i+1)%n
     if(k)f.push([x-n,x,y,y-n])
    }
   }
   mesh(v,f,j%2?'#f8ebff':'#ede1ff')
   tube(times(n+1,i=>at(j/count,i*tau/n+.1*j,1.065,(i%2===0?1:-1)*2.55*sin(PI*j/count))),max(.26,.92-j*.056),edge,6,1)
  }
  part('Elfin ear · '+name,'head')
  const corners=[[78,1482,38],[91,1480,46],[117,1504,43],[171,1553,26],[126,1550,33],[92,1540,41],[80,1522,39]]
  const scale=(r,d)=>corners.map(([x,y,z])=>[s*(105+(x-105)*r),1517+(y-1517)*r,z+d])
  let v=[...scale(1,-3),...scale(.89,8),...scale(.7,7),...scale(.42,0),[105*s,1517,33],[105*s,1518,16]]
  const poly=(ids,c)=>mesh(v,ids.map(a=>s===1?a:a.slice().reverse()),c)
  for(let i=0;i<7;i++){
   const j=(i+1)%7
   for(let k=0;k<3;k++)poly([[i+7*k,j+7*k,j+7*k+7,i+7*k+7]],['#ffdfdf','#ffe7e8','#db92ac'][k])
   poly([[28,i+21,j+21]],'#f2b5c4');poly([[29,j,i]],'#efb4ca')
  }
  tube(m([[91,1497,50],[101,1505,55],[102,1522,53],[122,1533,45],[151,1548,31]]),[2,4,3.5,2,.2],'#ffe9ee',8)
  part('Dusk · Wing '+name,'spine_03')
  const pt=([x,y,z])=>[x*s*.97,1230+.737*(y-1230)+91,z+(z+82)*.56]
  const root=pt([45,1230,-82]),top=pt([269,1461,-135])
  const arcs=[
    [[45,1230,-82],[106,1221,-95],[192,1163,-114],[209,1104,-115]],
    [[209,1104,-115],[228,1182,-139],[269,1193,-140],[290,1189,-140],[320,1159,-144],[331,1098,-145]],
    [[331,1098,-145],[353,1172,-159],[385,1198,-165],[425,1175,-173],[470,1110,-184],[487,1063,-189]]
  ]
  const ribs=[
    [[45,1230,-82],[157,1248,-95],[220,1289,-102],[255,1357,-118],[269,1419,-128],[269,1461,-135]],
    [[209,1104,-115],[215,1206,-119],[230,1283,-129],[249,1351,-136],[261,1410,-138],[269,1461,-135]],
    [[331,1098,-145],[330,1208,-147],[317,1305,-151],[296,1372,-147],[279,1422,-140],[269,1461,-135]],
    [[487,1063,-189],[463,1175,-185],[420,1277,-184],[359,1364,-167],[311,1417,-150],[269,1461,-135]]
  ].map(l=>curve(l.map(pt),6))
  for(let i=0;i<3;i++){
   const arc=curve(arcs[i].map(pt),12),cols=arc.length
   let v=[],f=[]
   for(let k=0;k<31;k++)for(let h=0;h<cols;h++){
    let u=h/(cols-1),t=k/30,l=ribs[i][k],r=ribs[i+1][k]
    v.push(l.map((p,d)=>p+(r[d]-p)*u+(arc[h][d]-(1-u)*ribs[i][0][d]-u*ribs[i+1][0][d])*(1-t)**2.6-(d===2?18*sin(PI*t)*sin(PI*u):0)))
    let id=v.length-1
    if(k&&h)f.push(s>0?[id-cols-1,id-cols,id,id-1]:[id-1,id,id-cols,id-cols-1])
   }
   mesh(v,f,['#c393f4','#cda6f9','#cfaff4'][i])
   tube(arc,1.75,ink,7,1)
  }
  for(let k=0;k<4;k++){
    const rib=ribs[k],outer=k===0||k===3
    let widths=rib.map((p,i)=>k===0?11+5*sin(i*.17):1+(i/30)**.86*(outer?10:4.3))
    tube(rib,widths,outer?edge:'#9262c6',10,1)
    tube(rib.map(([x,y,z],i)=>[x,y,z+widths[i]*.63]),widths.map(x=>x*.55),outer?'#f8eaff':'#e9cfff',9,1)
    tube(rib.map(([x,y,z],i)=>[x,y,z-widths[i]*.65]),widths.map(x=>x*.48),'#f1d9ff',8,1)
  }
  sweep([[274,1414,-133,17],[269,1452,-134,14],[257,1468,-136,10],[241,1474,-133,6],[225,1472,-134,.25]].map(([x,y,z,r])=>[...pt([x,y,z]),r]),'#f8ebff',12,4)
  tube([root,pt([64,1234,-92]),pt([115,1240,-92])],[21,19,12],edge,12)
 }
 part('Moonstone · Tail','pelvis')
 const path=curve([[0,923,-80,67],[13,845,-177,65],[52,735,-245,65],[133,647,-318,62],[238,589,-378,60],[361,574,-433,57],[444,608,-481,52],[476,673,-526,41],[465,734,-562,30],[430,774,-600,20],[403,781,-628,10],[373,772,-655,.24]],12)
 sweep(path,'#87639e',24,1)
 const frames=[]
 let normal=new Vector3(1,0,0)
 for(let i=0;i<path.length;i++){
  const t=new Vector3(...path[Math.min(path.length-1,i+1)]).sub(new Vector3(...path[Math.max(i-1,0)])).normalize()
  normal=normal.clone().addScaledVector(t,-t.dot(normal)).normalize()
  const b=t.clone().cross(normal).normalize()
  frames.push([normal,b])
 }
 const tail=(k,theta,r)=>{
  k=min(path.length-1.01,max(0,k))
  const i=Math.floor(k),t=k-i
  const point=(j)=>new Vector3(...path[j]).addScaledVector(frames[j][0],cos(theta)*path[j][3]*r).addScaledVector(frames[j][1],sin(theta)*path[j][3]*r)
  return point(i).lerp(point(i+1),t).toArray()
 }
 let j=0
 for(let k=0;k<131;k+=k<87?3.75:k<108?2.75:2){
  const span=k<87?3.75:k<108?2.75:2
  let n=k<88?12:k<107?10:8
  for(let i=0;i<n;i++){
   const a=tau*(i+(j%2)*.5)/n,da=PI/n*.947
   const points=[[.12,-1],[.73,-.97],[1.54,0],[.73,.97],[.12,1],[-.54,0]]
   let v=[tail(k+.47*span,a,1.118)],f=[]
   for(let [u,r] of [[.85,1.095],[.975,1.057],[1.01,.976]])for(let [x,y] of points)v.push(tail(k+(.47+(x-.47)*u)*span,a+y*da*u,r+(x>1?.06:0)))
   for(let q=0;q<6;q++){
    let t=q+1,b=1+(q+1)%6
    f.push([0,b,t],[t,b,6+b,6+t],[6+t,6+b,12+b,12+t])
   }
   mesh(v,f.filter((_,i)=>i%3===2),'#916da8')
   const rim=[1,2,3].map(q=>tail(k+points[q][0]*span,a+points[q][1]*da,1.12+(q===2?.052:0)))
   if(k<119)tube(rim,k<83?1.27:.87,'#ae80c9',6,1)
   mesh(v,f.filter((_,i)=>i%3!==2),['#fff6ff','#f3e2ff','#efdcfc','#fdf7ff','#e9d2fa'][(i+3*j)%5])
  }j++
 }
}
