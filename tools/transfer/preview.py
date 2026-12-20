"""Render imported material nodes directly. Temporary lights and camera only."""
import bpy, math, sys, json
from pathlib import Path
from mathutils import Vector
base=Path(__file__).resolve().parents[2]
out=base/'output'/'Blender-audit'
key=sys.argv[-1]
stem='Lilia-'+key
bpy.ops.wm.open_mainfile(filepath=str(out/(stem+'.blend')),load_ui=False)
scene=bpy.context.scene
objects=[o.name for o in scene.objects if o.type=='MESH' and not o.hide_render]
assert all(any(q in s for s in objects) for q in ['Mock neck','Glacier shell','Knife-pleated skirt','Wing L','Tail','Waterfall'])
scene.render.engine='CYCLES'
scene.cycles.samples=16
scene.cycles.use_denoising=True
scene.cycles.max_bounces=6
scene.cycles.transparent_max_bounces=16
scene.render.resolution_x=920
scene.render.resolution_y=1196
scene.render.resolution_percentage=100
scene.render.image_settings.file_format='PNG'
scene.render.film_transparent=False
w=bpy.data.worlds.new('Audit studio')
w.use_nodes=True
w.node_tree.nodes.get('Background').inputs['Color'].default_value=(.55,.55,.59,1)
w.node_tree.nodes.get('Background').inputs['Strength'].default_value=.65
scene.world=w
def point(o,target):o.rotation_euler=(Vector(target)-o.location).to_track_quat('-Z','Y').to_euler()
for i,(loc,power,size) in enumerate([((-2.6,-3.1,3.8),200,3.2),((2.8,-1.5,2.3),110,3),((1.1,2.6,3.1),220,2.6)]):
    light=bpy.data.lights.new('Audit softbox '+str(i),'AREA')
    light.energy=power;light.shape='DISK';light.size=size
    obj=bpy.data.objects.new(light.name,light)
    scene.collection.objects.link(obj)
    obj.location=loc;point(obj,(0,0,1.18))
cam=bpy.data.cameras.new('Audit lens')
camera=bpy.data.objects.new('Audit camera',cam)
scene.collection.objects.link(camera)
scene.camera=camera
cam.sensor_fit='VERTICAL'
cam.lens=cam.sensor_height/(2*math.tan(math.radians(10)))
cam.clip_start=.005
views=[('face',3,1.554,.61,0),('hero',13,.873,2.07,.048),('rear',145,.873,2.12,.04)]
if 'stress' in sys.argv:
    from mathutils import Matrix
    arm=max((o for o in scene.objects if o.type=='ARMATURE'),key=lambda o:len(o.data.bones))
    tests=json.loads((out/(stem+'-movement.json')).read_text(encoding='utf8'))['tests']
    bpy.context.view_layer.update()
    for n,axis,angle in tests[-1]['worldRotationDegrees']:
        pb=arm.pose.bones[n]
        loc=arm.matrix_world@pb.head.copy()
        M=Matrix.Translation(loc)@Matrix.Rotation(math.radians(angle),4,axis)@Matrix.Translation(-loc)
        pb.matrix=arm.matrix_world.inverted()@M@arm.matrix_world@pb.matrix
        bpy.context.view_layer.update()
    views=[('cross',-36,1.365,.56,-.115),('combined',-15,.885,2.2,0)]
for keyview,deg,y,h,offset in views:
    if key=='FullRig' and keyview=='rear':continue
    target=out/(stem+'-'+keyview+'.png')
    if target.exists():continue
    a=math.radians(deg)
    d=h/(2*math.tan(math.radians(10)))
    center=Vector((math.cos(a)*offset,-.02+math.sin(a)*offset,y))
    camera.location=center+Vector((math.sin(a)*d,-math.cos(a)*d,0))
    point(camera,center)
    scene.render.filepath=str(target)
    print('RENDER',target,flush=True)
    bpy.ops.render.render(write_still=True)
    print('VERIFIED',target.stat().st_size,flush=True)
