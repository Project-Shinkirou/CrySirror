// SPDX-License-Identifier: MPL-2.0
// File capabilities for the single-threaded Manager Worker.
function relative(path) {
  if (typeof path !== 'string' || /[\\:\0]/.test(path) ||
      path.split('/').some(p => !p || p === '.' || p === '..'))
    throw Error('Invalid CrySirror path')
  return path
}
function saveKey(namespace, name) {
  relative(namespace)
  if (!/^(save|cache)\/.+/.test(relative(name))) throw Error('Invalid CrySirror mount')
  // Keep namespaces disjoint even when a client name matches a mount name.
  return 'crysirror/' + encodeURIComponent(namespace) + '/' + name
}
// Start the receiver before blocking. A new nested Worker cannot finish
// starting while its creator is already inside Atomics.wait.
const receiptSource = `
function receive({data, ports}) {
  const state = new Int32Array(data)
  const port = ports[0]
  const finish = ok => {
    clearTimeout(timeout)
    Atomics.store(state, 0, ok === true ? 1 : -1)
    Atomics.notify(state, 0)
    port.close()
  }
  const timeout = setTimeout(() => finish(false), 30000)
  port.onmessage = event => finish(event.data)
  port.onmessageerror = () => finish(false)
}
self.onmessage = event => {
  const control = event.ports[0]
  control.onmessage = receive
  control.postMessage("ready")
}`

async function startReceiver(host) {
  if (host.fileCommit !== 1 || typeof host.commitFile !== 'function' ||
      typeof DedicatedWorkerGlobalScope === 'undefined' ||
      !(globalThis instanceof DedicatedWorkerGlobalScope) ||
      !globalThis.crossOriginIsolated || typeof SharedArrayBuffer !== 'function' ||
      typeof Atomics.wait !== 'function' || typeof Worker !== 'function') return null
  const url = URL.createObjectURL(new Blob([receiptSource], {type: 'text/javascript'}))
  let worker
  const {port1, port2} = new MessageChannel()
  try {
    worker = new Worker(url)
    const ready = await new Promise(resolve => {
      const finish = ok => {
        clearTimeout(timeout)
        port1.onmessage = worker.onerror = null
        resolve(ok)
      }
      const timeout = setTimeout(() => finish(false), 30000)
      port1.onmessage = event => finish(event.data === 'ready')
      worker.onerror = event => { event.preventDefault(); finish(false) }
      // A direct control channel delivers new reply ports while the engine
      // Worker is blocked. Worker.postMessage itself may need a parent turn.
      worker.postMessage(null, [port2])
    })
    if (ready) return {
      submit(state, port) { port1.postMessage(state, [port]) },
      close() { port1.close(); worker.terminate() },
    }
  } catch {
    // The async Manager commit path remains available without this worker.
  } finally {
    URL.revokeObjectURL(url)
  }
  port1.close()
  port2.close()
  worker?.terminate()
  return null
}

function persistSync(receiver, path, bytes) {
  if (!receiver) throw Error('Synchronous Manager storage requires an isolated Worker with shared memory')
  // Each request owns its slot and both ports. The helper receives no path
  // or bytes. Only Manager can complete this request with a boolean receipt.
  const state = new Int32Array(new SharedArrayBuffer(Int32Array.BYTES_PER_ELEMENT))
  const {port1, port2} = new MessageChannel()
  try {
    receiver.submit(state.buffer, port1)
    const deadline = performance.now() + 30000
    globalThis.postMessage({type:'persist', path, bytes}, [port2])
    const remaining = deadline - performance.now()
    if (remaining <= 0 || Atomics.wait(state, 0, 0, remaining) === 'timed-out' ||
        performance.now() > deadline) throw Error('Manager storage receipt timed out')
    if (Atomics.load(state, 0) !== 1) throw Error('Manager rejected write')
  } finally {
    port1.close()
    port2.close()
  }
}

