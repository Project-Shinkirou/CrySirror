# SPDX-License-Identifier: MPL-2.0
"""Enforce CrySirror's exported entry point before the common archive step."""
import json
import os
from pathlib import Path
import subprocess

target = os.environ["CORE_TARGET"]
if target.endswith("-linux-ohos"):
    directory = Path("core-artifact") / target / os.environ["CORE_PLUGIN"]
    manifest = json.loads((directory / "core.json").read_bytes())
    library = directory / manifest["library"]
    nm = Path(os.environ["OHOS_SDK_NATIVE"]) / "llvm/bin" / ("llvm-nm.exe" if os.name == "nt" else "llvm-nm")
    exports = subprocess.check_output([nm, "--dynamic", "--defined-only", library], text=True)
    if not any(line.split()[-2:] == ["T", "shinki_emu_query"] for line in exports.splitlines()):
        raise ValueError("missing OHOS shinki_emu_query export")
