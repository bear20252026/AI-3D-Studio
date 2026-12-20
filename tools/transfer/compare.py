"""Run after the save, without saving any experimental pose or comparison data into it."""
import sys,bpy,json,struct,re,hashlib
import numpy as np
from pathlib import Path
from mathutils.bvhtree import BVHTree
from mathutils.kdtree import KDTree
base=Path(__file__).resolve().parents[2]
out=base/'output'/'Blender-audit'
tmp=base/'work'/'transfer'
key=sys.argv[-1]
stem='Lilia-'+key
def load(p):return json.loads(p.read_text(encoding='utf8'))
src=load(out/'humanoit.json')
def coords(o):
    o=o.evaluated_get(bpy.context.evaluated_depsgraph_get())
    data=o.data
    arr=np.empty(len(data.vertices)*3,np.float32)
    data.vertices.foreach_get('co',arr)
    mat=np.array(o.matrix_world)
    return arr.reshape((-1,3))@mat[:3,:3].T+mat[:3,3]
def bodyData():
    body=next(o for o in bpy.context.scene.objects if o.type=='MESH' and o.name.startswith('Fitted body'))
    loops=np.empty(len(body.data.loops),np.int32)
    body.data.loops.foreach_get('vertex_index',loops)
    return coords(body),loops
def distances(a,b):
    if a.shape==b.shape:
        d=np.linalg.norm(a-b,axis=1)*1000
        if d.max()<.01:return dict(method='per-index',maxMm=float(d.max()),rmsMm=float(np.mean(d**2)**.5))
    def dist(p,q):
        tree=KDTree(len(p))
        for i,x in enumerate(p):tree.insert(x,i)
        tree.balance()
        return np.fromiter((tree.find(x)[2]*1000 for x in q),float)
    d=np.concatenate((dist(a,b),dist(b,a)))
    return dict(method='symmetric nearest vertex',maxMm=float(d.max()),rmsMm=float(np.mean(d**2)**.5))
def ref():
    if key!='Posed':return {}
    path=base/'work'/'contact'/'final.json'
    if not path.exists():return {}
    import base64
    return {x['name']:np.frombuffer(base64.b64decode(x['rest']),'<f4').reshape((-1,3))[:,[0,2,1]]*np.array([1,-1,1]) for x in load(path)['meshes']}
bpy.ops.wm.open_mainfile(filepath=str(out/(stem+'.blend')),load_ui=False)
bpy.context.view_layer.update()
p,t=bodyData()
source=ref()
trees=[]
names=[i['name'] for i in src['items']]
recs={}
groups=['hair','wing','tail','cloth']
def group(name):
    if name.startswith(('Silk','Halo')):return 'hair'
    if 'Wing' in name:return 'wing'
    if 'Tail' in name:return 'tail'
    if re.search(r'Amethyst|Bomber|skirt|high tops',name):return 'cloth'
    return None
for o in bpy.context.scene.objects:
    if o.type!='MESH':continue
    ext=o.get('ultrahumanGarment')
    name=ext.get('name') if ext and hasattr(ext,'get') else o.name
    if name not in names:continue
    points=coords(o)
    recs[name]={'vertices':len(points)}
    if name in source:recs[name]['viewDiff']=distances(points,source[name])
    if group(name):
        tri=np.empty(3*len(o.data.loop_triangles),np.int32)
        o.data.loop_triangles.foreach_get('vertices',tri)
        trees.append((group(name),name,BVHTree.FromPolygons(points.tolist(),tri.reshape((-1,3)).tolist(),all_triangles=True)))
counts={a+'-'+b:0 for j,a in enumerate(groups) for b in groups[j+1:]}
pairs={}
for a,na,ta in trees:
    for b,nb,tb in trees:
        if groups.index(a)>=groups.index(b): continue
        hits=ta.overlap(tb)
        counts[a+'-'+b]+=len(hits)
        if hits:pairs[na+' vs '+nb]=len(hits)
result={'layers':recs,'collisionMeshes':len(trees),'intersections':counts,'hits':pairs}
print('CROSS GROUP',len(trees),counts,flush=True)
if key=='Posed':
    bpy.ops.wm.read_factory_settings(use_empty=True)
    path=out/'Lilia-BodyCheck.glb'
    assert bpy.ops.import_scene.gltf(filepath=str(path),merge_vertices=False,import_pack_images=True)=={'FINISHED'}
    bpy.context.view_layer.update()
    q,s=bodyData()
    extra=[o.name for o in bpy.context.scene.objects if o.type=='MESH' and (o.get('ultrahumanGarment') or o.name in names)]
    result['pairedBody']=dict(vertices=[len(p),len(q)],faces=[len(t)//3,len(s)//3],sameFaceIndices=bool(np.array_equal(t,s)),diff=distances(p,q),remainingLayers=extra)
    print('PAIRED BODY',result['pairedBody'],flush=True)
(out/(stem+'-comparison.json')).write_text(json.dumps(result,ensure_ascii=False,indent=2),encoding='utf8')

