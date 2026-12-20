import {chromium} from '../humanoit/node_modules/playwright-core/index.mjs'
import fs from 'node:fs'
const browser=await chromium.launch({channel:'chrome',headless:true,args:['--enable-gpu','--disable-gpu-watchdog','--disable-background-timer-throttling']})
const p=await browser.newPage({viewport:{width:1340,height:830}})
const log=(...x)=>console.log(new Date().toISOString().slice(11,23),...x)
p.on('console',m=>{if(!/WebGL warning|GPU stall|ReadPixels|THREE.WebGLRenderer:/.test(m.text()))log(m.type(),m.text().slice(0,920))})
p.on('pageerror',e=>log(e.stack?.slice(0,1050)))
p.on('response',r=>{if(r.status()>=400)log(r.status(),r.url().slice(0,100))})
fs.mkdirSync('work/game',{recursive:true})
async function go(){await p.goto('http://127.0.0.1:5882/play/',{waitUntil:'commit',timeout:80000})}
try{
 await go()
 for(const test of ['gametest','game-interaction','other-avatar']){
   const {default:verify}=await import('./'+test+'.mjs')
   await verify(p,log)
   log('PASS',test)
 }
}finally{await browser.close()}
