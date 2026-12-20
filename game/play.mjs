import {actor} from './actor.mjs'
import {garden} from './garden.mjs'
import {clamp} from './cloth.mjs'
import {load,say} from './load.mjs'
import {interfaceFor} from './ui.mjs'

export async function run(c){
 const s=c.stage
 say('装配服装与动态骨骼…')
 const a=await actor(c)
 const world=garden(s,c.T),keys=new Set(),events=new AbortController()
 const g={x:0,y:0,z:0,speed:0,time:0,phase:0,heading:0,turn:0,vx:0,vy:0,vz:0,bank:0,wind:1.8,paused:false,action:'待机',frames:0,fps:0}
 const view={yaw:.028,pitch:.105,dist:4.12,focus:.91}
 const canvas=s.renderer.domElement,boot=document.querySelector('#boot')
 const on=(target,type,fn)=>target.addEventListener(type,fn,{signal:events.signal})
 const scale=a.size,cam=s.camera,angle=x=>Math.atan2(Math.sin(x),Math.cos(x))
 let drag=null,frame=0,last=0,fpsTime=0,fpsFrames=0,buffer=0,stopped=false
 function jump(){if(!g.paused)buffer=.18}
 function viewMode(mode){
   view.yaw=g.heading+(mode==='back'?Math.PI:.028)
   view.pitch=mode==='back'?.205:mode==='face'?.015:.105
   view.dist=mode==='face'?1.21:mode==='back'?4.8:4.12
   view.focus=mode==='face'?1.54:.91
 }
 function home(){Object.assign(g,{x:0,y:0,z:0,heading:0,vx:0,vy:0,vz:0,speed:0,phase:0,bank:0});viewMode('front');keys.clear();a.reconnect()}
 function pause(){g.paused=!g.paused;keys.clear();last=0;ui.update()}
 function camera(){
   const R=view.dist*scale*Math.max(1,.87/cam.aspect)
   const h=view.focus*scale+g.y*.81
   const pitch=Math.max(view.pitch,Math.asin(clamp((.12-h)/R,-.99,.99)))
   s.orbit.target.set(0,h,0)
   cam.position.set(R*Math.sin(view.yaw)*Math.cos(pitch),h+R*Math.sin(pitch),R*Math.cos(view.yaw)*Math.cos(pitch))
   cam.fov=32;cam.near=.015;cam.far=225;cam.updateProjectionMatrix()
   cam.lookAt(s.orbit.target)
 }
 async function open(file){
   if(!file)return
   const data=await file.arrayBuffer()
   try{
     if(!/\.humanoit$/i.test(file.name))throw Error('请选择 .humanoit 工程')
     const {readProject}=await import('/src/app/storage.js')
     const {engineFor}=await import('/src/app/runtime.js')
     await readProject(new Uint8Array(data),(await engineFor('epic')).library)
   }catch(e){ui.toast(e.message);return}
   dispose();boot.hidden=false
   try{
     const next=await load(data,c)
     window.character=next
     await run(next)
   }catch(e){
     console.error(e);say('该工程未能载入 · '+e.message)
     const back=document.createElement('button');back.textContent='重新打开霜翎';back.onclick=()=>location.reload();boot.append(back)
   }
 }
 const ui=interfaceFor({c,a,g,view,on,viewMode,home,pause,open,jump,keys})
 on(window,'keydown',e=>{
   if(e.ctrlKey||e.metaKey||e.altKey)return
   if(['Space','ArrowUp','ArrowLeft','ArrowDown','ArrowRight'].includes(e.code)&&e.target.type!=='range')e.preventDefault()
   if(e.repeat)return
   switch(e.code){
     case 'KeyC':ui.toggle('wardrobe');break
     case 'KeyI':ui.toggle('info');break
     case 'KeyV':viewMode(Math.cos(view.yaw-g.heading)>0?'back':'front');break
     case 'KeyR':home();break
     case 'Escape':if(!ui.close())pause();break
     case 'Space':jump();break
     case 'KeyH':ui.hide();break
     default:keys.add(e.code)
   }
 })
 on(window,'keyup',e=>keys.delete(e.code))
 on(window,'blur',()=>{keys.clear();drag=null;buffer=0})
 on(document,'visibilitychange',()=>{keys.clear();last=0})
 on(canvas,'contextmenu',e=>e.preventDefault())
 on(canvas,'pointerdown',e=>{canvas.setPointerCapture(e.pointerId);drag={x:e.clientX,y:e.clientY,id:e.pointerId,pan:e.button===2}})
 on(canvas,'pointermove',e=>{
   if(drag?.id!==e.pointerId)return
   const dx=e.clientX-drag.x,dy=e.clientY-drag.y
   if(drag.pan)view.focus=clamp(view.focus+dy*.004,.25,1.85)
   else{view.yaw-=dx*.006;view.pitch=clamp(view.pitch+dy*.005,-.46,1.23)}
   drag.x=e.clientX;drag.y=e.clientY
 })
 on(canvas,'lostpointercapture',()=>{drag=null})
 on(canvas,'wheel',e=>{e.preventDefault();view.dist=clamp(view.dist*Math.exp(e.deltaY*.001),.62,8.7)})
 on(canvas,'webglcontextlost',()=>{stopped=true;boot.hidden=false;say('显卡中断了 WebGL，请重新打开场景。')})
 function advance(dt){
   const down=(key,other)=>+(keys.has(key)||keys.has(other))
   const f=down('KeyW','ArrowUp')-down('KeyS','ArrowDown'),l=down('KeyD','ArrowRight')-down('KeyA','ArrowLeft')
   const run=down('ShiftLeft','ShiftRight'),v=scale*(run?3.48:1.335)/Math.max(1,Math.hypot(f,l))
   const cx=Math.cos(view.yaw),sz=Math.sin(view.yaw),mx=(l*cx-f*sz)*v,mz=(-f*cx-l*sz)*v
   const turn=g.heading
   g.time+=dt
   const n=Math.ceil(dt*90)
   for(let i=0;i<n;i++){
     const h=dt/n,k=1-Math.exp(-h*(g.y>.01?3.4:14))
     g.vx+=k*(mx-g.vx);g.vz+=k*(mz-g.vz)
     g.speed=Math.hypot(g.vx,g.vz)
     if(g.speed>.065)g.heading+=clamp(angle(Math.atan2(g.vx,g.vz)-g.heading),-h*10,h*10)
     if(g.speed<.012&&!f&&!l)g.vx=g.vz=g.speed=0
     g.x+=h*g.vx;g.z+=h*g.vz
     world.block(g)
     const r=Math.hypot(g.x,g.z)
     if(r>13.63){g.x*=13.63/r;g.z*=13.63/r}
     if(g.y===0&&buffer>0){g.vy=4.35*scale;buffer=0}
     buffer=Math.max(0,buffer-h)
     g.vy-=h*11.4*scale;g.y+=g.vy*h
     if(g.y<=0){g.y=0;g.vy=0}
     g.phase+=h*2*Math.PI*clamp(g.speed/(1.27*scale))*Math.min(1.64,.79+.248*g.speed/scale)*(g.y>0?.45:1)
   }
   g.turn=dt?(g.heading-turn)/dt:0;g.heading=angle(g.heading)
   g.bank+=(clamp(g.turn,-4,4)-g.bank)*(1-Math.exp(-dt*5))
   g.action=g.y>0?g.vy>0?'起跳':'下落':g.speed>1.67?'奔跑':g.speed>.07?'行走':'待机'
 }
 function render(t){
   if(stopped)return
   const dt=last?Math.min(.18,Math.max(.001,(t-last)*.001)):1/60;last=t
   if(!g.paused){advance(dt);a.tick(g,dt);world.update(g)}
   camera()
   s.renderer.shadowMap.needsUpdate=true
   s.render({studioOnly:true})
   g.frames++
   if(!g.paused&&!g.speed&&!g.y&&g.frames%3===0&&a.poses.size<90)a.warmPose()
   if(!fpsTime)fpsTime=t
   if(++fpsFrames&&t-fpsTime>900){g.fps=Math.round(10000*fpsFrames/(t-fpsTime))/10;fpsFrames=0;fpsTime=t}
   ui.update()
   frame=requestAnimationFrame(render)
 }
 function dispose(){
   stopped=true;cancelAnimationFrame(frame);events.abort();world.dispose();a.dispose();ui.dispose()
 }
 window.game={g,c,a,view,keys,viewMode,home,pause,open,jump,dispose}
 render(performance.now())
 boot.hidden=true
 console.log('GARDEN READY',c.s.name,g.frames)
}
