import {spawn} from 'node:child_process'
import fs from 'node:fs'
import {fileURLToPath} from 'node:url'
process.chdir(fileURLToPath(new URL('../../',import.meta.url)))
for(const mode of process.argv.slice(2)){
 const f=spawn('ffmpeg',['-v','error','-framerate','30','-i','work/rig/frames/'+mode+'/%03d.png','-vf','alphaextract','-pix_fmt','gray','-f','rawvideo','pipe:1'],{windowsHide:true,stdio:['ignore','pipe','inherit']})
 const w=920,h=1196,n=w*h
 let count=0,index=0,l=w,r=w,t=h,b=h,space=w,leftFrame=0,rightFrame=0
 for await(const data of f.stdout){
   for(const value of data){
     if(value>=248){
       const x=index%w,y=(index/w)|0
       if(y<1050&&x<l){l=x;leftFrame=count}
       if(y<1050&&w-x-1<r){r=w-x-1;rightFrame=count}
       t=Math.min(t,y);b=Math.min(b,h-1-y)
     }
     if(++index===n){index=0;count++}
   }
 }
 if(count!==150||index!==0)throw Error('Bad frame sequence')
 const result={count,l,r,t,b,leftFrame,rightFrame}
 console.log(mode,result)
 fs.writeFileSync('work/rig/'+mode+'-bounds.json',JSON.stringify(result))
}
