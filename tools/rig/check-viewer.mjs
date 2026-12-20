import {chromium} from '../../humanoit/node_modules/playwright-core/index.mjs'
import assert from 'node:assert/strict'
const browser=await chromium.launch({channel:'chrome',headless:true})
try{
 const p=await browser.newPage({viewport:{width:1272,height:845}})
 const errors=[]
 p.on('pageerror',e=>errors.push(e.message))
 await p.goto(new URL('../../output/动态预览.html',import.meta.url).href)
 await p.waitForFunction(()=>document.querySelector('video').currentTime>0)
 await p.locator('input').focus()
 await p.keyboard.press('Home')
 for(let i=0;i<4;i++)await p.keyboard.press('PageUp')
 await p.waitForFunction(()=>document.querySelector('video').paused)
 const time=await p.locator('video').evaluate(v=>v.currentTime)
 for(const name of ['脸部','环绕','全身']){
   await p.getByRole('button',{name}).click()
   await p.waitForFunction(t=>{const v=document.querySelector('video');return v.readyState>=2&&!v.seeking&&Math.abs(t-v.currentTime)<.035},time)
   const info=await p.locator('video').evaluate(v=>[v.videoWidth,v.videoHeight,v.duration,v.currentTime,v.paused,v.error?.message])
   console.log(name,info)
   assert.deepEqual(info.slice(0,3),[920,1196,5]);assert(info[4]);assert(!info[5])
 }
 for(const width of [1280,390]){
   await p.setViewportSize({width,height:900})
   assert(await p.evaluate(()=>document.documentElement.scrollWidth<=window.innerWidth))
 }
 assert.deepEqual(errors,[])
}finally{await browser.close()}
