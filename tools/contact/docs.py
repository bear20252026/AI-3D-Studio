"""Build the offline guide. Requires Python 3.10+ and markdown-it-py."""
from pathlib import Path
from markdown_it import MarkdownIt
import re
root = Path(__file__).resolve().parents[2]
md = (root/'制作教程.md').read_text(encoding='utf-8')
html = MarkdownIt('commonmark', {'html':False}).enable('table').render(md)
hero, *sections = html.split('<h2>')
title, sub, links, pic = re.findall(r'<(?:h1|p)>(.*?)</(?:h1|p)>',hero,re.S)
menu = []
body = []
for section in sections:
    name,text = section.split('</h2>',1)
    num,heading = name.split('　',1)
    menu.append(f'<a href="#s{num}"><small>{num}</small>{heading}</a>')
    text=re.sub(r'<p>(<img [^>]*>)</p>', r'<figure>\1</figure>',text)
    text=text.replace('<table>','<div class="scroll"><table>').replace('</table>','</table></div>')
    body.append(f'<section id="s{num}"><h2><small>{num}</small>{heading}</h2>{text}</section>')
style = """
*{box-sizing:border-box}html{scroll-padding-top:18px}body{margin:0;color:#262136;background:#faf9fc;font:16px/1.9 "Segoe UI","Microsoft YaHei",sans-serif;overflow-wrap:anywhere}a{color:#64418f;text-underline-offset:.22em}a:hover{color:#a24279}strong{font-weight:650;color:#211833}
header{background:linear-gradient(115deg,#221934 22%,#533e74 62%,#a998ce)}.hero{max-width:1220px;min-height:458px;margin:auto;display:grid;grid-template-columns:1.32fr 1fr;align-items:center;padding:0 36px;color:white}.hero img{mask-image:radial-gradient(ellipse 50% 95% at center, #000 71%, transparent 99%);object-fit:contain;width:100%;height:486px;display:block;filter:drop-shadow(10px 14px 14px #1e123124)}.kicker{font-size:12px;font-weight:600;letter-spacing:.22em;color:#e0c4fa}.hero p{color:#efeafa;line-height:2.1;font-size:15px}.hero strong{color:#fff}.hero h1{font-size:clamp(33px,3.8vw,56px);letter-spacing:.012em;line-height:1.27;max-width:9.3em;margin:22px 0}.buttons{display:flex;flex-wrap:wrap;gap:10px;font-size:14px;margin-top:30px}.buttons a{color:#fff;border:1px solid #ffffff66;padding:6px 14px;border-radius:6px;text-decoration:none}.buttons a:first-child,.buttons a:hover{background:#faf4ff;color:#39244d}
.wrap{max-width:1220px;padding:0 36px;margin:54px auto;display:grid;grid-template-columns:284px minmax(0,1fr);gap:56px}nav{position:sticky;top:24px;max-height:calc(100vh - 48px);overflow:auto;align-self:start;font-size:14px}nav a{display:block;padding:8px 8px 8px 13px;color:#594f63;text-decoration:none;border-left:2px solid #e4deef}nav .active,nav a:hover{color:#53298c;border-color:#6d41a3;background:#efe9f7}small{display:inline-block;color:#906abe;letter-spacing:.04em;margin-right:12px;font-family:Consolas,monospace}nav b{display:block;margin:0 0 15px 14px;letter-spacing:.14em}nav footer{padding:22px 0 0 15px;color:#746880;font-size:12px}main{min-width:0}h2{font-size:27px;line-height:1.45;margin:0 0 22px;letter-spacing:.01em}h2 small{font-size:.77em;font-weight:500}section{margin-bottom:52px;padding-bottom:32px;border-bottom:1px solid #ded7ea}section:after{content:"";display:table;clear:both}p{margin:16px 0}ul,ol{padding-left:1.45em}li{margin:.68em 0;padding-left:.28em}li::marker{color:#714999;font-weight:600}code,pre{font:14px/1.7 Consolas,monospace}code{background:#ede8f4;color:#51376e;padding:.16em .3em;border-radius:3px}pre{padding:18px 20px;background:#282038;color:#fff;overflow:auto;border-radius:8px}pre code{padding:0;color:inherit;background:none}figure{margin:18px 0;background:linear-gradient(135deg,#eae3f4,#c8c2dc);border-radius:10px;overflow:hidden}figure img{display:block;object-fit:contain;max-height:520px;width:100%}#s03 figure,#s10 figure{width:42%;float:right;margin:5px 0 22px 30px}#s04 figure img{max-height:580px}.scroll{overflow:auto;margin:22px 0}table{border-collapse:collapse;background:white;font-size:14px;line-height:1.7;width:100%}td,th{text-align:left;padding:11px 14px;border-bottom:1px solid #e3dced;vertical-align:top}td:first-child{width:24%;font-weight:600}th{background:#eee9f4;color:#4c355f}#s09 td:first-child{width:43%}#s07 td:first-child{width:12%}#s07 th:nth-child(3){width:17%}#toplink{display:inline-block;margin-bottom:50px}
@media(max-width:1020px){.wrap{display:block;margin:28px auto}nav{position:static;display:grid;grid-template-columns:1fr 1fr;margin-bottom:36px;max-height:none}nav b,nav footer{display:none}.hero{min-height:0;padding:40px 24px}.hero img{height:340px}}
@media(max-width:680px){.wrap{padding:0 18px}.hero{display:flex;flex-direction:column;padding:34px 20px 0}.hero img{height:316px;mask-image:none}.buttons{gap:6px}.buttons a{padding:5px 9px;font-size:13px}nav{grid-template-columns:1fr}h2{font-size:22px}p,li{font-size:15px}#s03 figure,#s10 figure{float:none;width:100%;margin:12px 0}figure img{max-height:390px}td,th{padding:8px}table{min-width:480px}}
@media print{header{background:#fff}.hero *{color:black!important}nav,.buttons,#toplink{display:none}.wrap{display:block;padding:0}.hero{min-height:0}.hero img{height:320px}section{break-before:page;border:none}tr,figure,pre{break-inside:avoid}pre{white-space:pre-wrap;background:#eee;color:black}body{font-size:11pt}}
"""
script = """
const items = [...document.querySelectorAll('nav a')];
const parts = [...document.querySelectorAll('section')];
function mark(){
 let k=0;
 parts.forEach((e,i)=>{if(e.getBoundingClientRect().top<=100)k=i});
 items.forEach((a,i)=>a.classList.toggle('active',k===i));
}
addEventListener('scroll',mark,{passive:true});mark();
"""
links=links.replace('　','')
doc=f"""<!doctype html>
<html lang="zh-CN"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>霜翎 03 · {title}</title><style>{style}</style></head>
<body id="top"><header><div class="hero"><div><div class="kicker">HUMANOIT　 /　 角色制作手册</div><h1>从原画到龙翼角色<br>绑定、布料与碰撞</h1><p>{sub}</p><div class="buttons">{links}</div></div>{pic}</div></header>
<div class="wrap"><nav aria-label="教程目录"><b>章节目录</b>{''.join(menu)}<footer>LILIA　 /　 03　 ·　 FULL ANIME</footer></nav>
<main>{''.join(body)}<a id="toplink" href="#top">↑ 返回页首</a></main></div><script>{script}</script></body></html>"""
(root/'制作教程.html').write_text(doc,encoding='utf-8')
