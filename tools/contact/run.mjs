// One isolated local Humanoit instance. No external service or repository edits.
import fs from 'node:fs'
import path from 'node:path'
import {fileURLToPath} from 'node:url'
import {homedir} from 'node:os'
import {spawn} from 'node:child_process'
import {chromium} from '../../humanoit/node_modules/playwright-core/index.mjs'
import {report} from './report.mjs'
import {viewer} from './viewer.mjs'
import verify from './verify.mjs'
import source from '../rig/source.mjs'
const root=fileURLToPath(new URL('../../',import.meta.url)),repo=path.join(root,'humanoit')
const [task='replay',filename]=process.argv.slice(2),port=5876,channel=process.env.HUMANOIT_BROWSER??'chrome'
if(!['fit','replay','bake','source','check','native','baseline'].includes(task))throw Error('Choose fit, replay, check, source, baseline, native [directory] or bake <file.json>')
if(!['chrome','msedge'].includes(channel))throw Error('Use Chrome or Edge.')
const file=task==='bake'?path.resolve(filename??'output/Contact/example.json'):null
if(file&&!fs.existsSync(file))throw Error('Missing action '+file)
const id=new Date().toISOString().replace(/[:.]/g,'-')
const dir=task==='native'&&filename?path.resolve(filename)+'/':file?root+'output/Contact-runs/'+id+'/':root+'output/Contact/'
const work=file?root+'work/contact/'+id+'/':root+'work/contact/'
for(const d of [dir,work,root+'work/rig'])fs.mkdirSync(d,{recursive:true})
if(file)fs.copyFileSync(file,dir+'example.json')
const home=path.join(homedir(),'Humanoit')
process.env.HUMANOIT_PACKAGES_ROOT??=path.join(home,'PrivateAssets','Companion','Packages')
process.env.HUMANOIT_EPIC_ROOT??=path.join(home,'Caches','QA-29ef3b4d')
Object.assign(process.env,{LILIA_OUT:dir,LILIA_FRAMES:work,LILIA_PORT:String(port)})
const log=(...v)=>console.log(new Date().toISOString(),...v)
function tool(name,...args){
 const p=spawn(process.execPath,['tools/contact/'+name+'.mjs',...args],{cwd:root,stdio:'inherit',windowsHide:true})
 return new Promise((resolve,reject)=>{p.once('error',reject);p.once('exit',code=>code===0?resolve():reject(Error(name+' failed with '+code)))})
}
process.chdir(repo)
process.argv.push('--port',String(port))
const {createServer}=await import('../../humanoit/node_modules/vite/dist/node/index.js')
const server=await createServer({root:repo,mode:'backend',server:{host:'127.0.0.1',port,strictPort:true}})
let browser
try{
 await server.listen()
 log('Results',dir)
 if(file){
   await tool('drape',dir+'example.json')
   await tool('secondary')
 }
 log('Loading Humanoit Full / Anime. First shader compilation may take several minutes.')
 browser=await chromium.launch({channel,headless:true,args:['--enable-gpu','--disable-background-timer-throttling']})
 const page=await browser.newPage({viewport:{width:1770,height:1340}})
 page.on('pageerror',e=>log('Page error',e.message.slice(0,170)))
 await page.goto('http://127.0.0.1:'+port+'/editor.html?qa=1&preset=anime&tab=Body&tool=Params&motion=off',{waitUntil:'domcontentloaded',timeout:120000})
 await page.waitForFunction(()=>window.humanoit?.model&&!humanoit.loading&&document.documentElement.dataset.ready==='true',null,{timeout:480000})
 if(task==='source')await source(page,['Lilia-Contact'],log)
 else if(task==='baseline'){await source(page,[],log);await tool('baseline')}
 else if(task==='native')await verify(page,['native'],log)
 else if(task==='fit')await verify(page,['fit'],log)
 else{
   await verify(page,[task==='check'?'test':'full'],log)
   if(task!=='check'){report(dir,work);viewer(dir)}
 }
 log('Finished',task)
}finally{await browser?.close();await server.close()}
