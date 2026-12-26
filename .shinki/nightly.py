"""Replay the shinki delta on the exact upstream tree, without checking it out."""
import json
import os
import re
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path


def git(*args, data=None):
    return subprocess.check_output(["git", *args], input=data).decode().strip()


def merge_zip_features(base, adapter, upstream, tree):
    """Handle only the independently added zip lock entry with SDK deflate."""
    def lock(ref):
        return git("show", ref + ":Cargo.lock") + "\n"

    def package(text):
        return [p for p in tomllib.loads(text)["package"] if p["name"] == "zip"]

    if package(lock(base)):
        raise ValueError("review changes to existing zip dependency")
    ours, = package(lock(adapter))
    theirs, = package(lock(upstream))
    sdk = set(ours.pop("dependencies"))
    deps = set(theirs.pop("dependencies"))
    # The Web-enabled adapter already uses upstream's Windows binding.
    # Require exactly one reviewed binding on each side before comparing features.
    sdk_windows = {d for d in sdk if d.split()[0] == "windows-sys"}
    upstream_windows = {d for d in deps if d.split()[0] == "windows-sys"}
    if (ours != theirs or ours["version"] != "9.10.1"
            or ours.get("source") != "registry+https://github.com/rust-lang/crates.io-index"
            or not re.fullmatch("[a-f0-9]{64}", ours.get("checksum", ""))
            or sdk_windows not in ({"windows-sys 0.61.2"}, {"windows-sys 0.101.0"})
            or upstream_windows != {"windows-sys 0.101.0"}
            or (sdk - sdk_windows) - deps != {"zopfli"}):
        raise ValueError("review zip dependency resolution")
    # Only this independently added block may contain conflict markers.
    # Cargo selected the upstream Windows binding and the SDK's zopfli feature.
    pattern = r'(?ms)^\[\[package\]\]\nname = "zip"\n.*?(?=^\[\[package\]\]|\Z)'
    entry, = re.findall(pattern, lock(upstream))
    entry = entry.replace('\n]\n', '\n "zopfli",\n]\n')
    result, count = re.subn(pattern, lambda _: entry, lock(tree))
    if count != 1 or package(result) != [dict(theirs, dependencies=sorted(deps | {"zopfli"}))]:
        raise ValueError("review merged Cargo.lock")
    return result


PSD_COLOR = "crates/crysirror-image/src/psd/adjust/color.rs"
# Run 12. Pin the three reviewed file versions, independently of commit IDs.
PSD_BLOBS = (
    "2ead4592f026a6ea4a2315c5e383e0d69271f59e",  # attribution base
    "c963bfd1f37818b9a804ea51c55960e50c0f27de",  # Shinki neutral guard + test
    "4a723262484da39a7e551658b760d1548cf5057c",  # upstream chroma weighting
)


def merge_psd_color(base, adapter, upstream):
    blobs = tuple(git("rev-parse", ref + ":" + PSD_COLOR) for ref in (base, adapter, upstream))
    if blobs != PSD_BLOBS:
        raise ValueError("review PSD selective-color changes before replay")
    # Chroma weighting already gives grays zero hue opacity. Keep the
    # upstream red seam correction and gradient dithering, plus our gray test.
    source = git("show", upstream + ":" + PSD_COLOR)
    white = "        assert_eq!(op.apply([255; 3]), [255; 3]);"
    gray = "        assert_eq!(op.apply([128; 3]), [128; 3]);"
    if source.count(white) != 1 or gray in source:
        raise ValueError("review PSD neutral regression fixture")
    return source.replace(white, white + "\n" + gray) + "\n"


