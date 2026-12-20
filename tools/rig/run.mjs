// Independent, read-only Humanoit editor session for the Lilia animation.
import {fileURLToPath} from 'node:url'
import path from 'node:path'
import {homedir} from 'node:os'
import {chromium} from '../../humanoit/node_modules/playwright-core/index.mjs'
import play from './play.mjs'
import {encode} from './encode.mjs'
const repo=fileURLToPath(new URL('../../humanoit/',import.meta.url))
const port=5874,log=(...args)=>console.log(new Date().toISOString(),...args)
const views=process.argv.slice(2)
if(!views.length)views.push('full','portrait','orbit')
if(views.some(mode=>!['full','portrait','orbit','test'].includes(mode)))throw Error('Select full, portrait, orbit or test.')
const channel=process.env.HUMANOIT_BROWSER??'chrome'
if(!['chrome','msedge'].includes(channel))throw Error('Choose chrome or msedge')
const home=path.join(homedir(),'Humanoit')
process.env.HUMANOIT_PACKAGES_ROOT??=path.join(home,'PrivateAssets','Companion','Packages')
process.env.HUMANOIT_EPIC_ROOT??=path.join(home,'Caches','QA-29ef3b4d')
process.chdir(repo)
process.argv.push('--port',String(port))
const {createServer}=await import('../../humanoit/node_modules/vite/dist/node/index.js')
const server=await createServer({root:repo,mode:'backend',server:{host:'127.0.0.1',port,strictPort:true}})
let browser
try{
 await server.listen()
 log('Loading Humanoit Full / Anime in',channel,'- shader compilation may take a few minutes.')
 browser=await chromium.launch({channel,headless:true,args:['--enable-gpu','--disable-background-timer-throttling']})
 const page=await browser.newPage({viewport:{width:1770,height:1340}})
 page.on('pageerror',e=>log('Page error',e.message.slice(0,200)))
 await page.goto('http://127.0.0.1:'+port+'/editor.html?qa=1&preset=anime&tab=Body&tool=Params&motion=off',{waitUntil:'domcontentloaded',timeout:120000})
 await page.waitForFunction(()=>window.humanoit?.model&&!humanoit.loading&&document.documentElement.dataset.ready==='true',null,{timeout:420000})
 for(const mode of views){
   await play(page,[mode],log)
   if(mode!=='test')encode(mode)
 }
} finally {await browser?.close();await server.close()}
