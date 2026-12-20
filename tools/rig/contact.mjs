import fs from 'node:fs'
import {pathToFileURL} from 'node:url'
import path from 'node:path'
export default async function contact(page,args,log){const m=await import(pathToFileURL(path.resolve('tools/contact/verify.mjs')).href+'?'+Date.now());await m.default(page,args,log)}