def replay(adapter, upstream, previous):
    adapter, upstream = (git("rev-parse", "--verify", ref + "^{commit}") for ref in (adapter, upstream))
    path = ".shinki/attribution.json"
    evidence = json.loads(git("show", f"{adapter}:{path}"))
    base = evidence["upstream_identity"]["commit"]
    if not re.fullmatch("[a-f0-9]{40}", base):
        raise ValueError("invalid upstream base")
    git("merge-base", "--is-ancestor", base, upstream)
    inputs = {"adapter": adapter, "upstream": upstream}
    sequence = 1
    if previous:
        old = json.loads(git("show", previous + ":.shinki/nightly.json"))
        if old == inputs:
            return previous
        git("merge-base", "--is-ancestor", old["upstream"], upstream)
        sequence += json.loads(git("show", previous + ":" + path))["release_sequence"]
    resolved = {}
    try:
        tree = git("merge-tree", "--write-tree", "--name-only", "--no-messages",
                   "--merge-base=" + base, adapter, upstream)
    except subprocess.CalledProcessError as error:
        tree, *conflicts = error.output.decode().splitlines()
        if error.returncode != 1 or not conflicts or set(conflicts) - {"Cargo.lock", PSD_COLOR}:
            sys.stderr.buffer.write(error.output)
            raise
        if PSD_COLOR in conflicts:
            resolved[PSD_COLOR] = merge_psd_color(base, adapter, upstream)
        if "Cargo.lock" in conflicts:
            resolved["Cargo.lock"] = merge_zip_features(base, adapter, upstream, tree)
    git("read-tree", tree)
    # Never import upstream workflow definitions into the organization fork.
    git("restore", "--source=" + adapter, "--staged", "--", ".github")
    # The generated nightly has its own three-target inventory. Do not
    # inherit the signed release plan or its stable-only AVG32 target.
    git("update-index", "--force-remove", "--", ".shinki/native-release.json",
        ".shinki/web-target.json", ".shinki/web-runtime.json")

    def put(name, content, mode="100644"):
        blob = git("hash-object", "-w", "--stdin", data=content.encode())
        git("update-index", "--add", "--cacheinfo", mode + "," + blob + "," + name)

    for name, content in resolved.items():
        mode = git("ls-tree", adapter, "--", name).split()[0]
        put(name, content, mode)

    evidence.update(adapter_branch="nightly", release_sequence=sequence)
    evidence["upstream_identity"]["commit"] = upstream
    put(path, json.dumps(evidence, indent=2) + "\n")
    put(".shinki/nightly.json", json.dumps(inputs, indent=2) + "\n")
    root = "crates/crysirror-shinkiemu/"
    # Manager uses the cdylib stem as its installation slot on every target.
    manifest = root + "Cargo.toml"
    package = git("show", tree + ":" + manifest)
    library = 'name = "shinki_emu_crysirror"'
    if package.count(library) != 1:
        raise ValueError("review the CrySirror library name before replay")
    put(manifest, package.replace(library, 'name = "shinki_emu_crysirror_nightly"') + "\n")
    for name in [root + "src/lib.rs", root + "build.rs", ".shinki/runtime.json"]:
        src = git("show", tree + ":" + name)
        if name.endswith("build.rs"):
            src = src.replace('new("CrySirror",', 'new("crysirror-nightly",').replace("licenses/CrySirror/", "licenses/crysirror-nightly/")
        else:
            src = src.replace('"crysirror-', '"crysirror-nightly-')
            if name.endswith(".json"):
                src = src.replace('"CrySirror"', '"CrySirror Nightly"')
            else:
                src = src.replace('b"CrySirror"', 'b"crysirror-nightly"').replace('unwrap(), "CrySirror");', 'unwrap(), "crysirror-nightly");')
                labels = "                PACKAGE_ID,\n" * 3
                if src.count(labels) != 1:
                    raise ValueError("review the package descriptor before replay")
                src = src.replace(labels, """                PACKAGE_ID,
                abi::Bytes::from_static(b"CrySirror Nightly"),
                abi::Bytes::from_static(b"CrySirror"),
""")
        if "crysirror-nightly" not in src:
            raise ValueError(f"missing nightly identity in {name}")
        put(name, src + "\n")
    parents = ["-p", previous] if previous else []
    return git("commit-tree", git("write-tree"), *parents, "-p", upstream, "-p", adapter,
               "-m", f"CrySirror nightly {sequence} from {upstream[:12]} and {adapter[:12]}")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        os.environ["GIT_INDEX_FILE"] = str(Path(tmp).resolve() / "index")
        print(replay(*sys.argv[1:]))
