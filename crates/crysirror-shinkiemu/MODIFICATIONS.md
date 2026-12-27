# ShinkiEMU adapter

This crate connects the CrySirror player to ShinkiEMU's C ABI v4. The upstream
repository is [xmoezzz/CrySirror](https://github.com/xmoezzz/CrySirror). The
adapter is based on upstream commit
`2692d046b0da7a07b14193eaaf3f80c98f2ef52f`.

The YU-RIS entry shares a single ABI table across ERIS source, standalone
YST, compiled ysbin and script version 119. Launch plans preserve the
dialect-specific adapter. The Shinki native and Web packages disable the launcher's default features.
The standalone player keeps `rpg-engines` (RPG Maker, WOLF and SRPG Studio),
`simulation-engines` (CM3D2, COM3D2 and AmanatsuLocation) and `naughty-dog`
(Uncharted 1–3). The native package enables `unity-player` independently.
Build each package separately to avoid Cargo feature unification across hosts.

One shared library exposes the CrySirror package descriptor and selects a
logical engine from the game's installed resources. Sessions use the CrySirror
VM, renderer, audio, virtual windows and saved-game formats. The adapter owns
the worker and translates ABI input, published frames and cancellation. The
default save location uses the same installed-game resolver as the CrySirror
desktop player.

The optional ShinkiEMU frame-pacing and dynamic-render-extent extensions
deliver the latest host requests to the session worker. Pacing limits the
submission of presentation frames while simulation and PCM keep their
existing tick. A new raster is published only after a frame with the
requested geometry completes. Without a host pacing hint, rendering
follows the worker's own tick.

On mobile, the adapter resolves that same per-game path under the app's private
data directory; iOS can use its sandbox `Library/Application Support`. Android
uses `AndroidContextV1` to bind the process's JavaVM and Application reference
before opening CPAL. OpenHarmony uses OHAudio with the same CrySirror PCM worker.

The core links GPL code in the same shared library. `crysirror-launch`
directly pulls in `crysirror-formats-arc` and `crysirror-circus`
(GPL-3.0-or-later), `crysirror-minori` (GPL-3.0-only for its adopted files,
MPL-2.0 for CrySirror-authored files), and `crysirror-nscripter` and
`crysirror-system4` (GPL-2.0-or-later). System4 pulls in
`crysirror-text-legacy` (GPL-2.0-or-later). Their license and source ledgers
are in those crates. The workspace license identifies CrySirror-authored
source; it does not describe all code in the combined library.

The Rust WMV codec also links LGPL code. See `WMV-WMA-NOTICE.md` in the package
([source notice](../crysirror-codec-wmv/NOTICE.md)) for the affected video and
audio files, original copyright notices and FFmpeg references.

## Exact source and modified builds

Use `identity.adapter.repo` and `identity.adapter.commit` in the standalone
ZIP's `core.json` (or `repo` and `commit` in a Manager input's `origin.json`):

```sh
git clone https://github.com/Project-Shinkirou/CrySirror.git CrySirror
cd CrySirror
git checkout --detach "$ADAPTER_COMMIT"
cargo fetch --locked --target "$TARGET"
```

This checkout provides the workspace and vendored source, the lockfile for
registry and Git sources, and the library build and install controls below.
The package's `licenses/pinned-sources.txt` records Git revisions and
`licenses/rust-licenses.html` records dependency notices. Keep the exact
source and linked inputs obtainable from the release for as long as its
binaries are offered; upstream reference files alone are not the source of
the compiled Rust ports.

To relink against modified WMV or WMA code, edit or replace the relevant Rust
modules in `crates/crysirror-codec-wmv/src/` (preserve their Rust interfaces)
and run the same `.shinki/core-ci.py` build below with the same target, mode
and toolchain. Cargo relinks those sources into the replacement
library; the `compiler-artifact` records in `cargo.jsonl` give its path. Use
that library in your own build or development install. The official staging
step requires a clean checkout to prevent modified output from being labelled
as the official release. For a Manager-bundled iOS Framework or OHOS library,
rebuilding the core is only the first step: test and document how recipients
can replace it and sign/install the modified app for each distribution channel.

## Build the ShinkiEMU library

Run from this repository with Python 3.11+, Rust stable (at least 1.99), and the
requested Rust target installed. These commands produce the ABI v4 library and
Cargo build receipt, not the separate CrySirror application in `platform/`.
Ruffle needs a host Java executable. Install a Java 17 JDK and set `JAVA_HOME`
to its installation directory before building. The build driver puts the
host JDK on `PATH` for Ruffle and sets `JAVA_HOME` for Android's `sdkmanager`.

