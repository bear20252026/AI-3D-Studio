from pathlib import Path
from mathutils import Matrix
exec((Path(__file__).with_name('preview.py')).read_text(encoding='utf8').split('views=[')[0])
arm=next(o for o in scene.objects if o.type=='ARMATURE')
scene.render.resolution_x=900
scene.render.resolution_y=800
cam.sensor_fit='HORIZONTAL'
center=Vector((.411,-.229,.956))
camera.location=center+Vector((.06,-.51,-.061))
point(camera,center)
bpy.context.view_layer.update()
for name in ('hand','bend'):
    if name=='bend':
        pb=arm.pose.bones['index_02_l']
        loc=arm.matrix_world@pb.head.copy()
        M=Matrix.Translation(loc)@Matrix.Rotation(math.radians(45),4,'Y')@Matrix.Translation(-loc)
        pb.matrix=arm.matrix_world.inverted()@M@arm.matrix_world@pb.matrix
        bpy.context.view_layer.update()
    scene.render.filepath=str(out/(stem+'-'+name+'.png'))
    bpy.ops.render.render(write_still=True)

