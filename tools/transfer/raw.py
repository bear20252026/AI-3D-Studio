from pathlib import Path
import struct,json,numpy as np
root=Path(__file__).resolve().parents[2]
out=root/'output'/'Blender-audit'
def load(key):
    with (out/('Lilia-'+key+'.glb')).open('rb') as f:
        size=struct.unpack('<4sIIII',f.read(20))[3]
        doc=json.loads(f.read(size))
        length,tag=struct.unpack('<II',f.read(8))
        buf=f.read(length)
    def attr(i):
        a=doc['accessors'][i]
        view=doc['bufferViews'][a['bufferView']]
        n=a['count']
        t={5126:'<f4',5125:'<u4',5123:'<u2',5121:'u1'}[a['componentType']]
        cols={'VEC3':3,'SCALAR':1,'VEC2':2}[a['type']]
        sz=np.dtype(t).itemsize
        return np.ndarray((n,cols),t,buf,view.get('byteOffset',0)+a.get('byteOffset',0),strides=(view.get('byteStride',cols*sz),sz)).copy()
    meshes={}
    for node in doc['nodes']:
        if 'mesh' not in node:continue
        p=doc['meshes'][node['mesh']]['primitives']
        assert len(set(i['attributes']['POSITION'] for i in p))==1
        xyz=attr(p[0]['attributes']['POSITION'])
        ids=np.concatenate([attr(i['indices']) for i in p]).reshape(-1,3)
        meshes[node['name']]=dict(p=xyz,t=ids)
    return meshes
posed=load('Posed')
naked=load('BodyCheck')
full=load('FullRig')
a,b,c=[m['Fitted body'] for m in (posed,naked,full)]
xyz=a['p'][:len(b['p'])]
delta=1000*np.linalg.norm(xyz-b['p'],axis=1)
res={'baseVertexCount':len(xyz),'addedVertices':len(a['p'])-len(b['p']),'maxBaseMm':float(delta.max()),'rmsBaseMm':float(np.mean(delta**2)**.5),'movedBase':int((delta>.01).sum()),'fullRigEqualsCheckIndices':bool(np.array_equal(b['t'],c['t']))}
def bounds(m):
    return dict(xSpanBodyMm=float(np.ptp(m['Fitted body']['p'][:,0])*1000),xSpanSleevesMm=float(np.ptp(np.concatenate([v['p'] for k,v in m.items() if 'Sleeve' in k])[:,0])*1000))
res['bounds']={'Posed':bounds(posed),'FullRig':bounds(full)}
for k,meshes in [('Posed',posed),('FullRig',full)]:
    raw=meshes['Fitted body']['p'][:,[0,2,1]] * np.array([1,-1,1])
    chk=np.load(root/'work'/'transfer'/(k+'-body.npz'))
    other=chk['p']
    d=np.linalg.norm(raw-other,axis=1)*1000
    res[k]=dict(indicesIdentical=bool(np.array_equal(meshes['Fitted body']['t'].ravel(),chk['t'])),maxCoordinateDeltaMm=float(d.max()))
print(res)
(out/'GLB-check.json').write_text(json.dumps(res,indent=2),encoding='utf8')

