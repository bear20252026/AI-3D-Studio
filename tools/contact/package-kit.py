"""Assemble the demonstration and audit every local link, file and frame.
Run after both original Humanoit renders and the optional DLL audit."""
import hashlib,io,json,posixpath,re,zipfile
from pathlib import Path
from urllib.parse import unquote,urlsplit
from html.parser import HTMLParser
root=Path(__file__).resolve().parents[2]
salute='output/Contact-runs/2026-12-20T06-58-16-803Z'
archive=root/'output/Lilia-Contact-Kit.zip'
files=set()
def add(*names):
    for name in names:
        assert (root/name).is_file(),name
        files.add(name)
add('制作教程.md','制作教程.html','Render-Contact.cmd','Render-Humanoit.cmd','Build-Native.cmd',
    'output/Lilia-Motion.humanoit','output/Lilia-Contact.humanoit',
    'work/rig/guides.json','work/rig/settled.bin','work/rig/drape.json')
add(*(f'tools/{x}.mjs' for x in 'body couture dragon edition parts references render shoes trim'.split()))
add(*(f'tools/rig/{x}.mjs' for x in 'inspect silk source cages'.split()))
add(*(f'tools/contact/{x}.mjs' for x in 'action baseline bridge contacts drape fitting intersections mesh-pairs native-clip native-test pairs report run save secondary setup study timing-test ui-test verify viewer guide-test'.split()))
add(*(f'tools/contact/{x}' for x in ['layout.json','salute.json','player.html','native/bench.cpp','native/LiliaContact.h','native/LiliaContact.cpp','docs.py','package-kit.py']))
add(*(f'output/Contact/native/{x}' for x in ['bench.exe','benchmark.json','LiliaContact.dll','LiliaContact.lib','regression.json','topology.bin','topology.json','mesh-pairs.json']))
add('output/Lilia-Contact-views/render.json',*(f'output/Lilia-Contact-views/{x}.png' for x in 'back coat face front hero profile quarter rear right'.split()))
for folder in ('output/Contact',salute):
    add(*(folder+'/'+x for x in ['back.mp4','front.mp4','bindings.json','example.json','frame-checks.csv','index.html','measurements.json','nedo.json','poses.json','rig.json','summary.json','weights.bin']))
    add(*(f'{folder}/{g}{f}.f32' for g in ['arm-1','arm1','knit','shell','skirt'] for f in ('-rest','-pose','')))
add(*(f'output/Contact/{x}.json' for x in ['baseline','fit','pairs','timing']))
add(salute+'/native-clip.json')
class Links(HTMLParser):
    def __init__(self,src):
        super().__init__()
        self.src=src
        self.anchors=[]
        self.ids=set()
    def handle_starttag(self,tag,attrs):
        attrs=dict(attrs)
        if 'id' in attrs:self.ids.add(attrs['id'])
        for att in ('href','src','poster'):
            if att not in attrs: continue
            u=urlsplit(attrs[att])
            if u.scheme in ('http','https','data'):continue
            if u.path:
                item=posixpath.normpath(posixpath.join(posixpath.dirname(self.src),unquote(u.path)))
                assert item in files,(self.src,item)
            if u.fragment:self.anchors.append(u.fragment)
for name in files:
    if name.endswith('.html') and 'player.html' not in name:
        h=Links(name)
        h.feed((root/name).read_text(encoding='utf-8'))
        assert set(h.anchors).issubset(h.ids)
    if name.endswith('.mjs'):
        source=(root/name).read_text(encoding='utf-8')
        for imp in re.findall(r"""(?:from\s*|import\(\s*)['"](\.[^'"]+)['"]""",source):
            target=posixpath.normpath(posixpath.join(posixpath.dirname(name),imp))
            assert target in files or target.startswith('humanoit/'),(name,target)
        assert not re.search(r'[cd]:[\\/]users[\\/]',source,re.I),name
digest=lambda data:hashlib.sha256(data).hexdigest()
records={}
with zipfile.ZipFile(archive,'w',compression=zipfile.ZIP_DEFLATED,compresslevel=6) as z:
    for name in sorted(files):
        data=(root/name).read_bytes()
        records[name]=digest(data)
        z.writestr(name,data)
    z.writestr('SHA256SUMS.txt',''.join(f'{h}  {name}\n' for name,h in records.items()))
with zipfile.ZipFile(archive) as z:
    assert z.testzip() is None
    assert set(z.namelist())==files|{'SHA256SUMS.txt'}
    for name in files:
        data=z.read(name)
        assert digest(data)==records[name] and data==(root/name).read_bytes()
        if name.endswith('.humanoit'):
            project=zipfile.ZipFile(io.BytesIO(data))
            assert project.testzip() is None
            assert len(json.loads(project.read('wardrobe.json'))['items'])==24
        if name.endswith('.json'):
            json.loads(data)
    for folder,expected in [('output/Contact',211),(salute,61)]:
        summary=json.loads(z.read(folder+'/summary.json'))
        rows=json.loads(z.read(folder+'/measurements.json'))['logs']
        assert len(rows)==summary['count']==expected
        assert all(r['k']==n and r['after']['total']==0 and len(r['after']['pairs'])==6 for n,r in enumerate(rows))
        assert sum(r['raw']['total'] for r in rows)==summary['beforeTotal']
        assert all(int(s['nb_read_frames'])==s['distinctPng']==expected for s in summary['video'].values())
        if folder==salute:
            native=json.loads(z.read(folder+'/native-clip.json'))
            assert len(native['records'])==len(rows)
            assert all(r['before']==s['raw']['total'] and r['afterCPP']==r['afterJS']==0 for r,s in zip(native['records'],rows))
        print('Frames verified:',expected,'intersections:',summary['beforeTotal'],'->',summary['afterTotal'])
print(len(files)+1,'entries checked.',archive.stat().st_size,'bytes. SHA256',digest(archive.read_bytes()))
