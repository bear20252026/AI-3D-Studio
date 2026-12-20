"""Import the unmodified GLB with Blender's bundled glTF 2.0 importer."""
import bpy, sys, json, struct, hashlib
from pathlib import Path
from mathutils import Vector
base=Path(__file__).resolve().parents[2]
out=base/'output'/'Blender-audit'
key=sys.argv[-1]
stem='Lilia-'+key
glb=out/(stem+'.glb')
blend=out/(stem+'.blend')
if blend.exists(): raise FileExistsError(blend)
with glb.open('rb') as f:
    magic,v,total,n,tag=struct.unpack('<4sIIII',f.read(20))
    assert magic==b'glTF' and v==2 and total==glb.stat().st_size
    doc=json.loads(f.read(n))
print('Source',stem,len(doc.get('nodes',[])),len(doc.get('meshes',[])),flush=True)
bpy.ops.wm.read_factory_settings(use_empty=True)
res=bpy.ops.import_scene.gltf(filepath=str(glb),merge_vertices=False,import_pack_images=True)
assert res=={'FINISHED'}
scene=bpy.context.scene
meshes=[x for x in scene.objects if x.type=='MESH']
arms=[x for x in scene.objects if x.type=='ARMATURE']
assert meshes and arms
body=next(o for o in meshes if o.name.startswith('Fitted body'))
for o in scene.objects:
    o.select_set(False)
    if o.type=='ARMATURE':o.show_in_front=False
body.select_set(True)
bpy.context.view_layer.objects.active=body
# Change only viewport framing. Keep import transforms and materials.
for screen in bpy.data.screens:
    for area in screen.areas:
        if area.type=='VIEW_3D':
            sp=area.spaces.active
            sp.overlay.show_floor=False
            sp.overlay.show_axis_x=False
            sp.overlay.show_axis_y=False
            sp.overlay.show_bones=False
            sp.overlay.show_extras=False
            sp.overlay.show_relationship_lines=False
            sp.overlay.show_outline_selected=False
            sp.clip_start=.001
            sp.region_3d.view_location=(0,0,.865)
            sp.region_3d.view_rotation=Vector((0,1,0)).to_track_quat('-Z','Y')
            sp.region_3d.view_distance=3.15
            sp.region_3d.view_perspective='ORTHO'
            sp.shading.color_type='TEXTURE'
            sp.shading.light='STUDIO'
            sp.shading.show_specular_highlight=False
def info(o):
    return dict(name=o.name,n=len(o.data.vertices),faces=len(o.data.polygons),materials=len(o.material_slots),
                extras=list(o.keys()),modifiers=[m.type for m in o.modifiers],keys=len(o.data.shape_keys.key_blocks)-1 if o.data.shape_keys else 0)
summary=dict(blender=bpy.app.version_string,source=glb.name,sha256=hashlib.sha256(glb.read_bytes()).hexdigest(),asset=doc['asset'],
    glbMeshes=len(doc['meshes']),glbSkins=[len(t['joints']) for t in doc['skins']],glbAnimations=[a.get('name') for a in doc.get('animations',[])],
    glbMaterials=len(doc.get('materials',[])),glbImages=len(doc.get('images',[])),meshes=[info(o) for o in meshes],
    glbWardrobe=[k.get('extras',{}).get('ultrahumanGarment') for k in doc['nodes'] if k.get('extras',{}).get('ultrahumanGarment')],
    armatures={o.name:len(o.data.bones) for o in arms},images=[dict(name=i.name,packed=bool(i.packed_file),size=list(i.size)) for i in bpy.data.images if i.source=='FILE'])
(out/(stem+'-import.json')).write_text(json.dumps(summary,indent=2,ensure_ascii=False),encoding='utf8')
print('Loaded',len(meshes),summary['armatures'],len(summary['glbWardrobe']),'garment nodes',flush=True)
if key!='BodyCheck':
    assert bpy.ops.wm.save_as_mainfile(filepath=str(blend),compress=True)=={'FINISHED'}
    print('Saved',blend,blend.stat().st_size,flush=True)

