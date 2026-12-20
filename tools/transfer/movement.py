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

from mathutils import Matrix,Vector
arm=max((o for o in bpy.context.scene.objects if o.type=='ARMATURE'),key=lambda o:len(o.data.bones))
def group(n):
    if n.startswith(('Silk','Halo')):return 'hair'
    if 'Wing' in n:return 'wing'
    if 'Tail' in n:return 'tail'
    if re.search(r'Amethyst|Bomber|skirt|high tops',n):return 'cloth'
    return None
data={}
groups=['hair','wing','tail','cloth']
for o in bpy.context.scene.objects:
    if o.type!='MESH':continue
    ext=o.get('ultrahumanGarment')
    name=ext.get('name') if ext and hasattr(ext,'get') else o.name
    kind=group(name)
    if not kind and name!='Fitted body':continue
    tri=np.empty(3*len(o.data.loop_triangles),np.int32)
    o.data.loop_triangles.foreach_get('vertices',tri)
    data[name]=[o,kind or 'body',tri.reshape((-1,3)).tolist(),coords(o)]
assert len(data)==21
def measure(id,ops):
    from math import radians
    saved={}
    for name,axis,angle in ops:
        pb=arm.pose.bones[name]
        saved[name]=pb.matrix_basis.copy()
        loc=arm.matrix_world@pb.head.copy()
        M=Matrix.Translation(loc)@Matrix.Rotation(radians(angle),4,axis)@Matrix.Translation(-loc)
        pb.matrix=arm.matrix_world.inverted()@M@arm.matrix_world@pb.matrix
        bpy.context.view_layer.update()
    trees={}
    move={}
    for name,(o,g,tris,baseP) in data.items():
        now=coords(o)
        d=np.linalg.norm(now-baseP,axis=1)*1000
        move[name]=dict(peakMm=round(float(d.max()),3),affected=int(np.sum(d>.1)),p95Mm=round(float(np.percentile(d,95)),3))
        trees[name]=BVHTree.FromPolygons(now.tolist(),tris,all_triangles=True)
    counts={a+'-'+b:0 for j,a in enumerate(groups) for b in groups[j+1:]}
    pairs={}
    bodyHits={}
    for a,A in trees.items():
        k=data[a][1]
        if k=='body':continue
        contacts=len(A.overlap(trees['Fitted body']))
        if contacts:bodyHits[a]=contacts
        for b,B in trees.items():
            l=data[b][1]
            if l=='body' or groups.index(k)>=groups.index(l):continue
            hits=len(A.overlap(B))
            counts[k+'-'+l]+=hits
            if hits:pairs[a+' | '+b]=hits
    for n,m in saved.items():
        arm.pose.bones[n].matrix_basis=m
    bpy.context.view_layer.update()
    print(id,counts,flush=True)
    return dict(case=id,worldRotationDegrees=ops,intersections=counts,total=sum(counts.values()),pairs=pairs,bodyOverlapCandidates=bodyHits,displacement=move)
tests=[
    ('bind',[]),('turnHead',[('head','Z',30)]),('leftArm',[('upperarm_l','Y',-35)]),
    ('leftThigh',[('thigh_l','X',-35)]),('rightArm',[('upperarm_r','Y',35)]),
    ('bothArms',[('upperarm_l','Y',-45),('upperarm_r','Y',45)]),
    ('combined',[('upperarm_l','Y',-35),('head','Z',-25),('thigh_l','X',-35)])
]
records=[measure(n,ops) for n,ops in tests]
result={'key':key,'tests':records,'returnToBindMm':float(1000*np.linalg.norm(bodyData()[0]-p,axis=1).max())}
if key=='FullRig':
    bpy.ops.wm.read_factory_settings(use_empty=True)
    glb=out/'Lilia-BodyCheck.glb'
    assert bpy.ops.import_scene.gltf(filepath=str(glb),merge_vertices=False,import_pack_images=True)=={'FINISHED'}
    bpy.context.view_layer.update()
    q,s=bodyData()
    result['fullVsUnclothedTopology']=dict(fullTriangles=len(t)//3,checkTriangles=len(s)//3,sameIndices=bool(np.array_equal(t,s)),sameVerticesCount=len(p)==len(q),sameConnectivity=bool(np.array_equal(np.sort(t.reshape(-1,3),axis=1),np.sort(s.reshape(-1,3),axis=1))))
(out/(stem+'-movement.json')).write_text(json.dumps(result,ensure_ascii=False,indent=2),encoding='utf8')

