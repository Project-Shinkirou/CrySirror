# CrySirror installed-game browser host

The browser wrapper owns one CoreKit v4 installed game session per Worker.
The Worker calls the upstream detector on the granted root. Full reads retain
the existing 64 MiB per-file limit. Opening an
asset for range reads avoids both the single-file and import aggregate
limits. The VM still sees only its scoped storage. Manager commits save and
cache bytes under a client-specific namespace before the asynchronous
storage job reports success. QLIE also writes synchronously. A dedicated
receipt Worker waits for Manager on a private channel per request. The
game Worker sleeps on a SharedArrayBuffer until that reply. Failure,
missing isolation and a 30 second timeout all reject the write.
The package requires cross-origin isolation and Manager fileCommit v1.

The dedicated Worker owns the WebGPU canvas, clock, input edges and 48 kHz
stereo PCM queue. Only completed presentations advance the frame identity.
This host provides no native scene submission, texture upscaling or
caption and replacement interface. The selected upstream VM runs the installed scenario.

Local validation used an installed AVG32 game and an installed QLIE game.
RealLive, SugarPot, Majiro and KiriKiri were checked with engine fixtures.
These checks only cover the tested scenes. QLIE games that start a native
video worker and KiriKiri games requiring expaint.dll remain blocked.

Build with the locked workspace on stable Rust and wasm-bindgen-cli 0.2.129.
The ABI thunk derives from Project-Shinkirou/ethornell-rs
18c7f901e9f05a5719c04bfe1a48f3470d662d24 under MPL-2.0. Keep the generated
bindings and the Worker adapter together.

    rustup target add wasm32-unknown-unknown --toolchain stable
    cargo +stable build --release --locked --target wasm32-unknown-unknown -p crysirror-shinkiemu-web --lib
    wasm-bindgen target/wasm32-unknown-unknown/release/crysirror_shinkiemu_web.wasm --target web --no-typescript --remove-name-section --out-dir target/worker
    node crates/crysirror-web/shinki/grant.test.mjs
    python crates/crysirror-shinkiemu-web/smoke.py MANAGER target/worker GAME OUTPUT --font LOCAL_TTF --audio-device nullaudiodevice

The smoke loads the generated bindings and the shared adapter.js into an unchanged
Manager Worker on localhost. It exercises an isolated in-memory save overlay
and a clocked null sink. Add --require-pcm to advance past silent opening scenes and require a
nonzero buffer within 195 performance reports.

The native descriptor keeps all 34 logical implementations. The Web package
exposes the subset in .shinki/web-runtime.json. The upstream detect_source
function produces the launch plan. The Worker selects a CoreKit directory
entry for the resulting engine and refuses a conflicting implementation ID.
Pass --implementation crysirror-avg32 or another listed ID to smoke.py to
assert the result. Use --width and --height to select the canvas size.

On the browser target, crysirror-launch binds the upstream bootstrap clock
to web_time and its one millisecond sleep to a Worker timer. The build
checks the upstream function digest and reverses the binding changes for
a byte comparison. The release workflow independently verifies the emitted
function and mount budget. Add --check-timer to a smoke with a pending
archive mount to verify timer resumption before play.

Open requires WebGPU, a Manager-provided font and a 48 kHz clock. The
Worker excludes the Unity player, CLR, Ruffle and JavaScript project host.
The smoke uses an in-memory store. A separate QLIE check used Manager's
IndexedDB and verified system data after reopening. Neither test opens
an audio device.

Use the release workflow's Cargo profile and two build jobs. The codegen
and wasm-bindgen phases run sequentially. Standard CoreKit staging consumes
.shinki/web-runtime.json and checks the final ZIP below 126 MiB for the
stable Manager inventory.

Release 0.2.0-shinki-15 keeps the established rolling base at upstream
2692d046b0da7a07b14193eaaf3f80c98f2ef52f. The upstream has no stable tag.
Cargo.lock uses wasm-bindgen 0.2.129 for this target.
