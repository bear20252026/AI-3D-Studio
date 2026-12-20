from pathlib import Path
from hashlib import sha256
from html import escape
import json
base=Path(__file__).resolve().parents[2]
out=base/'output'/'Blender-audit'
get=lambda s:json.loads((out/s).read_text(encoding='utf8'))
files=['../Lilia-Contact.humanoit','Lilia-Posed.glb','Lilia-FullRig.glb','Lilia-Posed.blend','Lilia-FullRig.blend']
sums={n:sha256((out/n).read_bytes()).hexdigest() for n in files}
assert sums[files[0]]=='4cd3e96b4fb3d62b1fb594d780a054740aa6598be720d965a37fbcd5d6e0a39a'
(out/'SHA256SUMS.txt').write_text(''.join(f'{s}  {n}\n' for n,s in sums.items()))
posed=get('Lilia-Posed-audit.json')
full=get('Lilia-FullRig-audit.json')
for v in (posed,full):
    assert len(v['motion'])==30 and all(x['movedVertices']>0 for x in v['motion'])
    assert v['wardrobeCount']==24 and all(x['hideSeparately'] for x in v['wardrobe'].values())
    assert len(v['renderImages'])==324 and all(x['packed'] for x in v['renderImages'])
assert len(full['expressionTests'])==51 and all(x['changed']>0 for x in full['expressionTests'])
def table(head,rows):
    cells=lambda row,tag:''.join(f'<{tag}>{escape(str(item))}</{tag}>' for item in row)
    return '<div class="scroll"><table><thead><tr>'+cells(head,'th')+'</tr></thead><tbody>'+''.join('<tr>'+cells(row,'td')+'</tr>' for row in rows)+'</tbody></table></div>'
def frame(path,note):
    assert (out/path).exists(),path
    return f'<figure><a href="{path}" target="_blank"><img src="{path}" alt="{note}"></a><figcaption>{note}</figcaption></figure>'
def pair(l,r):
    return '<div class="two">'+frame(*l)+frame(*r)+'</div>'
def imported(label,view):return f'Ll' if False else f'Lilia-{label}-{view}.png'
def triple(view):
    return '<div class="three">'+frame('../Lilia-Contact-views/'+view+'.png','Humanoit · 原版 Anime')+frame(imported('Posed',view),'Blender · 当前姿势版')+frame(imported('FullRig',view),'Blender · 完整骨架版')+'</div>'
