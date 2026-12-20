"""Read a saved .blend and exercise independent fingers, visibility and geometry. Tests are never saved."""
import sys,bpy,math,json,re,hashlib,numpy as np
from pathlib import Path
from mathutils import Quaternion
from collections import Counter
base=Path(__file__).resolve().parents[2]
out=base/'output'/'Blender-audit'
tmp=base/'work'/'transfer'
key=sys.argv[-1]
stem='Lilia-'+key
load=lambda p:json.loads(p.read_text(encoding='utf8'))
src=load(out/'humanoit.json')
aux=load(base/'output'/'Contact'/'rig.json')
summary=load(out/(stem+'-import.json'))
bpy.ops.wm.open_mainfile(filepath=str(out/(stem+'.blend')),load_ui=False)
scene=bpy.context.scene
mesh=[o for o in scene.objects if o.type=='MESH']
arm=max((o for o in scene.objects if o.type=='ARMATURE'),key=lambda o:len(o.data.bones))
body=next(o for o in mesh if o.name.startswith('Fitted body'))
names={b.name for b in arm.data.bones}
def report(o):
    obj=o.get('ultrahumanGarment')
    return obj.get('name') if obj is not None and hasattr(obj,'get') else o.name
def coords(o):
    evalobj=o.evaluated_get(bpy.context.evaluated_depsgraph_get())
    data=evalobj.data
    array=np.empty(len(data.vertices)*3,np.float32)
    data.vertices.foreach_get('co',array)
    mat=np.array(evalobj.matrix_world)
    return array.reshape((-1,3))@mat[:3,:3].T+mat[:3,3]
def topology(o):
    t=np.empty(len(o.data.loops),np.int32)
    o.data.loops.foreach_get('vertex_index',t)
    return t
def keynames(o):
    return [k.name for k in o.data.shape_keys.key_blocks][1:] if o.data.shape_keys else []
def stats(o):
    vg={g.index:g.name for g in o.vertex_groups}
    sums=Counter()
    unweighted=0
    for v in o.data.vertices:
        total=0
        for g in v.groups:
            if g.weight>1e-5:
                total+=g.weight
                sums[vg[g.group]]+=g.weight
        if total<1e-5: unweighted+=1
    return dict(jointCount=len(sums),unweighted=unweighted,major=[(k,round(w/len(o.data.vertices),4)) for k,w in sums.most_common(8)])
bpy.context.view_layer.update()
origin=coords(body)
t=topology(body)
assert np.isfinite(origin).all()
items={}
for it in src['items']:
    name=it['name']
    objects=[o for o in mesh if report(o)==name or o.name==name or o.name.startswith(name+' · ')]
    items[name]=objects
parts=set(o for list_ in items.values() for o in list_)
print('REOPEN',stem,len(mesh),'meshes /',len(parts),'wardrobe /',len(names),'bones',flush=True)
def layers():
    results={}
    for name,objects in items.items():
        if not objects:
            results[name]=None
            continue
        states=[o.hide_get() for o in objects]
        for o in objects:o.hide_set(True)
        bpy.context.view_layer.update()
        can_hide=body.visible_get() and not any(o.visible_get() for o in objects)
        for o,state in zip(objects,states):o.hide_set(state)
        results[name]=dict(hideSeparately=bool(can_hide),objects=[dict(name=o.name,vertices=len(o.data.vertices),faces=len(o.data.polygons),
          linkedToBody=o.data==body.data,mods=[m.type for m in o.modifiers],keys=keynames(o),**stats(o)) for o in objects])
    return results
wardrobe=layers()
for o in parts:o.hide_set(True)
bpy.context.view_layer.update()
after=coords(body)
bodydiff=float(1000*np.linalg.norm(after-origin,axis=1).max())
for o in parts:o.hide_set(False)
bpy.context.view_layer.update()
armdata={b.name:b for b in arm.pose.bones}
wanted={'hair':[x['name'] for x in aux['locks']['bones'] if x['name']!='HairAnchor'],
        'wings':[x['name'] for wing in aux['wings'] for x in wing['bones']],
        'tail':[x['name'] for x in aux['tail']['bones']]}
