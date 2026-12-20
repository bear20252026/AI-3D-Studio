// Modify only the authored rest surfaces, before motion capture.
export function shape(name,x,y,z){
 const smooth=u=>(u=Math.min(1,Math.max(0,u)))*u*(3-2*u)
 const bell=(v,r)=>Math.exp(-((v/r)**2))
 const width=Math.abs(x)
 if(/Waterfall|Cascades/.test(name)){
    const bundle=bell(y-1.316,.166)
    x*=1-.32*bundle
    z-=.052*bundle+.042*smooth((1.16-y)/.20)
    y+=.054*smooth((1.10-y)/.25)
 }else if(/curls/.test(name)){
    const low=smooth((1.585-y)/.28)
    const back=smooth((.102-z)/.119)
    x+=Math.sign(x)*low*back*.013*bell(y-1.327,.13)
    z-=low*back*.035*bell(y-1.206,.208)
 }else if(name.includes('Wing')){
    z-=.024+.048*smooth((width-.052)/.22)
 }else if(name.includes('Tail')){
    z-=.108*smooth((z+.61)/.43)
 }
 return [x,y,z]
}
