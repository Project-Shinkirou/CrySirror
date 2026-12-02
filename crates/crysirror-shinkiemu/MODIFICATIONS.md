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

The [workspace license](../../LICENSE) and dependency notices apply. The
package producer collects the license and source information for dependencies
linked into the native library.
