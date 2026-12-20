import {readProject} from '/src/app/storage.js'
import {createStage} from '/src/studio/stage.js'
import {engineFor,bindRuntime} from '/src/app/runtime.js'
import {createLayer,underLayer} from '/src/clothing/layers.js'
import {createLayerLight} from '/src/clothing/layer-light.js'
import {fittedBandKeys} from '/src/clothing/contact.js'
const host=document.querySelector('#host'),msg=document.querySelector('#msg')
export const say=t=>{console.log('garden',t);msg.textContent=t}
export async function load(bytes,old){
 const ctx={notify:say}
 bindRuntime(ctx)
 say('读取原版人体与表情资源…')
 const engine=await engineFor('epic')
 const data=await readProject(new Uint8Array(bytes),engine.library)
 await ctx.openIdentity(data)
 say('载入原版材质与穿戴层…')
 const s=ctx.stage=old?.stage??await createStage(host,ctx.runtime.root)
 if(old)old.clear()
 const code=await (await fetch('/src/studio/stage.js')).text()
 const three=code.match(/import\s+\*\s+as\s+T\s+from\s+["']([^"']+)["']/)?.[1]
 if(!three?.startsWith('/node_modules/'))throw Error('无法定位原版 Three.js')
 ctx.T=await import(three)
 s.scene.fog=new ctx.T.FogExp2('#ebdef2',.052)
 s.orbit.enabled=false
 await ctx.restoreAssets()
 const shader=createLayerLight()
 const items=data.wardrobe?.items??[]
 const records=new Map()
 function fit(m,look){
   const layers=[],bands=data.wardrobe?fittedBandKeys(data.wardrobe):null
   for(const item of [...items].reverse()){
     let r=records.get(item.id)
     if(!item.visible){if(r)r.group.visible=false;continue}
     if(!r){
       r=createLayer(ctx.runtime.root,item,m,layers.length,()=>ctx.model,()=>s.render())
       records.set(item.id,r)
       s.figure.group.add(r.group)
     }
     r.group.visible=true
     r.group.userData.ultrahumanGarment={id:item.id,type:item.type,name:item.name}
     r.update(m,item,0,'',layers,null,item.type==='skirt'||item.type==='dress'?bands:null)
     if(r.cloth)layers.push(r.cloth)
   }
   shader(items.filter(i=>i.visible).map(i=>({type:i.type,mesh:records.get(i.id).group.children[0],shift:records.get(i.id).group.position})))
   return underLayer(look,items)
 }
 ctx.clear=()=>{for(const r of records.values()){r.group.removeFromParent();r.dispose()}records.clear()}
 ctx.items=items;ctx.records=records;ctx.fit=fit
 ctx.model=ctx.fitIdentity()
 say('准备完整精度着色器，首次启动可能需要几分钟…')
 s.update(ctx.model,fit(ctx.model,data.look),true)
 const gl=s.renderer.getContext(),e=gl.getExtension('WEBGL_debug_renderer_info')
 ctx.gpu=e&&gl.getParameter(e.UNMASKED_RENDERER_WEBGL)
 if(!ctx.gpu||/swiftshader|llvmpipe|software adapter/i.test(ctx.gpu)||gl.isContextLost())throw Error('硬件 WebGL 不可用，请检查 Chrome 或 Edge 图形加速。')
 if(data.look.animeFace&&!s.figure.animeFaceActive)throw Error('Anime 面部未能启用')

 console.log('READY',ctx.gpu,data.name,records.size,s.figure.animeFaceActive)
 return ctx
}
export async function start(){
 const data=window.localFile??await (await fetch('/play/Lilia-Contact.humanoit')).arrayBuffer()
 const c=window.character=await load(data)
 const {run}=await import('/play/play.mjs')
 await run(c)
}
if(!window.starting){window.starting=true;start().catch(e=>{console.error(e);say('加载失败 · '+e.message)})}
