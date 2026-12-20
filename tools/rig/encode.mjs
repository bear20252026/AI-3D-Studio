import {execFileSync} from 'node:child_process'
import {fileURLToPath} from 'node:url'
import fs from 'node:fs'
const root=fileURLToPath(new URL('../../',import.meta.url))
export function encode(view){
 const {summary}=JSON.parse(fs.readFileSync(root+'output/Motion/'+view+'-validation.json'))
 if(summary.distinct!==150||!summary.loopReproduced)throw Error('Frame checks failed')
 const [w,h]=summary.size
 const file=root+'output/Lilia-Motion'+(view==='full'?'':'-'+view)+'.mp4'
 const seq=root+'work/rig/frames/'+view+'/%03d.png'
 const filter='color=c=0xddd9eb:s='+w+'x'+h+':r=30[bg];[bg][0:v]overlay=shortest=1:format=auto,format=yuv420p'
 execFileSync('ffmpeg',['-hide_banner','-loglevel','error','-y','-framerate','30','-i',seq,'-filter_complex',filter,'-frames:v','150','-c:v','libx264','-preset','medium','-crf','15','-movflags','+faststart',file],{stdio:'inherit',windowsHide:true})
 const check=JSON.parse(execFileSync('ffprobe',['-v','error','-count_frames','-select_streams','v:0','-show_entries','stream=width,height,r_frame_rate,nb_read_frames,duration','-of','json',file],{windowsHide:true})).streams[0]
 if(+check.nb_read_frames!==150||+check.duration!==5||check.r_frame_rate!=='30/1'||check.width!==w||check.height!==h)throw Error(JSON.stringify(check))
 execFileSync('ffmpeg',['-v','error','-xerror','-i',file,'-f','null','-'],{stdio:'inherit',windowsHide:true})
 console.log('Video decoded',file,check)
}
if(process.argv[1]===fileURLToPath(import.meta.url))for(const name of process.argv.slice(2))encode(name)
