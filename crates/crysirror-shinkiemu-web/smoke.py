"""Exercise local Worker bindings with Manager Worker and an explicit clocked null sink."""

from pathlib import Path
import argparse, tempfile, shutil, threading, json
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from playwright.sync_api import sync_playwright


class WorkerHandler(SimpleHTTPRequestHandler):
    def end_headers(self):
        self.send_header("Cross-Origin-Opener-Policy", "same-origin")
        self.send_header("Cross-Origin-Embedder-Policy", "require-corp")
        super().end_headers()


parser = argparse.ArgumentParser()
for item in ("manager", "pkg", "game", "output"):
    parser.add_argument(item, type=Path)
parser.add_argument("--font", type=Path, required=True)
parser.add_argument(
    "--require-pcm",
    action="store_true",
    help="Advance opening scenes until nonzero PCM (up to 195 performance reports)",
)
parser.add_argument("--audio-device", choices=["nullaudiodevice"], required=True)
parser.add_argument(
    "--implementation", help="Require this logical core ID after upstream detection"
)
parser.add_argument(
    "--grant-file",
    action="append",
    default=[],
    help="An additional, explicitly selected relative resource path",
)
parser.add_argument("--width", type=int, default=640)
parser.add_argument("--height", type=int, default=480)
parser.add_argument("--hold-ms", type=int, default=650)
parser.add_argument(
    "--check-timer",
    action="store_true",
    help="Check asynchronous 1 ms Worker timer resumption before startup",
)
args = parser.parse_args()
if not (
    0 < args.width <= 8192 and 0 < args.height <= 8192 and 0 <= args.hold_ms <= 10000
):
    parser.error("Invalid canvas size or key duration")

