const icons={
 coat:'M9 3 3 6 1 11l5 2 1-2v10h10V11l1 2 5-2-2-5-6-3a3 3 0 0 1-6 0Z',
 cam:'M3 7h4l2-3h6l2 3h4v13H3Z M16 13a4 4 0 1 1-8 0 4 4 0 1 1 8 0',
 file:'M2 6h8l2 3h10l-2 11H4Z M12 16V9 M9 12l3-3 3 3',
 info:'M4 19V9m8 10V4m8 15v-7',pause:'M8 5v14m8-14v14',close:'M6 6l12 12M6 18 18 6',
 play:'M7 4v16l13-8Z',arrow:'M5 12h14m-5-5 5 5-5 5',
 star:'M12 1 14 9 22 12 14 15 12 23 10 15 2 12 10 9Z M5 5 7 7M17 17l2 2M5 19l2-2M17 7l2-2'
}
const icon=k=>'<svg viewBox="0 0 24 24" aria-hidden="true"><path d="'+icons[k]+'"/></svg>'
const btn=(name,k,t)=>'<button data-do="'+name+'" title="'+t+'" aria-label="'+t+'">'+icon(k)+'</button>'
export function interfaceFor({c,a,g,on,viewMode,home,pause,open,jump,keys}){
 const root=document.getElementById('ui'),$=s=>root.querySelector(s)
 root.className=''
 root.innerHTML=`<header><div class="brand"><span>${icon('star')}</span><div><h1>云上花庭</h1><small id="who"></small></div></div>
 <nav><button data-do="wardrobe" aria-label="衣橱">${icon('coat')} 衣橱 <kbd>C</kbd></button>
 ${btn('camera','cam','视角选择 · V')}${btn('open','file','打开 .humanoit 角色')}${btn('info','info','运行状态 · I')}${btn('pause','pause','暂停或继续 · Esc')}</nav></header>
 <aside id="wardrobe" hidden>
 <div class="cap"><h2>衣橱</h2>${btn('close','close','收起')}</div>
 <div class="presets"><button data-style="original">原装</button><button data-style="sport">轻运动</button><button data-style="garden">花庭</button></div>
 <div class="scroll"></div><p>点击单件穿脱，同部位服装自动替换。</p></aside>
 <aside id="camera" hidden><div class="cap"><h2>镜头</h2>${btn('close','close','收起')}</div>
 <div class="presets"><button data-do="front">正面</button><button data-do="back">跟随</button><button data-do="face">特写</button></div>
 <p>左键拖动旋转，右键拖动调整高度，滚轮缩放。按 V 切换前后视角。</p><button class="wide" data-do="home">回到庭院中央 <kbd>R</kbd></button></aside>
 <aside id="info" hidden><div class="cap"><h2>运行状态</h2>${btn('close','close','收起')}</div>
 <div id="metrics"></div><label>庭院风速 <output></output></label><input aria-label="风速" type="range" min="0" max="8" step=".1" value="1.8">
 <button class="wide" data-do="reconnect">重连 ThreadFit</button><p>按 H 隐藏或恢复界面。修改穿搭只对当前场景生效。</p></aside>
 <div id="paused" hidden><h2>已暂停</h2><button data-do="pause">${icon('play')}继续探索</button></div>
 <div id="toast" hidden></div>
 <footer><button class="state" data-do="info"><i></i><span id="status">待机</span><span id="cloth"></span></button>
 <div class="keys"><span><kbd>W A S D</kbd>移动</span><span><kbd>Shift</kbd>奔跑</span><span><kbd>空格</kbd>跳跃</span><span><kbd>拖动</kbd>旋转</span><span><kbd>滚轮</kbd>缩放</span></div></footer>
 <input id="project" type="file" accept=".humanoit" hidden>`
 $('#who').textContent=c.s.name||'Humanoit'
 const groups=a.groups
 const names={coat:'外套',top:'上装',bottom:'下装',dress:'连衣裙',feet:'鞋履',socks:'袜子',belt:'腰饰',ornament:'发饰',wings:'双翼',tail:'尾部',horns:'龙角',other:'其他'}
 const slots=[...new Set(groups.filter(set=>set.slot!=='features').map(set=>set.slot))]
 const list=$('.scroll')
 for(const cat of [['上装与外套',['top','coat','dress']],['下装与鞋袜',['bottom','socks','feet']],['配饰与特征',slots.filter(k=>!['top','coat','dress','bottom','socks','feet'].includes(k))]]){
   const entries=groups.filter(set=>cat[1].includes(set.slot))
   if(!entries.length)continue
   const title=document.createElement('h3');title.textContent=cat[0];list.append(title)
   for(const set of entries){
     const b=document.createElement('button');b.className='garment';b.dataset.item=groups.indexOf(set)
     const span=document.createElement('span');span.textContent=set.label
     const small=document.createElement('small');small.textContent=names[set.slot]||set.slot
     b.append(small,span);list.append(b)
   }
 }
 function refresh(){
   for(const b of list.querySelectorAll('[data-item]'))b.setAttribute('aria-pressed',groups[b.dataset.item].active)
 }
 refresh()
 let panel=null,timer,prev=''
 function close(){if(!panel)return false;panel.hidden=true;panel=null;return true}
 function toggle(id){const same=panel?.id===id;close();if(!same){panel=$('#'+id);panel.hidden=false;root.classList.remove('off')}}
 function toast(t){clearTimeout(timer);$('#toast').textContent=t;$('#toast').hidden=false;timer=setTimeout(()=>$('#toast').hidden=true,4000)}
 function hide(){root.classList.toggle('off')}
 const actions={home,close,pause,wardrobe:()=>toggle('wardrobe'),camera:()=>toggle('camera'),info:()=>toggle('info'),open:()=>$('#project').click(),reconnect:a.reconnect}
 on(root,'click',e=>{
   const b=e.target.closest('button');if(!b)return
   b.blur()
   if(b.dataset.item!==undefined){a.select(groups[b.dataset.item]);refresh()}
   if(b.dataset.style){a.preset(b.dataset.style);refresh()}
   const name=b.dataset.do
   if(name){if(actions[name])actions[name]();else viewMode(name)}
 })
 on($('#project'),'change',e=>{open(e.target.files[0]);e.target.value=''})
 on($('input[type=range]'),'input',e=>g.wind=Number(e.target.value))
 function update(){
   const st=a.solver.stats,paused=g.paused
   if($('#paused').hidden===paused){$('#paused').hidden=!paused;$('nav [data-do=pause]').innerHTML=icon(paused?'play':'pause')}
   const state=(paused?'暂停':g.action)+' · '+st.state
   if(prev!==state){
     $('#status').textContent=paused?'暂停':g.action
     $('#cloth').textContent='ThreadFit '+st.state;prev=state
     $('.state').classList.toggle('ok',st.state==='实时')
   }
   if(panel?.id==='info'){
     $('#metrics').textContent=[
       'Humanoit   /   '+(c.stage.figure.animeFaceActive?'Anime':'Studio'),
       '画面    '+g.fps.toFixed(1)+' FPS',
       '移动    '+g.speed.toFixed(2)+' m/s      高度    '+g.y.toFixed(2)+' m',
       'ThreadFit   /   '+st.state,'控制点    '+st.count+'     物理步    '+st.ticks,
       '耗时    '+st.ms.toFixed(1)+' ms / '+st.steps+' 步',
       '最大单轴位移    '+(1000*st.peak).toFixed(1)+' mm',
       '附属件接触    '+a.contacts.stats.state+'    '+a.contacts.stats.steps+' 步'
     ].join('\n')
     $('output').textContent=g.wind.toFixed(1)+' m/s'
   }
 }
 return {update,toggle,close,toast,hide,dispose(){clearTimeout(timer);root.replaceChildren()}}
}