correspondence={k:dict(expected=len(v),retained=sorted(set(v)&names)) for k,v in wanted.items()}
mods=Counter(m.type for o in scene.objects for m in o.modifiers)
physics=[o.name for o in scene.objects if o.rigid_body or o.rigid_body_constraint or o.particle_systems]
results=dict(version=bpy.app.version_string,bones=len(names),bodyVertices=len(origin),bodyTriangles=len(t)//3,bodyRange=[origin.min(axis=0).tolist(),origin.max(axis=0).tolist()],
    bodyTopologyHash=hashlib.sha256(t.tobytes()).hexdigest(),bodyKeyNames=keynames(body),retainedAuxiliary=correspondence,
    bodyWeighting=stats(body),wardrobe=wardrobe,bodyDeltaAfterHidingAllMm=bodydiff,
    wardrobeCount=sum(row is not None for row in wardrobe.values()),modifierTypes=dict(mods),physicsObjects=physics,
    particleSystems=sum(len(o.particle_systems) for o in scene.objects),actions=[a.name for a in bpy.data.actions],
    drivers=sum(len(o.animation_data.drivers) for o in scene.objects if o.animation_data),
    poseConstraints=sum(len(p.constraints) for p in arm.pose.bones),extraBones=sorted(n for n in names if re.search('wing|silk|tail|hair|cloak|cloth|skirt',n,re.I)),
    renderImages=[dict(name=i.name,size=list(i.size),packed=bool(i.packed_file)) for i in bpy.data.images if i.source=='FILE'],
    materials=len(bpy.data.materials),motion=[],expressionTests=[])
def dump():
    (out/(stem+'-audit.json')).write_text(json.dumps(results,indent=2,ensure_ascii=False),encoding='utf8')
dump()
np.savez(tmp/(key+'-body.npz'),p=origin,t=t)
digitNames=['thumb','index','middle','ring','pinky']
def finger(n):
    return next(((f,s) for s in ('l','r') for f in digitNames if n.startswith(f+'_') and n.endswith('_'+s)),None)
indices={g.index:finger(g.name) for g in body.vertex_groups}
areas={(f,s):[] for s in ('l','r') for f in digitNames}
for v in body.data.vertices:
    if not v.groups:continue
    g=max(v.groups,key=lambda x:x.weight)
    zone=indices.get(g.group)
    if zone and g.weight>=.5:areas[zone].append(v.index)
# Rotation is diagnostic only. A transversal to each Blender bone is used.
for (f,s),ids in areas.items():
    adjacent=sum([x for (a,b),x in areas.items() if a!=f and b==s],[])
    opposite=sum([x for (a,b),x in areas.items() if b!=s],[])
    for j in (1,2,3):
        name=f+'_%02d_'%j+s
        row=dict(bone=name,present=name in armdata,testedVertices=len(ids))
        results['motion'].append(row)
        if name not in armdata:continue
        pb=armdata[name]
        prev=pb.matrix_basis.copy()
        try:
            pb.matrix_basis=prev @ Quaternion((1,0,0),math.radians(15)).to_matrix().to_4x4()
            bpy.context.view_layer.update()
            d=np.linalg.norm(coords(body)-origin,axis=1)*1000
            def peak(ids):return round(float(d[ids].max()),6) if ids else None
            row.update(maxMm=peak(ids),otherSameHandMm=peak(adjacent),oppositeHandMm=peak(opposite),
              movedVertices=int(np.sum(d[ids]>.05)),allMaxMm=round(float(d.max()),6))
        finally:
            pb.matrix_basis=prev
            bpy.context.view_layer.update()
    print('DIGIT',f,s,[(x['bone'],x.get('maxMm'),x.get('otherSameHandMm')) for x in results['motion'][-3:]],flush=True)
results['restErrorMm']=float(np.linalg.norm(coords(body)-origin,axis=1).max()*1000)
if body.data.shape_keys:
    for name in keynames(body):
        k=body.data.shape_keys.key_blocks[name]
        old=k.value
        k.value=1
        bpy.context.view_layer.update()
        shift=np.linalg.norm(coords(body)-origin,axis=1)*1000
        results['expressionTests'].append(dict(name=name,maxMm=round(float(shift.max()),6),changed=int(np.sum(shift>.05))))
        k.value=old
        bpy.context.view_layer.update()
dump()
print('VERIFIED',key,len(results['motion']),'motion tests,',len(results['expressionTests']),'shape tests',flush=True)

