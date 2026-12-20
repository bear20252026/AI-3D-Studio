"""Copy only fitted control positions and the bind skeleton. No animation samples."""
import json
from pathlib import Path
import numpy as np
folder=Path(__file__).resolve().parents[1]/'output'/'Contact'
rig=json.loads((folder/'rig.json').read_text('utf8'))
chains=[dict(anchor=group['anchor'],bones=[{key:b[key] for key in ('at','parent','name')} for b in group['bones']]) for group in (rig['locks'],rig['tail'],*rig['wings'])]
panels={}
for label,width in [('shell',39),('arm1',16),('arm-1',16),('knit',26),('skirt',46)]:
    x=np.fromfile(folder/(label+'-rest.f32'),'<f4').reshape(-1,width,3)
    if label=='skirt':
        # Front and back share the side seams. Weld them for ThreadFit.
        a,b=np.split(x,2)
        assert np.abs(a[:,[0,-1]]-b[:,[0,-1]]).max()<.01
        x=np.concatenate((a,b[:,-2:0:-1]),axis=1)
    panels[label]=dict(rows=len(x),cols=x.shape[1],xyz=x.flatten().tolist())
Path(__file__).with_name('controls.json').write_text(json.dumps(dict(chains=chains,panels=panels),separators=(',',':')),'utf8')
