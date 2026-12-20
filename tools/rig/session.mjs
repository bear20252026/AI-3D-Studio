import fs from 'node:fs'
import {chromium} from '../../humanoit/node_modules/playwright-core/index.mjs'
import {pathToFileURL} from 'node:url'
import path from 'node:path'
const root='http://127.0.0.1:5872/'
const log=(...a)=>console.log(new Date().toISOString(),...a)
const browser=await chromium.launch({channel:'chrome',headless:true,args:['--enable-gpu','--disable-background-timer-throttling']})
try{
 const page=await browser.newPage({viewport:{width:1770,height:1340}})
 page.on('pageerror',e=>log('ERROR',e.message.slice(0,150)))
 page.on('console',e=>{if(e.type()==='error')log('dev',e.text().slice(0,160))})
 log('start')
 await page.goto(root+'editor.html?qa=1&preset=anime&tab=Body&tool=Params&motion=off',{waitUntil:'domcontentloaded',timeout:90000})
 await page.waitForFunction(()=>window.humanoit?.model&&!humanoit.loading&&document.documentElement.dataset.ready==='true',null,{timeout:420000})
 log('ready')
 const cmd='work/rig/request.txt'
 for(let idle=0;idle<2700;idle++){
  await new Promise(resolve=>setTimeout(resolve,750))
  if(!fs.existsSync(cmd))continue
  const [target,...args]=fs.readFileSync(cmd,'utf8').trim().split(/\s+/)
  fs.unlinkSync(cmd)
  if(target==='exit')break
  idle=0
  try{
   if(!/^[a-z0-9-]+$/i.test(target))throw Error('Unexpected command')
   const file=pathToFileURL(path.resolve('tools/rig/'+target+'.mjs'))
   await (await import(file.href+'?v='+Date.now())).default(page,args,log)
   log('verified',target,args)
  }catch(e){log('FAILED',e.stack.slice(0,1100))}
 }
} finally{await browser.close()}
