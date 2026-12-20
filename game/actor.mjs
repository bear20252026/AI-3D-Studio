import {appendages} from './appendages.mjs'
import {normals,envelope} from './contact.mjs'
import {clamp,smooth,fitGrid,attach,makePanel,fabric} from './cloth.mjs'
import {createLayer,underLayer} from '/src/clothing/layers.js'
import {createGarment,templates} from '/src/clothing/wardrobe.js'
import {createLayerLight} from '/src/clothing/layer-light.js'
const extras=[
 ['sandTop','雾蓝运动衫','#546499','top'],
 ['sandShorts','靛青运动短裤','#332955','bottom'],
 ['stocking','夜色长袜','#292040','socks'],
 ['shirt','月白无袖衫','#fff6ec','top'],
 ['skirt','海盐蓝伞裙','#5374a5','bottom']
]
const displayName=name=>name.replace(/^.*?\s+\/\s+/,'')
function classify(item){
 const {name,type}=item
 if(/^Bomber/.test(name))return ['coat','冰川飞行夹克']
 if(/Mock neck/.test(name))return ['top','紫晶高领衫']
 if(/Knife-pleated|Pleat piping/.test(name))return ['bottom','紫晶百褶裙']
 if(/Utility belt/.test(name))return ['belt','双扣腰带']
 if(/Lilac high/.test(name))return ['feet','丁香高帮鞋']
 if(/^Dusk/.test(name))return ['wings','暮色双翼']
 if(/^Moonstone/.test(name))return ['tail','月石龙尾']
 if(/^Halo/.test(name))return ['ornament','山茶花发饰']
 if(/^Ivory/.test(name))return ['horns','象牙龙角']
 if(/^Elfin|^Silk/.test(name))return ['features',name]
 const slot=templates[type]?.slot??({skirt:'bottom',shirt:'top',sandShorts:'bottom',sandTop:'top',dress:'dress',stocking:'socks'})[type]??'other'
 return [slot==='base'?'top':slot,displayName(name)]
}
function addItem(c,item){
 const r=createLayer(c.runtime.root,item,c.model,0,()=>c.model,()=>c.stage.render({studioOnly:true}))
 r.update(c.model,{...item,visible:true},0,'',[],null,null)
 c.records.set(item.id,r)
 c.stage.figure.group.add(r.group)
 r.group.userData.ultrahumanGarment={id:item.id,type:item.type,name:item.name}
 r.group.visible=item.visible
 createLayerLight()([{type:item.type,mesh:r.group.children[0],shift:r.group.position}])
}
export async function actor(c){
 const {stage:s,T}=c,{Matrix4:M,Quaternion:Q,Vector3:V}=T
 const original=c.items.slice(),all=original.slice(),garments=new Map(),meshes=[],panels=new Map()
 const useProfile=original.some(x=>x.name==='Silk · Waterfall')&&original.some(x=>x.name==='Moonstone · Tail')
 let profile,table=[],bytes
 if(useProfile){
   const json=key=>fetch('/play/'+key+'.json').then(r=>r.json())
   const info=await Promise.all([json('controls'),json('bindings'),fetch('/play/weights.bin').then(r=>r.arrayBuffer())])
   profile=info[0];table=info[1].table;bytes=info[2]
 }
 const base={joints:c.model.joints.slice(),rotations:c.model.rotations.slice()},joints=new Map(c.body.jointNames.map((n,i)=>[n,i]))
 if(!['pelvis','foot_l','thigh_r','spine_03','head'].every(n=>joints.has(n)))throw Error('需要 Humanoit Epic 人形骨架')
 const pos=(n,m=c.model)=>new V().fromArray(m.joints,3*joints.get(n))
 const size=pos('head',base).y/1.54,matrices=new Map(),v=new V(),q=new Q(),r=new Q()
 function mat(n){
   if(!joints.has(n))n='pelvis'
   if(!matrices.has(n)){
     const i=joints.get(n)
     q.fromArray(c.model.rotations,i*4).multiply(r.fromArray(base.rotations,i*4).invert()).normalize()
     v.fromArray(c.model.joints,3*i).sub(pos(n,base).applyQuaternion(q))
     matrices.set(n,new M().makeRotationFromQuaternion(q).setPosition(v))
   }
   return matrices.get(n)
 }
 const chains=(profile?.chains||[]).map(({anchor,bones:keys})=>{
   const bones=keys.map(k=>Object.assign(new T.Bone(),{name:k.name}))
   keys.forEach((k,i)=>{
     const node=bones[i];node.position.fromArray(k.at)
     if(k.parent>=0){bones[k.parent].add(node);node.position.sub(new V(...keys[k.parent].at))}
   })
   const root=bones[0];root.updateMatrixWorld(true)
   const skel=new T.Skeleton(bones)
   root.matrixAutoUpdate=false
   return {bones,root,skel,anchor}
 })
 function secondary(g){
   const {time:t,speed,wind,bank,vy}=g
   for(const [k,{bones,root,skel,anchor}] of chains.entries()){
     for(const [i,b] of bones.entries()){
       const wave=Math.sin(t*2.3-i*.38)
       if(k===0&&i>0)b.rotation.set((speed*.009+wave*wind*.0025)*Math.min(1,i*.44),0,bank*.009+wind*.003*Math.sin(t*2.1-i*.2))
       if(k===1)b.rotation.set(.009*wave+vy*.002,.028*Math.sin(t*1.8-i*.36)+bank*.012,.009*Math.cos(t*1.6-i*.5))
       if(k>1&&i===0)b.rotation.set(.015*wave,(k===2?-1:1)*(.07*wave+.035*speed),.026*Math.sin(t*2))
     }
     root.updateMatrix();root.matrix.premultiply(mat(anchor));root.updateMatrixWorld(true);skel.update()
   }
 }
 for(const [type,name,color,slot] of extras){
   const item=createGarment(type,{visible:false,name})
   for(const region of Object.values(item.regions))if(region.material)region.material.color=color
   item.gameSlot=slot;all.push(item)
 }
 for(const item of all){
   if(!c.records.has(item.id))addItem(c,item)
   const [slot,label]=item.gameSlot?[item.gameSlot,item.name]:classify(item)
   const key=['冰川飞行夹克','紫晶百褶裙','暮色双翼','象牙龙角'].includes(label)?label:item.id
   if(!garments.has(key))garments.set(key,{key,slot,label,items:[],active:item.visible,initial:item.visible})
   const set=garments.get(key);set.items.push(item)
   const layer=c.records.get(item.id)
   layer.group.traverse(o=>{
     if(!o.isMesh||!o.geometry.attributes.position)return
     const g=o.geometry,attr=g.attributes.position,rest=attr.array.slice()
     const entry=table.find(b=>b.name===item.name&&b.vertices===attr.count)
     let channel=entry?.label
     if(!channel&&useProfile&&item.name==='Knife-pleated skirt')channel='skirt'
     let panel
     if(channel){
       if(!panels.has(channel))panels.set(channel,makePanel(profile.panels[channel],channel,channel.startsWith('arm')?'arm':channel))
       panel=panels.get(channel)
     }else if(['skirt','shirt','dress','custom'].includes(item.type)){
       const kind=item.type==='shirt'?'knit':'skirt',spec=fitGrid(g,kind)
       if(spec){channel=item.id;panel=makePanel(spec,channel,kind);panels.set(channel,panel)}
     }
     const weights=entry&&channel!=='skirt'?{
       slots:entry.slots,ids:new Uint16Array(bytes,entry.indexOffset,attr.count*entry.slots),w:new Float32Array(bytes,entry.weightOffset,attr.count*entry.slots)
     }:panel?attach(rest,panel.rest):{}
     const anchor=item.name.includes('Utility belt')?'spine_01':item.geometry?.anchor
     const mesh={o,g,layer,attr,rest,p:attr.array,panel,idx:entry?.idx,anchor,item,set,...weights}
     if(panel){mesh.skin=new Float32Array(rest.length);mesh.skin.set(rest)}
     meshes.push(mesh);o.frustumCulled=false
   })
 }
 const solver=fabric([...panels.values()])
 const groups=[...garments.values()]
 const contacts=appendages(meshes)
 const reconnect=()=>{
   solver.connect(new Set(meshes.filter(m=>m.set.active&&m.panel).map(m=>m.panel.label)))
   contacts.configure()
 }
 let dirty=true,look=s.pipeline.look
 function dress(){
   for(const set of groups)for(const item of set.items){item.visible=set.active;c.records.get(item.id).group.visible=set.active}
   look=underLayer(c.s.look,all)
   dirty=true;reconnect()
 }
 function select(group,enabled=!group.active){
   for(const set of groups){
     if(enabled&&(['top','bottom','coat','feet','socks','dress'].includes(group.slot)&&group.slot===set.slot||
        group.slot==='dress'&&['top','bottom'].includes(set.slot)||set.slot==='dress'&&['top','bottom'].includes(group.slot)))set.active=false
   }
   group.active=enabled;dress()
 }
 function preset(which){
   for(const set of groups){
     set.active=set.initial
     if(which!=='original'&&['top','bottom','dress','coat','belt','socks'].includes(set.slot))
       set.active=(which==='sport'?['雾蓝运动衫','靛青运动短裤']:['月白无袖衫','海盐蓝伞裙','夜色长袜']).includes(set.label)
   }
   dress()
 }
 const torso=['pelvis','spine_03','spine_05'],hip=pos('pelvis',base).y
 function skin(rest,p,kind,side){
   const arm=kind==='arm',shoe=kind==='shoe',leg=kind==='leg'
   const names=arm?['lowerarm'+side,'upperarm'+side,'spine_05']:shoe?['foot_l','foot_r','pelvis']:torso
   const [A,B,C]=names.map(n=>mat(n).elements)
   const legs=leg?['_l','_r'].map(s=>['thigh','calf','foot'].map(n=>mat(n+s).elements)):null
   for(let j=0;j<p.length;j+=3){
     const x=rest[j],y=rest[j+1],z=rest[j+2],h=y/size
     let a=A,b=B,d=C,u=0,f=0
     if(arm){u=smooth((h-1.061)/.132);f=smooth((h-1.273)/.11)*smooth((.25-Math.abs(x/size))/.10)}
     else if(shoe)u=x>0?0:1
     else if(leg){
       const [thigh,calf,foot]=legs[+(x<0)]
       if(h>.64){b=thigh;u=smooth((hip-y+.075)/(.18*size))*smooth(Math.abs(x)/(.04*size))}
       else{a=thigh;b=calf;d=foot;u=smooth((.52-h)/.13);f=smooth((.145-h)/.095)}
     }else if(kind!=='skirt'){u=smooth((h-.974)/.14);f=smooth((h-1.115)/.218)}
     for(let k=0;k<3;k++){
       const t=a[k]*x+a[k+4]*y+a[k+8]*z+a[k+12]
       let val=u?t+u*(b[k]*x+b[k+4]*y+b[k+8]*z+b[k+12]-t):t
       if(f)val+=f*(d[k]*x+d[k+4]*y+d[k+8]*z+d[k+12]-val)
       p[j+k]=val
     }
   }
 }
 function deform({idx,p,rest,ids,w}){
   const b=chains[idx].skel.boneMatrices
   for(let j=0,i=0;j<p.length;j+=3,i+=4){
     const x=rest[j],y=rest[j+1],z=rest[j+2]
     let X=0,Y=0,Z=0
     for(let k=i;k<i+4;k++){
       const a=ids[k]*16,h=w[k]
       X+=h*(b[a]*x+b[a+4]*y+b[a+8]*z+b[a+12])
       Y+=h*(b[a+1]*x+b[a+5]*y+b[a+9]*z+b[a+13])
       Z+=h*(b[a+2]*x+b[a+6]*y+b[a+10]*z+b[a+14])
     }
     p[j]=X;p[j+1]=Y;p[j+2]=Z
   }
 }
 const link=[['pelvis','spine_02',.094,.081],['spine_02','spine_04',.079,.076]]
 for(const side of ['_l','_r'])for(const [a,b,h,l] of [['thigh','calf',.083,.052],['calf','foot',.05,.032],['upperarm','lowerarm',.046,.033],['lowerarm','hand',.037,.024]])link.push([a+side,b+side,h,l])
 let caps=[]
 function poseCaps(){caps=link.flatMap(([a,b,x,y])=>[...pos(a).toArray(),x*size,...pos(b).toArray(),y*size])}
 const {wrap,update}=envelope(c.model.positions,size)
 function solvePose(g){
   const a={...c.s.angles},walk=clamp(g.speed/1.33),fast=clamp((g.speed-1.33)/2.1),air=smooth(g.y/.24),phase=g.phase
   for(const [side,sign] of [['_l',1],['_r',-1]]){
     const swing=sign*Math.cos(phase),back=Math.max(0,-sign*Math.sin(phase))
     const knee=walk*(4+(22+fast*36)*back**2)
     let thigh=(swing*(20+fast*13)+knee*.48)*walk,shin=-knee
     thigh+=(sign>0?38:8)*air;shin-=(sign>0?42:53)*air
     a['thigh'+side]=[0,1.9+.14*thigh,-1.9*sign+thigh]
     a['calf'+side]=[0,.5,2.45*sign+shin]
     a['foot'+side]=[0,-2.5,-.55*sign-thigh-shin*.74-12*air]
     a['upperarm'+side]=[0,-7.5-walk*4-air*19,-3.15+walk*(swing*(16+fast*12)+5+fast*11)+air*12*sign]
     a['lowerarm'+side]=[0,-3.03,-2-walk*(12+fast*30)-air*24]
   }
   for(let i=1;i<=5;i++)a['spine_0'+i]=[walk*.9*Math.sin(phase),-.38*g.bank,-.8*walk-1.1*fast-.6*air]
   return c.fitIdentity(false,{...c.s,pose:'relaxed',angles:a})
 }
 // Cache only the repeatable steady gaits of this particular character at
 // 60 poses/s. Jumps, turns, transitions, attachments and wind stay live.
 const poses=new Map(),walkSpeed=1.335*size,runSpeed=3.48*size
 const copyArrays=o=>Object.fromEntries(Object.entries(o).map(([k,v])=>[k,ArrayBuffer.isView(v)?v.slice():v]))
 function sample(run,i){
   const key=(run?'run':'walk')+i
   if(!poses.has(key)){
     const m=solvePose({speed:run?runSpeed:walkSpeed,y:0,bank:0,phase:i*2*Math.PI/(run?36:54)})
     const saved=copyArrays(m)
     if(m.head)saved.head=copyArrays(m.head)
     if(m.localTRS)saved.localTRS=ArrayBuffer.isView(m.localTRS)?m.localTRS.slice():copyArrays(m.localTRS)
     // Skin weights and bind buffers are fixed by this actor's shape.
     saved.restPositions=bindRest;saved.restBodyPositions=bindBody
     poses.set(key,saved)
   }
   return poses.get(key)
 }
 const bindRest=c.model.restPositions.slice(),bindBody=c.model.restBodyPositions?.slice()
 let warm=0,stationary
 function warmPose(){
   if(warm>=90)return
   sample(warm<36,warm<36?warm:warm-36)
   warm++
 }
 function body(g){
   const run=Math.abs(g.speed-runSpeed)<.007,steady=run||Math.abs(g.speed-walkSpeed)<.007,period=run?36:54
   if(steady&&!g.y&&Math.abs(g.bank)<.08)c.model=sample(run,Math.round(g.phase*period/(Math.PI*2))%period)
   else if(!g.speed&&!g.y&&!g.bank){
     if(!stationary){const m=solvePose(g);stationary=copyArrays(m);if(m.head)stationary.head=copyArrays(m.head)}
     c.model=stationary
   }else c.model=solvePose(g)
   // The studio's contact update still runs the full native Anime attachment,
   // neck, hand, foot and surface passes. Only use it for the project-prop
   // hairstyle when no built-in portrait hair or wardrobe needs an update.
   const contactOnly=useProfile&&!dirty&&s.figure.animeFaceActive&&look.showHair===false&&look.hair==='none'&&
     look.head==='none'&&look.bottom==='none'&&!look.skirt
   s.figure.update(c.model,look,contactOnly)
   matrices.clear();poseCaps();update(c.model.positions)
 }
 let moving=true,ground=0
 const sole=c.items.find(i=>i.type==='projectShoes')
 function tick(g,dt){
   const changed=dirty||g.speed>.012||g.y>.0001||moving
   moving=g.speed>.012||g.y>.0001
   if(changed){
     body(g)
     for(const panel of panels.values()){
       skin(panel.rest,panel.pose,panel.kind,panel.label==='arm1'?'_l':'_r')
       if(panel.kind==='skirt')wrap(panel.pose,.013)
     }
   }
   solver.frame(g,dt,caps);secondary(g)
   let bottom=Infinity
   for(const m of meshes){
     const {p,rest,panel,idx,ids,w,slots,set,item,layer}=m
     if(!set.active||(!changed&&!panel&&idx===undefined))continue
     if(idx!==undefined)deform(m)
     else if(panel){
       if(changed){
         skin(rest,m.skin,panel.kind,panel.label==='arm1'?'_l':'_r')
         if(panel.kind==='skirt')wrap(m.skin,.013)
       }
       const d=panel.delta
       for(let j=0,i=0;j<p.length;j+=3,i+=slots){
         let X=m.skin[j],Y=m.skin[j+1],Z=m.skin[j+2]
         for(let b=i;b<i+slots;b++){const k=ids[b]*3,f=w[b];X+=f*d[k];Y+=f*d[k+1];Z+=f*d[k+2]}
         // Use cloth ease at the neckline, zipper and inner elastic knit.
         // Preserve button, lining and embroidery depth if a driver hits a capsule.
         const bound=panel.kind==='knit'?.0035:panel.kind==='shell'?.029-.023*smooth((rest[j+1]/size-1.095)/.16):0
         if(bound){
           const x=X-m.skin[j],y=Y-m.skin[j+1],z=Z-m.skin[j+2]
           const gain=bound/Math.sqrt(bound*bound+x*x+y*y+z*z)
           X=m.skin[j]+x*gain;Y=m.skin[j+1]+y*gain;Z=m.skin[j+2]+z*gain
         }
         p[j]=X;p[j+1]=Y;p[j+2]=Z
       }
       if(panel.kind==='skirt'||panel.kind==='shell')wrap(p,panel.kind==='shell'?.018:.006)
     }else if(m.anchor){
       layer.group.matrixAutoUpdate=false;layer.group.matrix.copy(mat(m.anchor));layer.group.matrixWorldNeedsUpdate=true;continue
     }else if(item.type==='projectShoes'){
       skin(rest,p,'shoe')
       for(let j=1;j<p.length;j+=3)bottom=Math.min(bottom,p[j])
     }else{
       // Native fitted garments follow Humanoit's body deformation.
       layer.update(c.model,item,0,'',[],null,null)
       continue
     }
     if(!panel&&idx===undefined){m.attr.needsUpdate=true;normals(m.g)}
   }
   contacts.step(mat('spine_03').clone().invert().elements,dt)
   for(const m of meshes)if(m.set.active&&(m.panel||m.idx!==undefined)){
     m.attr.needsUpdate=true;normals(m.g)
   }
   if(changed)ground=Number.isFinite(bottom)?-bottom:Math.max(-.05,.075*size-Math.min(pos('foot_l').y,pos('foot_r').y))
   s.figure.group.rotation.y=g.heading
   s.figure.group.position.y=g.y+ground
   dirty=false
 }
 reconnect()
 return {groups,meshes,chains,panels,solver,contacts,size,select,preset,tick,reconnect,warmPose,poses,
   dispose(){contacts.dispose();solver.close();for(const x of chains)x.skel.dispose();s.figure.group.position.set(0,0,0);s.figure.group.rotation.y=0}}
}