export function grant(host) {
  if (!host.commitFile) throw Error('Manager storage receipts required')
  const writable = new Map(host.saves)
  let receiver
  const names = [], lengths = [], ids = [], unique = new Set()
  for (const [id,path] of host.paths.entries()) {
    const name = relative(path)
    if (name.toLowerCase().startsWith('crysirror/')) continue
    const size = host.files[id].size
    if (!Number.isSafeInteger(size) || size<0 || unique.has(name.toLowerCase()))
      throw Error('Invalid or ambiguous CrySirror asset')
    unique.add(name.toLowerCase())
    names.push(name)
    lengths.push(size)
    ids.push(id)
  }
  return {
    names, lengths,
    async prepareStorage() { receiver = await startReceiver(host) },
    releaseStorage() { receiver?.close(); receiver = null },
    crysirrorReadAt(index, offset, output) {
      if (!Number.isSafeInteger(index) || index<0 || index>=ids.length ||
          !Number.isSafeInteger(offset) || offset<0 || offset>lengths[index] ||
          !(output instanceof Uint8Array) || output.length>lengths[index]-offset)
        throw Error('Invalid CrySirror read')
      const n = host.readAt(ids[index], offset, output)
      if (n !== output.length) throw Error('Short CrySirror read')
      return n
    },
    async crysirrorLoadFiles(namespace) {
      const prefix = 'crysirror/' + encodeURIComponent(relative(namespace)) + '/'
      return [...writable].filter(([k]) => k.startsWith(prefix)).map(([k,v]) => {
        const name = k.slice(prefix.length)
        saveKey(namespace, name)
        return [name,v.slice()]
      })
    },
    crysirrorCommitFileSync(namespace, name, data) {
      const path = saveKey(namespace,name)
      if (!(data instanceof Uint8Array) || data.length>4*1024*1024)
        throw Error('Invalid CrySirror write')
      const owned = new Uint8Array(data)
      persistSync(receiver, path, owned)
      writable.set(path,owned)
      return true
    },
    async crysirrorCommitFile(namespace, name, data) {
      const path = saveKey(namespace,name)
      if (!(data instanceof Uint8Array) || data.length>4*1024*1024)
        throw Error('Invalid CrySirror write')
      const owned = data.slice()
      if (await host.commitFile(path,owned) !== true) throw Error('Manager rejected write')
      writable.set(path,owned)
    },
  }
}

// The caller retains the registry-backed project, never substitutes a script VM
// when the upstream Worker build lacks the selected factory.
export async function createPlayer(module, host, project, saveKey) {
  const {names, lengths, prepareStorage, releaseStorage, ...callbacks} = grant(host)
  const previous = new Map(Object.keys(callbacks).map(k => [k, globalThis[k]]))
  const release = () => {
    releaseStorage()
    for (const [k, value] of previous) {
      if (value === undefined) delete globalThis[k]
      else globalThis[k] = value
    }
  }
  if ([...previous.values()].some(v => v !== undefined))
    throw Error('Worker already has a CrySirror grant')
  Object.assign(globalThis,callbacks)
  try {
    await prepareStorage()
    const player = await module.BrowserPlayer.create(
      host.canvas, project === null ? '' : JSON.stringify(project), names, lengths, saveKey, [], '',
      host.font ? new Uint8Array(host.font) : undefined,
    )
    return {player, release}
  } catch (error) {
    release()
    throw error
  }
}

// Manager's loader imports adapter.js from an isolated blob. Keep the entire
// binding self-contained so no relative modules escape the granted file set.
export async function open(module, query, host) {
  if (host.sampleRate !== 48000) throw Error('CrySirror requires clocked 48 kHz PCM')
  const rows = host.entry?.runtime?.implementations ?? host.spec?.implementations
  if (!Array.isArray(rows) || !rows.length) throw Error('Missing Web implementations')
  const requested = host.settings?.implementation
  if (requested && !rows.some(row => row.plugin_id === requested))
    throw Error('Unavailable Web implementation')
  const {player,release} = await createPlayer(module,host,null,'manager')
  const previous = globalThis.shinkiReadSurface
  globalThis.shinkiReadSurface = host.readSurface
  const dispose = () => {
    release()
    if (previous === undefined) delete globalThis.shinkiReadSurface
    else globalThis.shinkiReadSurface = previous
  }
  try {
    const {sessions} = JSON.parse(player.inspect()).runtime
    const engine = sessions.length === 1 ? sessions[0].engine : undefined
    const family = engine === 'nsystem' ? 'n-system' : engine
    const selected = rows.find(row => row.family_id === family)
    if (!selected || (requested && requested !== selected.plugin_id)) {
      player.free()
      throw Error('Detected game does not match a selected Web implementation')
    }
    module.preparePlayer(player, selected.plugin_id)
    const listing = host.paths.map((p,i) => [p,host.files[i].size])
    const session = new module.CoreKitSession(query,listing,host.width,host.height)
    const free = session.free.bind(session)
    session.free = () => {
      try { free() } finally { dispose() }
    }
    return session
  } catch (error) {
    module.discardPlayer()
    dispose()
    throw error
  }
}
