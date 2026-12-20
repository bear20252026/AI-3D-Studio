"""One native ThreadFit actor per local socket. Frames contain live bind poses, never cached motion."""
from pathlib import Path
import json,sys,struct,tempfile,time
import numpy as np
sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'vendor'/'ThreadFit'/'ThreadFit'))
from threadfit import Cloth,Panel,compile_outfit

def message():
    size=sys.stdin.buffer.read(4)
    if len(size)!=4:return None
    n=struct.unpack('<I',size)[0]
    if n>1048576:raise ValueError('Packet too large')
    b=sys.stdin.buffer.read(n)
    return b if len(b)==n else None

def send(data):
    stream=sys.stdout.buffer
    stream.write(struct.pack('<I',len(data)))
    stream.write(data)
    stream.flush()

def zup(points):
    out=points[..., [0,2,1]].copy()
    out[...,1]*=-1
    return out

def build(items):
    if not 0<len(items)<=16:raise ValueError('Check panel count')
    result=[]
    for p in items:
        h,w=p['rows'],p['cols']
        if not (3<=h<=100 and 3<=w<=128 and h*w<=5000):raise ValueError('Check panel dimensions')
        xyz=zup(np.array(p['xyz'],dtype='f').reshape(h,w,3))
        if not np.isfinite(xyz).all() or np.max(np.abs(xyz))>10:raise ValueError('Check scale')
        kind=p['kind']
        skirt=kind=='skirt'
        u=np.linspace(0,1,h) if skirt else np.linspace(1,0,h)
        pin=np.broadcast_to((u>=(.14 if skirt else .115))[:,None],(h,w)).astype('f')
        if kind=='knit':pin[:2]=0
        if kind=='arm':pin[0]=0
        result.append(Panel(xyz,pin,material='cotton',reach={'arm':.029,'shell':.032,'knit':.012,'skirt':.059}[kind],
                            closed=kind!='shell',clearance=.003,restore=1.25,extension=.055,bias_guard=True))
    return result

def run(actor,panels):
    counts=[len(p.pin.flat) for p in panels]
    maps=[actor.control_map(i)[0] for i in range(len(counts))]
    offsets=np.cumsum([0]+counts)
    print('ThreadFit live',counts,actor.actor.count,file=sys.stderr)
    send(b'OK')
    elapsed=0.
    prev=None
    while (data:=message()) is not None:
        frame=np.frombuffer(data,dtype='<f4')
        if len(frame)<9 or not np.isfinite(frame).all():raise ValueError('Invalid pose')
        dt,airx,airy,vx,vy,vz,yaw,turn,amount=frame[:9]
        n=int(amount)
        if not 0<=n<=64 or len(frame)!=9+n*8+sum(counts)*3:raise ValueError('Invalid layout')
        # The browser sends Y-up points, world velocities and wind in X,Z.
        t=time.perf_counter()
        caps=frame[9:9+n*8].reshape(n,8).copy()
        caps[:,:3]=zup(caps[:,:3]);caps[:,4:7]=zup(caps[:,4:7])
        posed=zup(frame[9+n*8:].reshape(-1,3))
        if prev is None:prev=(posed,caps)
        elapsed+=min(.20,max(.0,float(dt)))
        steps=min(12,int(elapsed*60+1.e-6))
        elapsed-=steps/60
        cs,sn=np.cos(yaw),np.sin(yaw)
        rotation=np.array([[cs,-sn,0],[sn,cs,0],[0,0,1]],'f')
        for j in range(steps):
            a=(j+1)/steps
            x=prev[0]+(posed-prev[0])*a
            colliders=prev[1]+(caps-prev[1])*a
            poses={i:x[offsets[i]:offsets[i+1]] for i in range(len(counts))}
            actor.step(air=(airx,-airy,0.),root=(vx,-vz,vy),rotation=rotation,angular=(0.,0.,float(np.clip(turn,-6.,6.))),
                       pivot=(0.,0.,.95),poses=poses,capsules=colliders,draw=False)
        if steps:prev=posed,caps
        out=np.empty(3+len(posed)*3,'<f4')
        displacement=out[3:].reshape(-1,3)
        for i,idx in enumerate(maps):
            section=slice(offsets[i],offsets[i+1])
            d=actor.actor.controls(i)-prev[0][section]
            displacement[section]=d[:,[0,2,1]]
        displacement[:,2]*=-1
        if not np.isfinite(displacement).all():raise RuntimeError('Invalid ThreadFit state')
        out[:3]=actor.actor.ticks,(time.perf_counter()-t)*1000,steps
        send(out.tobytes())

def main():
    spec=message()
    if not spec:return
    panels=build(json.loads(spec))
    with tempfile.TemporaryDirectory(prefix='garden-') as directory:
        paths=compile_outfit(directory,panels)
        with Cloth(*paths,rate=60,substeps=4) as actor:run(actor,panels)
if __name__=='__main__':main()
