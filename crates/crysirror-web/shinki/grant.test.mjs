// SPDX-License-Identifier: MPL-2.0
import assert from 'node:assert/strict'
import { grant } from '../../../.shinki/web/adapter.js'
let allow = false
const grantHost = {
  files: [{size:1}, {size:5000000000}],
  paths:['crysirror/old','large.bin'], saves:[],
  readAt(id,offset,out) {
    assert.equal(id,1)
    assert.equal(offset,4500000000)
    out.fill(42)
    return out.length
  },
  commitFile: async () => allow,
}
const api = grant(grantHost)
assert.deepEqual(api.names,['large.bin'])
const bytes = new Uint8Array(2)
assert.equal(api.crysirrorReadAt(0,4500000000,bytes),2)
assert.deepEqual([...bytes],[42,42])
assert.throws(()=>api.crysirrorReadAt(0,4999999999,bytes))
assert.throws(()=>api.crysirrorReadAt(1,0,bytes))
assert.throws(()=>grant({...grantHost,paths:['a','A']}))
assert.throws(()=>grant({...grantHost,paths:['../b']}))
await assert.rejects(api.crysirrorCommitFile('root/engine/one','save/a',bytes))
assert.deepEqual(await api.crysirrorLoadFiles('root/engine/one'),[])
allow=true
const pending=api.crysirrorCommitFile('root/engine/one','save/a',bytes)
bytes.fill(3)
await pending
assert.deepEqual(await api.crysirrorLoadFiles('root/engine/one'),[['save/a',Uint8Array.of(42,42)]])
assert.deepEqual(await api.crysirrorLoadFiles('root/engine'),[])
await assert.rejects(api.crysirrorCommitFile('root/engine/one','cache/../a',bytes))

const {createPlayer} = await import('../../../.shinki/web/adapter.js')
await assert.rejects(createPlayer({BrowserPlayer: {
  create() { throw Error('missing factory') },
}},grantHost,{clients:[]},'test'), /missing factory/)
assert.equal(globalThis.crysirrorReadAt,undefined)
const bind = await createPlayer({BrowserPlayer:{
  async create(_canvas,_project,names,lengths) {
    assert.deepEqual(names,['large.bin'])
    assert.deepEqual(lengths,[5000000000])
    return {}
  },
}},grantHost,{clients:[]},'test')
assert.equal(typeof globalThis.crysirrorReadAt,'function')
await assert.rejects(createPlayer({},grantHost,{},'test'),/already has/)
bind.release()
assert.equal(globalThis.crysirrorReadAt,undefined)

const {open} = await import('../../../.shinki/web/adapter.js')
const host = {...grantHost,spec:{implementations:[{plugin_id:'crysirror-avg32',family_id:'avg32'}]},sampleRate:48000,width:640,height:480,readSurface:()=>new Uint8Array(4)}
let active,closed=false
const apiModule = {
  BrowserPlayer:{async create(_canvas,project,names) {
    assert.equal(project,'')
    assert.deepEqual(names,['large.bin'])
    return {ready:true,inspect:()=>JSON.stringify({runtime:{sessions:[{engine:'avg32'}]}})}
  }},
  preparePlayer(player,id) {assert.equal(id,'crysirror-avg32');active=player},
  discardPlayer() {active=undefined},
  CoreKitSession:class {
    constructor(query,listing,w,h) {
      assert.equal(active.ready,true)
      assert.equal(w,640)
      assert.equal(h,480)
      assert.equal(listing.length,2)
      query()
    }
    free(){closed=true;active=undefined}
  },
}
await assert.rejects(open(apiModule,()=>{throw Error('bad query')},host),/bad query/)
assert.equal(globalThis.crysirrorReadAt,undefined)
assert.equal(globalThis.shinkiReadSurface,undefined)
const session = await open(apiModule,()=>{},host)
assert.equal(typeof globalThis.crysirrorReadAt,'function')
session.free()
assert.equal(closed,true)
assert.equal(globalThis.crysirrorReadAt,undefined)
assert.equal(globalThis.shinkiReadSurface,undefined)

await assert.rejects(open(apiModule,()=>{},{...host,spec:{implementations:[]}}),/Missing Web implementations/)
let rejected=false
const wrong = {...apiModule,BrowserPlayer:{async create(){return {
  inspect:()=>JSON.stringify({runtime:{sessions:[{engine:'crysirror-script-v1'}]}}),
  free(){rejected=true},
}}}}
await assert.rejects(open(wrong,()=>{},host),/does not match/)
assert.equal(rejected,true)
assert.equal(globalThis.crysirrorReadAt,undefined)

await assert.rejects(open(apiModule,()=>{}, {...host,settings:{implementation:'crysirror-invalid'}}), /Unavailable Web implementation/)
const pair = {implementations:[...host.spec.implementations,{plugin_id:'crysirror-majiro',family_id:'majiro'}]}
await assert.rejects(open(wrong,()=>{},{...host,spec:pair,settings:{implementation:'crysirror-majiro'}}),/does not match/)
