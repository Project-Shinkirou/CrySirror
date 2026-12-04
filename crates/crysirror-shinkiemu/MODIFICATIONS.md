# ShinkiEMU adapter

This crate connects the CrySirror player to ShinkiEMU's C ABI v3. The upstream
repository is [xmoezzz/CrySirror](https://github.com/xmoezzz/CrySirror). The
adapter is based on upstream commit
`f15fe4f1d84a921350b6ede15b718c940c54f922`.

One shared library exposes the CrySirror package descriptor and selects a
logical engine from the game's installed resources. Sessions use the CrySirror
VM, renderer, audio, virtual windows and saved-game formats. The adapter owns
the worker and translates ABI input, published frames and cancellation. The
default save location uses the same installed-game resolver as the CrySirror
desktop player.

On mobile, the adapter resolves that same per-game path under the app's private
data directory; iOS can use its sandbox `Library/Application Support`. Android
uses `AndroidContextV1` to bind the process's JavaVM and Application reference
before opening CPAL. OpenHarmony uses OHAudio with the same CrySirror PCM worker.

The [workspace license](../../LICENSE) and dependency notices apply. The
package producer collects the license and source information for dependencies
linked into the native library.

## Build the ShinkiEMU library

Run from this repository with Python 3.11+, Rust stable (at least 1.99), and the
requested Rust target installed. These commands produce the ABI v3 library and
Cargo build receipt, not the separate CrySirror application in `platform/`.

| Target | Mode | Native requirements |
| --- | --- | --- |
| `x86_64-unknown-linux-gnu` | `standalone` | Ubuntu 24.04: `build-essential clang pkg-config libasound2-dev libx11-dev` |
| `x86_64-apple-darwin` | `standalone` | macOS and Xcode with `macosx` SDK; minimum 13 |
| `aarch64-apple-darwin` | `standalone` | macOS and Xcode with `macosx` SDK; minimum 13 |
| `aarch64-linux-android` | `standalone` | cargo-ndk 4.1.2, NDK `30.0.16248370`, API 28, `arm64-v8a` |
| `x86_64-linux-android` | `standalone` | cargo-ndk 4.1.2, NDK `30.0.16248370`, API 28, `x86_64` |
| `aarch64-apple-ios` | `signed-input` | macOS and Xcode with `iphoneos` SDK; minimum 16 |
| `aarch64-apple-ios-sim` | `signed-input` | macOS and Xcode with `iphonesimulator` SDK; minimum 16 |
| `x86_64-apple-ios` | `signed-input` | macOS and Xcode with `iphonesimulator` SDK; minimum 16 |
| `aarch64-unknown-linux-ohos` | `signed-input` | DevEco native SDK 5.0.5 (API 17), local |
| `x86_64-unknown-linux-ohos` | `signed-input` | Same SDK, local simulator QA only |

For Android, set `ANDROID_NDK_HOME` to the pinned NDK directory. For OHOS, set
`OHOS_SDK_NATIVE` to `sdk/default/openharmony/native` and use a space-free build
output path. Use a clean checkout at the commit being staged, and keep outputs
outside it. Set `COREKIT` to a checkout at `ed344e07b3e4a29cbaca168a135050327300060a`.

```sh
rustup target add "$TARGET"
python -B .shinki/core-ci.py --target "$TARGET" --mode "$MODE" --out "$INPUT"
cargo install cargo-about --locked --version 0.9.3 --features cli --bin cargo-about
cargo run --locked --manifest-path "$COREKIT/Cargo.toml" -p shinki-emu-core-closure \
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

For iOS and OHOS, hand off `$ARTIFACT/$TARGET/CrySirror/` including `origin.json`
for the host's receipt review and signing. The iOS binary uses
`@rpath/CrySirror.framework/CrySirror`; OHOS uses `libshinki_emu_crysirror.so`.
The Android ZIP carries its C++ runtime and has no separate Java host artifact.
These recipes establish build inputs; actual platform acceptance is separate.
