import {chromium} from '../../humanoit/node_modules/playwright-core/index.mjs'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import {fileURLToPath} from 'node:url'
const browser=await chromium.launch({channel:process.env.HUMANOIT_BROWSER||'chrome',headless:true})
try{
 const page=await browser.newPage({viewport:{width:1352,height:880}})
 const errors=[]
 page.on('pageerror',e=>errors.push(e.message))
 await page.goto(new URL('../../制作教程.html',import.meta.url).href)
 const links=await page.evaluate(()=>[...document.links].map(e=>e.href))
 for(const l of links)if(l.startsWith('file:'))assert(fs.existsSync(fileURLToPath(l)),l)
 assert.equal(await page.locator('section').count(),10)
 assert(await page.evaluate(()=>[...document.images].every(i=>i.naturalWidth>0)))
 for(const width of [1360,1025,760,390]){
   await page.setViewportSize({width,height:890})
   const sizes=await page.evaluate(()=>[document.documentElement.scrollWidth,window.innerWidth])
   console.log(sizes)
   assert(sizes[0]<=sizes[1])
   if(width===1360)await page.screenshot({path:'work/contact/guide.png'})
 }
 for(const nav of await page.locator('nav a').all()){
   await nav.click()
   assert.equal(await page.evaluate(()=>document.querySelector(location.hash)?.tagName),'SECTION')
 }
 assert.deepEqual(errors,[])
 console.log('Verified',links.length,'links and 10 chapters')
}finally{await browser.close()}
