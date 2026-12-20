export default async function probe(page,args,log){log(JSON.stringify(await page.evaluate(()=>{
 const c=humanoit,s=c.stage; s.scene.updateMatrixWorld(true);const a=[]
 s.scene.traverse(o=>{if(o.isMesh&&/Crown|Fringe|Moonstone|Glacier|Knife-pleated|horn|high tops/.test(o.name)){let p=o.geometry.attributes.position.array;a.push([o.name,Array.from(p.slice(0,3)),o.matrixWorld.toArray()])}})
 return [a,Object.keys(s),c.s.wardrobe.items.map(i=>[i.name,i.joint,i.type]),s.renderer.domElement.width,performance.getEntriesByType('resource').filter(e=>e.name.endsWith('three.js')||e.name.includes('deps/three.js')).map(e=>e.name)]
})))}
