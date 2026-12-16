"""Replay the Shinki delta on the exact upstream tree, without checking it out."""
import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path


def git(*args, data=None):
    return subprocess.check_output(["git", *args], input=data).decode().strip()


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
    try:
        tree = git("merge-tree", "--write-tree", "--merge-base=" + base, adapter, upstream)
    except subprocess.CalledProcessError as error:
        sys.stderr.buffer.write(error.output)
        raise
    git("read-tree", tree)
    # Never import upstream workflow definitions into the organization fork.
    git("restore", "--source=" + adapter, "--staged", "--", ".github")
    def put(name, content):
        blob = git("hash-object", "-w", "--stdin", data=content.encode())
        git("update-index", "--add", "--cacheinfo", "100644," + blob + "," + name)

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
