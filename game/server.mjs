import fs from 'node:fs'
import path from 'node:path'
import {fileURLToPath} from 'node:url'
import {homedir} from 'node:os'
import {spawn} from 'node:child_process'
import {WebSocketServer} from '../humanoit/node_modules/ws/wrapper.mjs'
const root=fileURLToPath(new URL('../',import.meta.url)),repo=root+'humanoit'
const port=5882,host='127.0.0.1',address='http://'+host+':'+port
const home=path.join(homedir(),'Humanoit')
process.env.HUMANOIT_PACKAGES_ROOT??=path.join(home,'PrivateAssets','Companion','Packages')
process.env.HUMANOIT_EPIC_ROOT??=path.join(home,'Caches','QA-29ef3b4d')
process.chdir(repo)
process.argv.push('--port',String(port))
const {createServer}=await import('../humanoit/node_modules/vite/dist/node/index.js')
const files=new Map([['Lilia-Contact.humanoit','output/Lilia-Contact.humanoit']])
for(const name of ['weights.bin','bindings.json'])files.set(name,'output/Contact/'+name)

const types={'.mjs':'text/javascript','.html':'text/html','.css':'text/css','.json':'application/json','.png':'image/png','.svg':'image/svg+xml'}
const game={name:'frost-garden',configureServer(s){
 s.middlewares.use((req,res,next)=>{
  const name=req.url.split('?')[0]
  if(name==='/'||name==='/play'){res.writeHead(302,{location:'/play/'});res.end();return}
  if(!name.startsWith('/play/'))return next()
  const key=name.slice(6)||'index.html',ext=path.extname(key)
  const asset=files.get(key)??(/^[a-zA-Z0-9.-]+$/.test(key)&&types[ext]?'game/'+key:null)
  if(!asset||!fs.existsSync(root+asset)){res.writeHead(404);res.end('not found');return}
  res.writeHead(200,{'Content-Type':(types[ext]??'application/octet-stream')+(ext==='.png'?'':';charset=utf-8'),'Cache-Control':'no-store','Content-Length':fs.statSync(root+asset).size})
  fs.createReadStream(root+asset).pipe(res)
 })
}}
const server=await createServer({root:repo,mode:'backend',plugins:[game],server:{host,port,strictPort:true,hmr:false,cors:false}})
const clients=new Set(),sock=new WebSocketServer({noServer:true,maxPayload:1048576})
server.httpServer.on('upgrade',(req,stream,head)=>{
 if(req.url!=='/fabric')return
 if(req.headers.origin!==address||req.headers.host!==host+':'+port||clients.size>=6){stream.destroy();return}
 sock.handleUpgrade(req,stream,head,ws=>sock.emit('connection',ws))
})
sock.on('connection',ws=>{
 clients.add(ws)
 const child=spawn('python',['-B','-u','game/fabric.py'],{cwd:root,windowsHide:true,stdio:['pipe','pipe','inherit']})
 let incoming=Buffer.alloc(0),n=0
 child.stdout.on('data',piece=>{
  incoming=Buffer.concat([incoming,piece])
  while(incoming.length>=4&&(n=incoming.readUInt32LE(0))<=incoming.length-4){
   if(ws.readyState===1)ws.send(incoming.subarray(4,4+n))
   incoming=incoming.subarray(4+n)
  }
 })
 child.once('error',e=>{console.error(e);ws.close()})
 child.stdin.on('error',()=>ws.close())
 ws.on('message',data=>{
  const prefix=Buffer.alloc(4);prefix.writeUInt32LE(data.length);child.stdin.write(prefix);child.stdin.write(data)
 })
 ws.on('error',()=>ws.close())
 ws.once('close',()=>{clients.delete(ws);child.stdin.end()})
 child.once('exit',()=>ws.close())
})
await server.listen()
console.log('Ready',address+'/play/')
