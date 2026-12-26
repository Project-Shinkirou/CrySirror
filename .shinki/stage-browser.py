"""Package the Worker bindings and stage through the common CoreKit verifier."""

import argparse
import json
from pathlib import Path
import subprocess
import sys
from zipfile import ZipFile
import tempfile

repo = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser(description=__doc__)
for name in ("manager", "corekit", "pkg", "output"):
    parser.add_argument(name, type=Path)
parser.add_argument("--target", required=True, choices=["wasm32-unknown-unknown"])
args = parser.parse_args()
manager = args.manager.resolve() / "Platforms/Web"
sys.path.insert(0, str(manager))
sys.path.insert(0, str(args.corekit.resolve() / "tools/core-ci"))
from web import package_core
from stage_web import stage

out = args.output.resolve()
out.mkdir(parents=True, exist_ok=True)
descriptor = repo / ".shinki/web/web.json"
notices = out / "rust-licenses.html"
subprocess.run(
    [
        "cargo-about",
        "generate",
        "--locked",
        "--fail",
        "--manifest-path",
        "crates/crysirror-shinkiemu-web/Cargo.toml",
        "--config",
        ".shinki/about.toml",
        "--target",
        args.target,
        "--output-file",
        str(notices),
        str(args.corekit.resolve() / "tools/core-ci/core-closure/about.hbs"),
    ],
    cwd=repo,
    check=True,
)
package_core(repo, descriptor, args.pkg, out, "http://127.0.0.1")
commit = subprocess.check_output(
    ["git", "rev-parse", "HEAD"], cwd=repo, text=True
).strip()
stage(
    repo,
    "https://github.com/Project-Shinkirou/CrySirror",
    commit,
    "CrySirror",
    args.target,
    out / "v2/CrySirror-web.zip",
    out / "staged",
    attribution=Path(".shinki/attribution.json"),
    notices=notices,
)
(archive,) = (out / "staged").glob("*.zip")
# Leave headroom for IndexedDB's structured-clone record in stable Manager.
if archive.stat().st_size >= 126 * 1024 * 1024:
    raise ValueError("Web package exceeds the 126 MiB storage budget")
with tempfile.TemporaryDirectory() as tmp, ZipFile(archive) as z:
    expected = json.loads((repo / ".shinki/web-runtime.json").read_text())[
        "implementations"
    ]
    metadata = json.loads(z.read("core.json"))
    spec = json.loads(z.read("web.json"))
    if (
        metadata["runtime"]["implementations"] != expected
        or spec["implementations"] != expected
        or metadata["version"] != spec["version"]
        or metadata["runtime"]["target"] != args.target
    ):
        raise ValueError("staged runtime does not match the reviewed Web subset")
    root = Path(tmp)
    (root / "bindings.mjs").write_bytes(z.read("bindings.js"))
    (root / "core-loader.mjs").write_bytes((manager / "core-loader.js").read_bytes())
    (root / "core.wasm").write_bytes(z.read("shinki_emu_core.wasm"))
    subprocess.run(
        [
            "node",
            "--input-type=module",
            "-e",
            """
import {readFileSync} from 'node:fs'
import init, {CoreKitSession} from './bindings.mjs'
import {checkedQuery} from './core-loader.mjs'
import assert from 'node:assert/strict'
const api = await init({module_or_path:readFileSync('core.wasm')})
const query = checkedQuery(api)
assert.throws(() => new CoreKitSession(query, [['unknown',0]], 960, 540), /probe status/)
""",
        ],
        cwd=root,
        check=True,
    )