def data(k):return get('Lilia-'+k+'-movement.json')['tests']
fp=data('FullRig')
pp=data('Posed')
assert fp[-1]['total']==464 and pp[-1]['total']==422
styles="""
*{box-sizing:border-box}body{margin:0;background:#f5f4f9;font:16px/1.8 "Segoe UI","Microsoft YaHei",sans-serif;color:#282232}main,header>div{max-width:1200px;padding:0 32px;margin:auto}header{color:white;background:linear-gradient(115deg,#261b3a,#493862);padding:42px 0 36px}small{font:13px Consolas,sans-serif;color:#d9cbf0;letter-spacing:.12em}h1{line-height:1.2;margin:14px 0 20px;font-size:clamp(28px,4vw,46px)}header p{max-width:840px;color:#f5f0ff}a{color:#603d96;text-underline-offset:4px}.links{display:flex;flex-wrap:wrap;gap:12px;margin-top:24px}.links a,button{border-radius:6px;text-decoration:none;color:#fff;border:1px solid #cabae6;padding:6px 14px;font-size:15px}.links a:first-child,button{color:#392451;background:white}button{cursor:pointer;margin:0 8px 8px 0}button.on{background:#503379;color:white;border-color:#503379}h2{font-size:25px;margin:34px 0 12px;line-height:1.5}h3{font-size:18px;color:#503379}em{font-style:normal;color:#953b25;font-weight:600}figure{margin:0;background:#dddbe7;border-radius:9px;overflow:hidden}figure img{width:100%;display:block}figure a{display:block}figcaption{font-size:14px;color:#3e3154;background:#fff;padding:11px 16px}.two,.three{display:grid;gap:14px;grid-template-columns:repeat(2,minmax(0,1fr));margin:14px 0}.three{grid-template-columns:repeat(3,minmax(0,1fr))}.scroll{overflow:auto}table{width:100%;border-collapse:collapse;background:white;font-size:15px;min-width:530px}th,td{padding:10px 16px;text-align:left;border-bottom:1px solid #eae7f2;font-variant-numeric:tabular-nums}th{color:#43296b;background:#e8e2f2}tr:hover td{background:#f6f2ff}details{padding:12px 18px;background:#fff;margin:12px 0}summary{color:#51357c;cursor:pointer;font-weight:600}footer{border-top:1px solid #ddd5e8;font-size:14px;padding:22px 0 40px;margin-top:36px}section{margin-bottom:40px}.data a{margin-right:16px}.fine{font-size:14px;color:#5a5169}.important{background:#fff2e8;border-left:4px solid #b34829;padding:12px 20px}code{font-size:14px;overflow-wrap:anywhere}@media(max-width:740px){main,header>div{padding:0 14px}.two,.three{grid-template-columns:1fr}.three figure img{max-height:64vh;object-fit:contain}h2{font-size:22px}}
"""
s=f"""<!doctype html><html lang="zh-CN"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>霜翎 03 · Blender 迁移实测</title><style>{styles}</style></head>
<body><header><div><small>HUMANOIT　→　BLENDER 5.2.2 LTS　 /　 LILIA 03</small>
<h1>霜翎 · Blender 导入保真度测试</h1>
<p>两份工程均已保存并重新打开。人体、24 个穿戴与附件图层、十指关节可以独立操作。原版动漫脸和附加动力学未随 GLB 迁移。完整骨架版的双臂穿出了衣袖，不能直接用作游戏成品。</p>
<div class="links"><a href="Lilia-Posed.blend">当前姿势版 · 342 骨</a><a href="Lilia-FullRig.blend">完整骨架版 · 1,185 骨</a><a href="../Lilia-Contact.humanoit">原版工程</a><a href="#motion">查看动作测试</a></div></div></header>
<main><h2>01　原版与两种导出结果</h2>
<div><button class="on" data-mode="hero">全身</button><button data-mode="face">脸与眼睛</button><button data-mode="rear">背面与龙尾</button></div>
<div id="hero">{triple('hero')}</div><div id="face" hidden>{triple('face')}</div>
<div id="rear" hidden>{pair(('../Lilia-Contact-views/rear.png','Humanoit · 原版后侧视图'),('Lilia-Posed-rear.png','Blender · 当前姿势后侧视图'))}</div>
<p class="fine">点击图片可打开原图。Blender 使用原样导入的材质，在临时中性灯光下用 Cycles 渲染。原版参考来自同一工程的 Full Anime 视口。相机和灯光不同，不作像素颜色误差判定。预览灯光、相机与测试动作均未写入交付工程。</p>
<p>正面轮廓可辨认，发束、翼膜、尾鳞和饰品都有独立几何。脸回到 Creator 的底层造型，眼睛大小、鼻口比例、描线和色阶发生变化。刘海明显遮眼。根据原版 <a href="../../humanoit/docs/reference-fit.md">渲染说明</a>，Anime 插画面部与灯光留在视口。单独调整 Blender 灯光无法恢复整个造型。</p>
{table(['项目','当前姿势版','完整骨架版'],[
('原版导出项','Rigged model','Animation rig · 表情模式'),('绑定状态','保持项目姿势','中性 A 姿势'),('原版人体与面部骨骼','342','1,185'),('可测试表情形态键','0','51 / 51 有网格响应'),('人体顶点 / 三角形','73,434 / 142,036','56,742 / 108,820'),('原版穿戴图层','24 / 24','24 / 24'),('嵌入的图像 / 材质','324 / 164','324 / 164'),('独立指关节测试','30 / 30 有响应','30 / 30 有响应'),('自定义头发 / 翼 / 尾辅助骨','0 / 32、0 / 26、0 / 12','0 / 32、0 / 26、0 / 12'),('已有动作片段 / 布料解算器','0 / 0','0 / 0')])}
<h2>02　人体与衣服能否拆开</h2>
<p><b>可以分开编辑和隐藏。</b> 24 个对象和人体没有共用同一网格数据，分别隐藏均成功。全部隐藏后，两个版本的人体顶点变化都是 0 毫米。衣服仍使用人体的骨架变形。没有测试缝线打开、手抓布料或实际穿脱动作。</p>
<p>关闭全部穿戴层后从原版独立导出人体对照。完整骨架版与人体对照的 56,742 个顶点数量、108,820 个三角形的索引序列全部一致，未发现因服装覆盖而删除的人体三角形。该结论只相对于同一版原生人体模板。当前姿势版在穿戴时增加了 16,692 个细分顶点，原有基础顶点位置最大变化约 0.84 毫米。隐藏衣服不会撤销已烘焙的贴合变化。</p>
<p class="important"><em>完整骨架版有明显穿袖。</em> 原版 GLB 中，人体左右跨度从约 626 毫米变成 901 毫米，左右袖子整体跨度仍约 633 毫米。Blender 读回的人体与各自 GLB 的三角形索引完全一致，最大顶点坐标差均小于 0.001 毫米。错位在导入之前就已经存在。</p>
<details><summary>24 个图层及权重信息</summary>{table(['图层','顶点','可单独隐藏','权重总和最高的关节（完整骨架）'],[(n,d['objects'][0]['vertices'],'是' if d['hideSeparately'] else '否',d['objects'][0]['major'][0][0]) for n,d in full['wardrobe'].items()])}</details>
<h2>03　手指与表情</h2>
{pair(('Lilia-FullRig-hand.png','完整骨架 · 初始左手'),('Lilia-FullRig-bend.png','仅转动左手食指第二节 · 演示角度 45°'))}
<p>两份工程各独立旋转 30 个指关节，每次绕 Blender 骨骼局部 X 轴转 15°，记录后立刻还原。检查以该指骨骼为最大影响且权重至少为 0.5 的人体顶点。完整骨架版目标指区峰值范围为 1.85 至 8.02 毫米。十个指根测试中，同手其他指区有小幅跟随，最大为 2.40 毫米。另一只手的测试区域未检测到移动。测试后人体恢复误差为 0。能够分关节操控，尚未验证握拳、对掌、碰撞与抓取。</p>
<details><summary>完整骨架 · 30 个关节的实际位移</summary>{table(['关节','目标指区峰值 mm','同手其他指区峰值 mm','对侧手峰值 mm'],[(x['bone'],round(x['maxMm'],3),round(x['otherSameHandMm'],3),round(x['oppositeHandMm'],3)) for x in full['motion']])}</details>
<details><summary>完整骨架 · 51 个表情的实际响应</summary><p>分别将形态键设为 1，测量后恢复。记录的是人体网格响应，不能据此推断表情的美术质量。</p>{table(['形态键','最大位移 mm','位移超过 0.05 mm 的顶点数'],[(x['name'],round(x['maxMm'],3),x['changed']) for x in full['expressionTests']])}</details>
<h2 id="motion">04　头发、翅膀、龙尾和物理表现</h2>
<p>逐项核对原工程附带的 <a href="../Contact/rig.json">辅助骨骼列表</a>。两份文件都没有 Silk、Wing 和 Tail 三套专用骨链。完整人体骨架中带 Hair 字样的面部关节不等同于原来的长发骨链。原附加动态、NeDO 缓存与外部双向碰撞程序没有随原生 GLB 一起运行。两份文件只检测到骨架修改器，没有动作片段。原工程的外部演示缓存并非原版动作库中选定的动画。</p>
<p>完整骨架版在单独抬左腿 35° 时，尾部有 20,354 个顶点移动超过 0.1 毫米，最大位移为 419.21 毫米。仅转头 30° 时，左翼也有 347 个顶点受影响。尾巴和翅膀出现了不合理的骨骼跟随。</p>
{table(['测试姿势','当前姿势版相交对数','完整骨架版相交对数'],[(n,a['total'],b['total']) for n,a,b in zip(['初始','转头 30°','左臂外展 35°','左腿抬起 35°','右臂外展 35°','双臂外展 45°','左臂与左腿各 35°，头反向转 25°'],pp,fp)])}
<p>上表只计头发、翼、尾和衣物四类之间的六种组合。完整骨架版组合测试中，刘海与右侧外套有 113 对相交，右侧卷发与右侧外套有 351 对。两个版本在初始姿势下的六组交叉均为零。</p>
{pair(('Lilia-FullRig-combined.png','完整骨架 · 临时组合姿势'),('Lilia-FullRig-cross.png','右侧衣领附近的发束拉扯与穿插'))}
<p class="fine">采用 Blender 的三角形包围盒树检查实际变形后的网格。数量指三角形对数，不能换算成穿透深度或问题个数。上表不包括人体与服装、同类自相交和两帧之间的连续碰撞。另测人体与附件，初始姿势版有 2,833 对候选交叉，完整骨架版有 4,126 对，包含鞋内、衣物贴身区域与发根接合等，需要结合画面判读。测试不包含重绑和纠错。</p>
<h2>05　复核文件</h2><p class="data"><a href="Lilia-Posed.glb">当前姿势 GLB</a><a href="Lilia-FullRig.glb">完整骨架 GLB</a><a href="GLB-check.json">几何差异</a><a href="SHA256SUMS.txt">文件校验</a></p>"""
for k,n in [('Posed','当前姿势版'),('FullRig','完整骨架版')]:
    s+=f'<p class="data">{n}　'+''.join(f'<a href="Lilia-{k}-{x}.json">{t}</a>' for x,t in [('import','导入清单'),('audit','骨骼与手指'),('comparison','静态检测'),('movement','动作检测')])+'</p>'
s+="""<footer>Humanoit 29ef3b4d · 原版 Full Anime 硬件视口 · 2048 像素贴图设置 · Blender 5.2.2 LTS 内置 glTF 导入器。原始 .humanoit 工程 SHA-256 前后相同，未修改原版仓库。文件含用户提供的参考素材或角色数据，供本地审阅。</footer>
</main><script>const buttons=document.querySelectorAll('[data-mode]'); for(const b of buttons)b.addEventListener('click',()=>{for(const t of buttons){document.getElementById(t.dataset.mode).hidden=t!==b;t.classList.toggle('on',t===b)}})</script></body></html>"""
(out/'index.html').write_text(s,encoding='utf8')

