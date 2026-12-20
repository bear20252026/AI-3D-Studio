// Hand-authored floating observatory. Static surfaces share one vertex-colour batch.
export function garden(s,T){
 const world=new T.Group(),island=new T.Group()
 s.scene.add(world);world.add(island);s.floor.floor.visible=false
 let seed=12591
 const rand=()=>((seed=Math.imul(seed,1664525)+1013904223>>>0)/4294967296)
 const tau=Math.PI*2,{sin,cos}=Math
 const obstacles=[],pos=[],rgb=[],C=hex=>new T.Color(hex),V=T.Vector3
 const ball=new T.DodecahedronGeometry(1,0),round=new T.IcosahedronGeometry(1,1),box=new T.BoxGeometry(),spike=new T.ConeGeometry(1,1,7)
 const dummy=new T.Object3D(),v=new V(),normal=new V(),key=new V(-.4,.82,.36).normalize()
 function stamp(shape,color,x,y,z,w,h,d,ry=0,rx=0,rz=0){
   dummy.position.set(x,y,z);dummy.scale.set(w,h,d)
   if(ry?.isQuaternion)dummy.quaternion.copy(ry)
   else dummy.rotation.set(rx,ry,rz,'YXZ')
   dummy.updateMatrix()
   const a=shape.attributes.position,b=shape.attributes.normal,idx=shape.index,col=C(color)
   const norm=new T.Matrix3().getNormalMatrix(dummy.matrix)
   for(let j=0;j<(idx?idx.count:a.count);j++){
     const i=idx?idx.array[j]:j
     v.fromBufferAttribute(a,i).applyMatrix4(dummy.matrix)
     normal.fromBufferAttribute(b,i).applyMatrix3(norm).normalize()
     const light=.73+.32*normal.dot(key)+.075*normal.y
     pos.push(v.x,v.y,v.z);rgb.push(col.r*light,col.g*light,col.b*(.21+.81*light))
   }
 }
 const cyl=(x,y,z,r,h,c,b=r,n=16)=>stamp(new T.CylinderGeometry(r,b,h,n),c,x,y,z,1,1,1)
 const beam=(p,q,w,c,t=w)=>{const u=new V(...p),v=new V(...q),d=v.clone().sub(u),mid=u.add(v).multiplyScalar(.5)
   stamp(new T.CylinderGeometry(t,w,d.length(),7),c,mid.x,mid.y,mid.z,1,1,1,new T.Quaternion().setFromUnitVectors(new V(0,1,0),d.normalize()))}
 const ring=(r,w,y,c,start=0,length=tau)=>stamp(new T.RingGeometry(r-w,r,Math.max(3,Math.ceil(120*length/tau)),1,start,length),c,0,y,0,1,1,1,0,-Math.PI/2)
 const gold='#dca864',stone='#f4e4d8',shadow='#ae9eba',violet='#8c73b2',ink='#605881',leaf='#50a292'
 cyl(0,-.48,0,15,.89,'#83bfaa',14.7,100)
 cyl(0,-.88,0,15.05,.23,gold,14.86,100)
 cyl(0,-1.49,0,14.9,1.1,shadow,13.9,100)
 cyl(0,-.055,0,4.75,.1,stone,4.81,100)
 ring(4.72,.22,-.003,ink);ring(4.57,.024,-.001,gold)
 ring(3.91,.04,-.002,gold);ring(3.83,.27,-.003,'#d6c5d1');ring(3.72,.11,-.001,shadow)
 ring(2.5,.025,-.003,gold);ring(2.42,.042,-.002,shadow);ring(1.93,.024,-.003,gold)
 for(let j=0;j<32;j++){
   const a=j*tau/32
   ring(3.48,.93,-.003,j%2?'#ede2dc':'#e9dcd9',a,.195)
   stamp(box,gold,cos(a)*3.69,.0001,sin(a)*3.69,.118,.002,.118,Math.PI/4-a)
   if(j%4===0)stamp(box,'#dfc6ae',cos(a)*1.52,-.002,sin(a)*1.52,.24,.002,.24,Math.PI/4-a)
 }
 for(let j=0;j<8;j++){
   const a=j*tau/8
   for(let i=0;i<14;i++){
     const r=4.87+i*.74
     stamp(box,i%2?'#e1d3d6':'#eddfda',sin(a)*r,-.031,cos(a)*r,2.25,.043,.717,a)
     for(const k of [-1,1])stamp(box,stone,sin(a)*r+cos(a)*k*1.23,-.028,cos(a)*r-sin(a)*k*1.23,.125,.06,.731,a)
   }
 }
 function tree(x,z,height){
   if(Math.hypot(x,z)<15)obstacles.push([x,z,.68]);const f=height/4,branch=[x+.3*f,1.65*f,z]
   beam([x,0,z],branch,.32*f,'#765a73',.19*f)
   for(let i=0;i<7;i++){
     const a=i*2.4,r=(i===6?.1:1+rand()*.81)*f,end=[x+r*sin(a),height-r*.64+rand()*.55,z+r*cos(a)]
     beam(branch,end,.13*f,'#906981',.057*f)
     for(let j=0;j<5;j++){
       const dx=(rand()-.5)*1.7*f,dz=(rand()-.5)*1.7*f
       stamp(j===0?round:ball,['#af7aa2','#de95ba','#efa7cb','#ffc8dc','#ffd6e2'][j],end[0]+dx,end[1]+(.25*j-.5)*f,end[2]+dz,(.8+rand()*.48)*f,.72*f,f,a+j)
     }
   }
 }
 function tower(x,z,f){
   if(Math.hypot(x,z)<15)obstacles.push([x,z,1.22])
   for(const [r,y,h,c,b] of [[.94,.2,.4,shadow],[.82,.49,.19,gold],[.65,2.4,3.7,stone,.78],[.78,4.22,.24,gold],[.86,4.5,.36,stone],[.9,4.79,.24,ink],[.15,5.75,1.8,violet,.87],[.13,6.75,.37,gold]])
     cyl(x,y*f,z,r*f,h*f,c,(b||r)*f)
   for(let j=0;j<8;j++){
     const a=j*tau/8
     stamp(box,ink,x+.688*f*sin(a),3.34*f,z+.688*f*cos(a),.26*f,1.22*f,.066*f,a)
     stamp(box,'#f9d88a',x+.72*f*sin(a),3.33*f,z+.72*f*cos(a),.14*f,.97*f,.02*f,a)
   }
   stamp(ball,'#ffcf6b',x,7.1*f,z,.16*f,.36*f,.16*f)
 }
 for(let i=0;i<8;i++){
   const a=(i+.5)*tau/8,x=sin(a),z=cos(a)
   tree(x*(10.7+i%3),z*(10.7+i%3),2.65+rand()*1.1)
   if(i%2===1)tower(x*14,z*14,1.07)
   for(let j=0;j<2;j++){
     const b=(i+j*.51+.25)*tau/8,X=sin(b)*6.5,Z=cos(b)*6.5
     obstacles.push([X,Z,.63]);cyl(X,.14,Z,.32,.32,shadow,.42);cyl(X,.58,Z,.115,.65,ink,.17)
     cyl(X,.93,Z,.26,.09,gold);cyl(X,1.14,Z,.177,.35,'#ffdf8f',.15,6)
     stamp(spike,ink,X,1.44,Z,.32,.28,.32)
     stamp(ball,gold,X,1.64,Z,.063,.135,.063)
   }
   const R=14.4
   for(const k of [-1,1]){
     const b=i*tau/8+.134*k,X=R*sin(b),Z=R*cos(b)
     obstacles.push([X,Z,.71]);for(const [y,r,h,c] of [[.28,.44,.58,shadow],[.65,.39,.16,gold],[2,.27,2.65,stone],[3.32,.39,.22,gold],[3.55,.42,.25,stone]])cyl(X,y,Z,r,h,c)
   }
   const theta=i*tau/8
   for(const [r,w,c] of [[1.92,.19,stone],[1.71,.045,gold],[2.15,.04,gold]])stamp(new T.TorusGeometry(r,w,6,30,Math.PI),c,sin(theta)*14.27,3.66,cos(theta)*14.27,1,1,1,theta)
 }
 for(let i=0;i<80;i++){
   const a=i*tau/80,b=(i+1)*tau/80,x=sin(a)*14.9,z=cos(a)*14.9
   cyl(x,.37,z,.108,.81,stone);stamp(ball,gold,x,.84,z,.18,.18,.18)
   beam([x,.6,z],[sin(b)*14.9,.6,cos(b)*14.9],.05,stone)
 }
 for(let i=0;i<650;i++){
   const a=rand()*tau,r=4.98+rand()*9.5
   if(Math.abs(sin(a*4))<5.6/r)continue
   const x=r*sin(a),z=r*cos(a),h=.1+rand()*.27
   stamp(ball,i%2?'#59ad90':leaf,x,h*.21,z,.22+rand()*.4,h,.41,a)
   for(let j=0;j<5;j++)stamp(ball,['#fff8db','#b099ee','#ffbfda','#ffda85'][i%4],x+rand()*.7-.35,h*(.79+rand()*.74),z+rand()*.7-.35,.066,.068,.064,a)
 }
 for(let j=0;j<36;j++){
   const a=j*2.39996,r=25+rand()*44,x=r*sin(a),z=r*cos(a),h=rand()*9-6,w=rand()*3+1
   cyl(x,h-w*1.66,z,w,w*3.25,'#8a89b5',.2,8)
   cyl(x,h,z,w*1.03,.56,'#83c6b6',w,10)
   if(j%4===0)tower(x,z,1.3+rand())
   else tree(x,z,.83*w)
 }
 for(let i=0;i<44;i++){
   const a=rand()*tau,r=40+rand()*54
   stamp(round,'#ffffff',r*sin(a),-14+rand()*17,r*cos(a),rand()*6+4,rand()*2+1,5,a)
 }
 const geo=new T.BufferGeometry()
 geo.setAttribute('position',new T.Float32BufferAttribute(pos,3));geo.setAttribute('color',new T.Float32BufferAttribute(rgb,3))
 const ground=new T.Mesh(geo,new T.MeshBasicMaterial({vertexColors:true,side:T.DoubleSide}))
 // Fade obstructing geometry between the player and the camera. Only the
 // garden material uses this cutaway, leaving all avatar fragments untouched.
 ground.material.onBeforeCompile=shader=>{
   shader.vertexShader='varying vec3 gardenPoint;\n'+shader.vertexShader.replace('#include <worldpos_vertex>','#include <worldpos_vertex>\n gardenPoint = (modelMatrix*vec4(position,1.)).xyz;')
   shader.fragmentShader='varying vec3 gardenPoint;\n'+shader.fragmentShader.replace('#include <clipping_planes_fragment>',`#include <clipping_planes_fragment>
     vec2 fromActor = gardenPoint.xz;
     float dist = max(0.001, length(cameraPosition.xz));
     vec2 axis = cameraPosition.xz / dist;
     float nearSide = dot(fromActor,axis);
     float side = abs(dot(fromActor,vec2(-axis.y,axis.x)));
     float alpha = smoothstep(0.52,1.42,side);
     float stipple = fract(52.982 * fract(dot(gl_FragCoord.xy,vec2(.06711056,.00583715))));
     if(nearSide > .04 && nearSide < dist+1.0 && gardenPoint.y > .018 && alpha <= stipple) discard;`)
 }
 island.add(ground)
 const sky=new T.Mesh(new T.SphereGeometry(135,50,32),new T.ShaderMaterial({
   side:T.BackSide,depthWrite:false,
   vertexShader:'varying vec3 v;void main(){v=position;gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.);}',
   fragmentShader:`varying vec3 v;
   void main(){vec3 n=normalize(v);
     vec3 tone=mix(vec3(.96,.84,.88),vec3(.24,.64,.95),smoothstep(-.1,.34,n.y));
     tone=mix(tone,vec3(.13,.28,.67),smoothstep(.29,.83,n.y));
     float sun=pow(max(0.,dot(n,normalize(vec3(-.55,.30,-1.)))),32.);
     gl_FragColor=vec4(tone+vec3(1.,.77,.42)*sun*.85,1.);
     #include <colorspace_fragment>
   }`
 }))
 sky.renderOrder=-100;s.scene.add(sky)
 const oldFog=s.scene.fog;s.scene.fog=new T.FogExp2('#ebdef2',.052)
 const shadowMat=new T.ShaderMaterial({transparent:true,depthWrite:false,uniforms:{opacity:{value:.34}},vertexShader:'varying vec2 t;void main(){t=uv;gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.);}',fragmentShader:'varying vec2 t;uniform float opacity;void main(){vec2 v=t-.5;gl_FragColor=vec4(.16,.11,.30,opacity*exp(-18.*dot(v,v)));}'})
 const shade=new T.Mesh(new T.PlaneGeometry(1.95,1.05),shadowMat)
 shade.rotation.x=-Math.PI/2;shade.position.y=.007;s.scene.add(shade)
 const petals=new T.InstancedMesh(new T.OctahedronGeometry(.033),new T.MeshBasicMaterial({color:'#ffb3d4'}),235)
 const spots=Array.from({length:petals.count},()=>[rand()*28-14,rand()*7,rand()*28-14,rand()*tau])
 petals.frustumCulled=false;world.add(petals)
 function update(g){
   const t=g.time
   island.position.set(-g.x,0,-g.z)
   shade.material.uniforms.opacity.value=.39/(1+g.y*2)
   for(const [i,[x,y,z,a]] of spots.entries()){
     dummy.position.set((x+42+t*.65-g.x)%28-14,(y+7000-t*(.29+.13*sin(a)))%7,z-g.z+sin(a+t)*.62)
     dummy.rotation.set(a+t*.7,t+a,i);dummy.scale.set(.51,1,.15);dummy.updateMatrix();petals.setMatrixAt(i,dummy.matrix)
   }
   petals.instanceMatrix.needsUpdate=true
 }
 function block(g){
   for(const [x,z,r] of obstacles){
     const dx=g.x-x,dz=g.z-z,d2=dx*dx+dz*dz
     if(d2>=r*r||d2<1e-8)continue
     const f=r/Math.sqrt(d2);g.x=x+dx*f;g.z=z+dz*f
   }
 }
 return {update,block,dispose(){
   for(const o of [sky,shade,petals,ground]){o.geometry.dispose();o.material.dispose();o.removeFromParent()}
   petals.dispose();world.removeFromParent();s.scene.fog=oldFog
 }}
}
