// Build a study copy with the original editor APIs. Reuse the five
// registered reference slots of the bundled input; never requires raw photos.
import fs from 'node:fs'
import path from 'node:path'
import {homedir} from 'node:os'
import {execFileSync} from 'node:child_process'
import {fileURLToPath} from 'node:url'
import {chromium} from '../../humanoit/node_modules/playwright-core/index.mjs'
import {createServer} from '../../humanoit/node_modules/vite/dist/node/index.js'
const root=fileURLToPath(new URL('../../',import.meta.url)),repo=path.join(root,'humanoit')
const id='Study-'+new Date().toISOString().replace(/[:.]/g,'-')
const name='output/'+id+'.humanoit',guides='output/'+id+'-guides.json'
process.chdir(root)
if(!fs.existsSync('work/rig/settled.bin'))throw Error('Restore work/rig first')
const home=path.join(homedir(),'Humanoit'),channel=process.env.HUMANOIT_BROWSER||'chrome'
if(!['chrome','msedge'].includes(channel))throw Error('Use Chrome or Edge.')
process.env.HUMANOIT_PACKAGES_ROOT??=path.join(home,'PrivateAssets','Companion','Packages')
process.env.HUMANOIT_EPIC_ROOT??=path.join(home,'Caches','QA-29ef3b4d')
execFileSync(process.execPath,['tools/edition.mjs',id],{stdio:'inherit',env:{...process.env,LILIA_GUIDES:guides},windowsHide:true})
const base=fs.readFileSync('output/Lilia-Motion.humanoit').toString('base64')
const draft=fs.readFileSync(name).toString('base64')
const port=5877
process.chdir(repo)
process.argv.push('--port',String(port))
const server=await createServer({root:repo,mode:'backend',server:{host:'127.0.0.1',port,strictPort:true}})
let browser
try{
 await server.listen()
 browser=await chromium.launch({channel,headless:true,args:['--enable-gpu']})
 const page=await browser.newPage()
 await page.goto('http://127.0.0.1:'+port+'/src/studio/preview-pipelines.js')
 const result=await page.evaluate(async ({base,draft,id})=>{
   const {bundle,readProject}=await import('/src/app/storage.js')
   const load=b64=>readProject(Uint8Array.from(atob(b64),c=>c.charCodeAt(0)))
   const src=await load(base),doc=await load(draft)
   doc.attachments={...src.attachments}
   doc.name='霜翎 · '+id
   const data=await bundle(doc),check=await readProject(data)
   if(check.wardrobe.items.length!==24||Object.keys(check.attachments).length!==5)throw Error('Invalid study copy')
   let s=''
   for(let i=0;i<data.length;i+=16384)s+=String.fromCharCode(...data.subarray(i,i+16384))
   return btoa(s)
 },{base,draft,id})
 fs.writeFileSync(path.join(root,name),Buffer.from(result,'base64'))
 console.log('Reopened 24 layers and 5 registered views:',name,guides)
}finally{await browser?.close();await server.close()}