web = args.manager.resolve() / "Platforms/Web"
repo = Path(__file__).resolve().parents[2]
output = args.output.resolve()
output.mkdir(parents=True, exist_ok=True)
# Grant game resources as read-only File objects. Additional files must be
# selected explicitly. Never expose the installation through the HTTP server.
files = sorted(
    p.resolve()
    for p in args.game.rglob("*")
    if p.is_file()
    and not {"save", "saves", "savedata", "cache"}.intersection(
        x.lower() for x in p.relative_to(args.game).parts[:-1]
    )
    and (
        p.relative_to(args.game).as_posix().lower()
        in {"renpy/__init__.py", "renpy/vc_version.py", "run_game.py"}
        or p.relative_to(args.game).as_posix() in args.grant_file
        or p.suffix.lower()
        in {
            ".ini",
            ".ard",
            ".cgm",
            ".cur",
            ".dat",
            ".koe",
            ".pdt",
            ".txt",
            ".wav",
            ".ttf",
            ".otf",
            ".nsa",
            ".sar",
            ".ogg",
            ".png",
            ".jpg",
            ".bmp",
            ".xp3",
            ".aos",
            ".scr",
            ".ain",
            ".ald",
            ".arc",
            ".mjo",
            ".mjs",
            ".env",
            ".scn",
            ".int",
            ".xml",
            ".qst",
            ".pak",
            ".pck",
            ".ybn",
            ".bin",
            ".tjs",
            ".ks",
            ".tlg",
            ".g00",
            ".gan",
            ".nwa",
            ".ovk",
            ".owp",
            ".rpa",
            ".rpy",
            ".rpyc",
        }
    )
)
assert files and all(p.is_relative_to(args.game.resolve()) for p in files)
with tempfile.TemporaryDirectory() as temp:
    folder = Path(temp)
    shutil.copyfile(
        args.pkg / "crysirror_shinkiemu_web_bg.wasm", folder / "shinki_emu_core.wasm"
    )
    shutil.copyfile(args.pkg / "crysirror_shinkiemu_web.js", folder / "bindings.js")
    shutil.copyfile(repo / ".shinki/web/adapter.js", folder / "adapter.js")
    shutil.copyfile(args.font, folder / "font.ttf")
    # Observe the actual runtime factories once before wasm-bindgen transfers
    # ownership to the CoreKit session. Never print the private game state.
    adapter = folder / "adapter.js"
    adapter.write_text(
        adapter.read_text().replace(
            "module.preparePlayer(player, selected.plugin_id)",
            """console.info('registered factories', JSON.stringify(JSON.parse(player.inspect()).runtime.adapters))
        console.info('selected factories', JSON.stringify(sessions.map(s=>s.engine)))
        console.info('selected implementation', selected.plugin_id)
        module.preparePlayer(player, selected.plugin_id)""",
        )
    )

    if args.check_timer:
        adapter.write_text(
            """
const originalTimeout=globalThis.setTimeout.bind(globalThis)
let armed=0, resumed=0
globalThis.setTimeout=(cb,ms,...args) => {
  if(ms!==1) return originalTimeout(cb,ms,...args)
  armed++
  return originalTimeout((...values)=>{resumed++;cb(...values)},ms,...args)
}
"""
            + adapter.read_text().replace(
                "module.preparePlayer(player, selected.plugin_id)",
                """
        globalThis.setTimeout=originalTimeout
        console.info("timer counts",armed,resumed)
        if(!armed||!resumed) throw Error("No 1 ms startup timer was resumed")
        module.preparePlayer(player, selected.plugin_id)
""",
            )
        )
    shutil.copyfile(repo / ".shinki/web/web.json", folder / "web.json")
    for name in ("worker.js", "gpu.js", "core-loader.js"):
        shutil.copyfile(web / name, folder / name)
    (folder / "index.html").write_text(
        f'<input type="file" multiple><canvas width="{args.width}" height="{args.height}"></canvas>'
    )
    server = ThreadingHTTPServer(
        ("127.0.0.1", 0), partial(WorkerHandler, directory=temp)
    )
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        with sync_playwright() as pw:
            browser = pw.chromium.launch(
                channel="chrome",
                args=[
                    "--disable-audio-output",
                ],
            )
            page = browser.new_page()
            page.on("console", lambda msg: print(msg.text, flush=True))
            page.on("pageerror", lambda msg: print(msg, flush=True))
            page.add_init_script(
                "globalThis.requested = " + json.dumps(args.implementation) + ";"
            )
            page.goto("http://127.0.0.1:%d/" % server.server_port)
            page.locator("input").set_input_files([str(p) for p in files])
            page.evaluate(
                """async paths => {
              const fetchBytes = async path => (await fetch(path)).arrayBuffer()
              const files = [...document.querySelector('input').files]
              const element=document.querySelector('canvas')
              const canvas = element.transferControlToOffscreen()
              const w = new Worker('./worker.js', {type:'module'})
              const {port1,port2} = new MessageChannel()
              window.evidence = {reports:0, pcm:0, nonzero:false}
              window.worker = w
              let sink, pending = 0
              port1.onmessage = ({data}) => {
                pending--
                if (!(data instanceof Float32Array) || data.length!==1920)
                  evidence.error='bad stereo PCM'
                evidence.pcm += data.length/2
                if (data.some(x=>x!==0)) evidence.nonzero = true
              }
              w.onerror = e => evidence.error=e.message
              w.onmessage = event => {
                const {data}=event
                const {type}=data
                if(type==='persist') {
                  if(!data.path.startsWith('crysirror/')) throw Error('unexpected save namespace')
                  // No writes to the installation. Acknowledge only an isolated in-memory copy.
                  window.testSaves ??= new Map()
                  window.testSaves.set(data.path,data.bytes?.slice())
                  event.ports[0]?.postMessage(true)
                }
                if(type==='started') sink=setInterval(()=>{
                  if (pending<8) {pending++;port1.postMessage(960)}
                },20)
                if(type==='performance') {
                  evidence.reports++
                  if(evidence.reports===3) w.postMessage({type:'snapshot'})
                }
                if(type==='surface') evidence.snapshot=data.size
                if(type==='error') evidence.error=data.message
                if(type==='closed'||type==='error') {clearInterval(sink);evidence.done=true}
              }
              w.postMessage({type:'start',spec:await (await fetch('web.json')).json(),files,paths,saves:[],fileCommit:1,font:await fetchBytes("font.ttf"),
                canvas,width:canvas.width,height:canvas.height,settings:{implementation:globalThis.requested},sampleRate:48000,audioPort:port2,
                display:{passes:[],period:0},glue:await fetchBytes('bindings.js'),
                wasm:await fetchBytes('shinki_emu_core.wasm'),adapter:await fetchBytes('adapter.js')
              },[canvas,port2])
            }""",
                [p.relative_to(args.game.resolve()).as_posix() for p in files],
            )
            page.wait_for_function(
                "evidence.error || evidence.done || (evidence.reports>=5 && evidence.snapshot && evidence.pcm)",
                timeout=180000,
            )
            result = page.evaluate("evidence")
            print(result, flush=True)
            assert (
                not result.get("error")
                and result.get("snapshot") == args.width * args.height * 4
            ), result
            page.locator("canvas").screenshot(path=output / "frame.png")
            page.evaluate(
                """async hold => {
              worker.postMessage({type:'input',kind:4,code:13,x:0,y:0,value:0})
              await new Promise(resolve=>setTimeout(resolve,hold))
              worker.postMessage({type:'input',kind:5,code:13,x:0,y:0,value:0})
              worker.postMessage({type:'pause',mask:1})
              worker.postMessage({type:'pause',mask:0})
            }""",
                args.hold_ms,
            )
            if args.require_pcm:
                # Allow silent publisher logos to complete before checking audio.
                page.evaluate("""() => {
                  window.advance = setInterval(() => {
                    if (evidence.done || evidence.nonzero) return clearInterval(advance)
                    for (const kind of [4,5])
                      worker.postMessage({type:'input',kind,code:13,x:0,y:0,value:0})
                  },1250)
                }""")
            page.wait_for_function(
                "evidence.done || (evidence.reports>=10 && evidence.nonzero) || evidence.reports>=195"
                if args.require_pcm
                else "evidence.done || (evidence.reports>=10)",
                timeout=330000,
            )
            page.locator("canvas").screenshot(path=output / "after-input.png")
            page.evaluate("worker.postMessage({type:'close'})")
            page.wait_for_function("evidence.done", timeout=15000)
            result = page.evaluate("evidence")
            print(result)
            assert (
                not result.get("error")
                and result["reports"] >= 7
                and (result["nonzero"] or not args.require_pcm)
            )
            browser.close()
    finally:
        server.shutdown()
        server.server_close()
