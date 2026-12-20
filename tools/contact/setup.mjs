// Only copy the two original local runtime files that the Node-side
// pose sampler reads. Leave installed packages and the checkout untouched.
import fs from 'node:fs'
import path from 'node:path'
import {homedir} from 'node:os'
import {createHash} from 'node:crypto'
const home=path.join(homedir(),'Humanoit')
const packs=process.env.HUMANOIT_PACKAGES_ROOT??path.join(home,'PrivateAssets','Companion','Packages')
const target=process.env.HUMANOIT_EPIC_ROOT??path.join(home,'Caches','QA-29ef3b4d')
const digest=file=>createHash('sha256').update(fs.readFileSync(file)).digest('hex')
for(const [pack,asset] of [['body','epic/form-v1.bin'],['rig','posing/skin-v1.bin']]){
 const src=path.join(packs,'character-5.9',pack,'Runtime',asset),dst=path.join(target,'Runtime',asset)
 if(!fs.existsSync(src))throw Error('Use Humanoit Companion to install the original character package first: '+pack)
 if(!fs.existsSync(dst)){
    fs.mkdirSync(path.dirname(dst),{recursive:true})
    fs.copyFileSync(src,dst,fs.constants.COPYFILE_EXCL)
 }
 if(digest(src)!==digest(dst))throw Error('Existing cache has a different version. Select an empty HUMANOIT_EPIC_ROOT.')
 console.log('Matched original',asset)
}