| Target | Mode | Native requirements |
| --- | --- | --- |
| `x86_64-pc-windows-msvc` | `standalone` | Visual Studio C++ toolset and x64 redistributable |
| `x86_64-unknown-linux-gnu` | `standalone` | Ubuntu 24.04: `build-essential clang pkg-config libasound2-dev libx11-dev` |
| `x86_64-apple-darwin` | `standalone` | macOS and Xcode with `macosx` SDK; minimum 13 |
| `aarch64-apple-darwin` | `standalone` | macOS and Xcode with `macosx` SDK; minimum 13 |
| `aarch64-linux-android` | `standalone` | cargo-ndk 4.1.2, NDK `30.0.16248370`, API 28, `arm64-v8a` |
| `x86_64-linux-android` | `standalone` | cargo-ndk 4.1.2, NDK `30.0.16248370`, API 28, `x86_64` |
| `aarch64-apple-ios` | `signed-input` | macOS and Xcode with `iphoneos` SDK; minimum 16 |
| `aarch64-apple-ios-sim` | `signed-input` | macOS and Xcode with `iphonesimulator` SDK; minimum 16 |
| `x86_64-apple-ios` | `signed-input` | macOS and Xcode with `iphonesimulator` SDK; minimum 16 |
| `aarch64-unknown-linux-ohos` | `signed-input` | DevEco native SDK, local or shinki-ohos runner |
| `x86_64-unknown-linux-ohos` | `signed-input` | Same SDK, local simulator QA only |

For Android, set `ANDROID_NDK_HOME` to the pinned NDK directory. For OHOS, set
`OHOS_SDK_NATIVE` to `sdk/default/openharmony/native` and use a space-free build
output path. Use a clean checkout at the commit being staged, and keep outputs
outside it. Set `COREKIT` to a checkout at `3b1d6e97dcfae94a6fa7b2991014cf89ea9059e9`,
the staging tools revision used by CI.

```sh
rustup target add "$TARGET"
python -B .shinki/core-ci.py --target "$TARGET" --mode "$MODE" --out "$INPUT"
cargo install cargo-about -j 1 --locked --version 0.9.3 --features cli --bin cargo-about
cargo run -j 1 --locked --manifest-path "$COREKIT/Cargo.toml" -p shinki-emu-core-closure \
  --target host-tuple -- --source . --corekit "$COREKIT" --producer crysirror-shinkiemu \
  --plugin-id CrySirror --target "$TARGET" --mode "$MODE" --cargo-messages "$INPUT/cargo.jsonl" \
  --about-config .shinki/about.toml --output "$INPUT/closure.json"
python -B "$COREKIT/tools/core-ci/stage_core.py" --source . \
  --repo https://github.com/Project-Shinkirou/CrySirror --commit "$(git rev-parse HEAD)" \
  --attribution .shinki/attribution.json --producer crysirror-shinkiemu \
  --plugin-id CrySirror --target "$TARGET" --mode "$MODE" --cargo-messages "$INPUT/cargo.jsonl" \
  --closure "$INPUT/closure.json" --output "$ARTIFACT"
python -B "$COREKIT/tools/core-ci/verify_core_asset.py" "$ARTIFACT" \
  --plugin-id CrySirror --target "$TARGET" --mode "$MODE"
```

For the iOS and OHOS device release ZIPs, run the archive step after verifying
the signed-input stage:

```sh
python -B .shinki/mobile-package.py --corekit "$COREKIT" package \
  --source . --stage "$ARTIFACT" --target "$TARGET" --plugin-id CrySirror \
  --producer crysirror-shinkiemu --library-package crysirror-shinkiemu \
  --cargo-messages "$INPUT/cargo.jsonl" --closure "$INPUT/closure.json" --output "$ZIP_OUTPUT"
```

Both ZIPs use the same v2 fork identity as the desktop packages. The iOS
`ios-aarch64` ZIP carries a thin device dylib with install name
`@rpath/CrySirror.framework/CrySirror`. The OHOS `ohos-aarch64` ZIP carries
`libshinki_emu_crysirror.so` and its resolved redistributable runtime closure.
ShinkiEMU's `assemble-mobile.yml` supplies the Manager base, assembles the
framework or HAP library layout, and signs the composed application.

The core publish workflow builds the two device ZIPs on macOS and the
owner's Windows runner labelled `shinki-ohos`. Configure the runner's native
SDK with the `OHOS_SDK_NATIVE` repository variable. Release assets are published
together after all eight targets pass CoreKit verification.
The Android ZIP carries its C++ runtime and has no separate Java host artifact.
These recipes establish build inputs; actual platform acceptance is separate.
