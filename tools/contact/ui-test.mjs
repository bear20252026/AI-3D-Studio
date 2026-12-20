import {chromium} from '../../humanoit/node_modules/playwright-core/index.mjs'
import assert from 'node:assert/strict'
import {pathToFileURL} from 'node:url'
import path from 'node:path'
const browser=await chromium.launch({channel:process.env.HUMANOIT_BROWSER||'chrome',headless:true})
try{
 const p=await browser.newPage({viewport:{width:1352,height:880}})
 const errors=[]
 p.on('pageerror',e=>errors.push(e.message))
 await p.goto(process.argv[2]?pathToFileURL(path.resolve(process.argv[2],'index.html')).href:new URL('../../output/Contact/index.html',import.meta.url).href)
 await p.waitForFunction(()=>[...document.querySelectorAll('video')].every(v=>v.readyState>=2))
 await p.locator('#play').click()
 await p.waitForFunction(()=>[...document.querySelectorAll('video')].every(v=>v.currentTime>.3))
 await p.locator('#peak').click()
 await p.waitForFunction(()=>[...document.querySelectorAll('video')].every(v=>v.paused&&!v.seeking))
 const before=+await p.locator('#scrub').inputValue()
 assert.equal(await p.locator('#post').textContent(),'0')
 console.log('peak',before,await p.locator('#pre').textContent())
 const end=+await p.locator('#scrub').getAttribute('max')
 await p.keyboard.press(before===end?'ArrowLeft':'ArrowRight')
 const after=+await p.locator('#scrub').inputValue()
 assert.equal(after,before+(before===end?-1:1))
 const sync=await p.locator('video').evaluateAll(v=>v.map(a=>a.currentTime))
 assert(Math.abs(sync[0]-sync[1])<.001)
 for(const width of [1360,390]){
   await p.setViewportSize({width,height:890})
   const sizes=await p.evaluate(()=>[document.documentElement.scrollWidth,window.innerWidth])
   console.log(sizes)
   assert(sizes[0]<=sizes[1])
 }
 assert.deepEqual(errors,[])
}finally{await browser.close()}
