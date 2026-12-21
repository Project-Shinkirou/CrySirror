// SPDX-License-Identifier: MPL-2.0
const plugin='crysirror-onscripter', slot='cry-slot.bin'
export async function open(module,query,host) {
  const {entry,spec,files,paths,canvas,width,height}=host
  const implementations=entry.runtime.implementations
  if (entry.plugin_id!==plugin || spec.plugin_id!==plugin || spec.family_id!=='onscripter' ||
      implementations.length!==1 || implementations[0].family_id!=='onscripter' ||
      implementations[0].plugin_id!==plugin) throw Error('Wrong logical core: expected '+plugin)
  if (entry.runtime.target!=='wasm32-unknown-unknown' || entry.platform!=='web-wasm32' || entry.abi!=='shinki.emu.native.c.v4') throw Error('Wrong NScripter target or ABI')
  if (!navigator.gpu) throw Error('CrySirror requires WebGPU in a dedicated Worker')
  if (files.length>65536 || files.length!==paths.length) throw Error('Invalid file table')
  let total=0
  const names=[], bytes=[]
  for(let i=0;i<paths.length;i++){
    const path=paths[i]
    if(path!=='0.txt' && !/\.(png|jpg|jpeg|wav|ogg)$/i.test(path))continue
    const size=files[i].size
    if(size>(path==='0.txt'?262144:67108864) || (total+=size)>268435456)throw Error('NScripter import budget')
    const data=new Uint8Array(size)
    if(host.readAt(i,0,data)!==size)throw Error('Incomplete asset')
    if(path==='0.txt')new TextDecoder('utf-8',{fatal:true}).decode(data)
    names.push('assets/'+path);bytes.push(data)
  }
  if (!names.includes('assets/0.txt'))throw Error('Expected loose UTF-8 0.txt')
  const hash=new Uint8Array(await crypto.subtle.digest('SHA-256',bytes[names.indexOf('assets/0.txt')]))
  const revision=Array.from(hash,b=>b.toString(16).padStart(2,'0')).join('')
  const project={schema:2,name:'NScripter',content_revision:revision,canvas:[640,480],assets:'assets',
    clients:[{name:'main',adapter:'nscripter',game:'ns-'+revision.slice(0,24),config:{script:'0.txt',encoding:'utf8',font:'fixture',canvas:[640,480]}}]}
  const gpuCanvas=new OffscreenCanvas(640,480)
  const ctx=canvas.getContext('2d',{alpha:false})
  if(!ctx)throw Error('Worker canvas unavailable')
  const player=await module.BrowserPlayer.create(gpuCanvas,JSON.stringify(project),names,bytes,'manager-nscript',[],'',undefined)
  const session=new module.CoreKitSession(query,player,entry.plugin_id,host.sampleRate||48000,width,height)
  globalThis.shinkiReadSurface=host.readSurface
  globalThis.cryPresent=()=>{
    const image=gpuCanvas.transferToImageBitmap()
    try {
      const w=canvas.width,h=canvas.height,k=Math.min(w/640,h/480)
      ctx.fillStyle='#000'
      ctx.fillRect(0,0,w,h)
      ctx.drawImage(image,(w-640*k)/2,(h-480*k)/2,640*k,480*k)
    } finally {image.close()}
  }
  let saved=host.saves.find(([n])=>n===slot)?.[1],closed=false
  return {
    step(now){session.step(now)},
    input(kind,x,y,code,value){
      if(kind===4 && (code===118 || code===119)){
        try {
          if(code===118){
            const data=session.save()
            if(data.length>4194304)throw Error('Snapshot too large')
            host.write(slot,data);saved=data
          } else if(saved)session.restore(new Uint8Array(saved))
          else throw Error('No Manager snapshot')
        } catch(e){postMessage({type:'action-error',message:String(e)})}
        return
      }
      session.input(kind,x,y,code,value)
    },
    snapshot(){return session.snapshot()},
    resize(w,h){session.resize(w,h)},
    pause(mask){session.pause(mask)},
    requestClose(){session.requestClose()},
    pollEvent(){return session.finished()?{kind:3,free(){}}:null},
    free(){if(closed)return;closed=true;session.free();delete globalThis.cryPresent;delete globalThis.shinkiReadSurface}
  }
}
