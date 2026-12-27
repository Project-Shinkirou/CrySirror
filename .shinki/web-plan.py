"""Validate the independently staged Web target against the release inventory."""

import json
import re
from pathlib import Path
import subprocess
import tomllib

ROOT = Path(__file__).resolve().parents[1]


def directory():
    text = (
        (ROOT / "crates/crysirror-shinkiemu-web/src/lib.rs")
        .read_text("utf8")
        .split("implementations!(", 1)[1]
        .split(");", 1)[0]
    )
    rows = re.findall(r'\((\d+),\s*"([^"]+)",\s*"([^"]+)"\)', text)
    if not rows or any(int(n) != idx for idx, (n, _, _) in enumerate(rows)):
        raise ValueError("missing implementation or invalid directory index")
    return [dict(plugin_id=plugin, family_id=family) for _, plugin, family in rows]


EXPECTED = directory()
TARGET = "wasm32-unknown-unknown"


def record(name):
    return json.loads((ROOT / ".shinki" / name).read_text(encoding="utf8"))


def main():
    plan = record("native-release.json")
    browser = record("web-target.json")
    native = record("runtime.json")
    subset = record("web-runtime.json")
    descriptor = json.loads((ROOT / browser["descriptor"]).read_text(encoding="utf8"))
    attribution = record("attribution.json")
    version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf8"))[
        "workspace"
    ]["package"]["version"]
    if plan["tag"] != f"{version}-shinki-{attribution['release_sequence']}":
        raise ValueError("tag does not match attribution")
    if (
        browser["target"] != TARGET
        or descriptor["target"] != TARGET
        or descriptor["plugin_id"] != plan["plugin_id"]
        or descriptor["crate"] != "crysirror-shinkiemu-web"
        or descriptor.get("requiresSharedMemory") is not True
        or descriptor.get("fileCommit") != 1
        or descriptor["implementations"] != EXPECTED
        or subset != dict(native, implementations=EXPECTED)
        or not all(item in native["implementations"] for item in EXPECTED)
        or len(native["implementations"]) != 30
        or any(
            item["family_id"] in {"amanatsu", "cm3d2", "com3d2", "naughty-dog"}
            for item in native["implementations"]
        )
        or len(set(plan["targets"])) != 9
        or len(plan["targets"]) != 9
        or TARGET not in plan["targets"]
    ):
        raise ValueError(
            "expected the Worker subset, eight native targets and 30 native VN entries"
        )
    graph = subprocess.check_output(
        [
            "cargo",
            "+stable",
            "tree",
            "--locked",
            "--target",
            TARGET,
            "-p",
            descriptor["crate"],
            "--edges",
            "normal,build",
            "--prefix",
            "none",
            "--format",
            "{p} features={f}",
        ],
        cwd=ROOT,
        text=True,
        encoding="utf8",
    )
    entries = {line.split()[0] for line in graph.splitlines() if line}
    forbidden = entries.intersection(
        {
            "crysirror-amanatsu",
            "crysirror-cm3d2",
            "crysirror-naughty-dog",
            "crysirror-rgss",
            "crysirror-rpg2k",
            "crysirror-rmmv",
            "crysirror-wolf",
            "crysirror-srpgstudio",
            # The Unity player and CLR are not registered in this Worker.
            "crysirror-clr",
            "crysirror-script-js",
            "crysirror-library",
            "ruffle_core",
            "crysirror-nscripter",
            "cpal",
        }
    )
    for line in graph.splitlines():
        if line.startswith(("crysirror-unity ", "crysirror-dotnet ", "crysirror-il2cpp ")):
            features = line.split(" features=", 1)[1].split(" ", 1)[0].split(",")
            if set(features).intersection({"player", "managed-runtime", "runtime"}):
                raise ValueError(f"unexpected managed runtime dependency: {line}")
    bindings = {
        line.split()[1]
        for line in graph.splitlines()
        if line.startswith("wasm-bindgen ")
    }
    missing = {
        f"crysirror-{row['family_id'].replace('n-system', 'nsystem')}"
        for row in EXPECTED
    } - entries
    if missing:
        raise ValueError(f"missing engine dependencies: {missing}")
    if forbidden or "crysirror-avg32" not in entries or bindings != {"v0.2.129"}:
        raise ValueError(
            f"unexpected Worker dependencies {forbidden} or bindings {bindings}"
        )
    print(f"{plan['tag']} {TARGET}: Worker and {len(entries)} distinct package names")


if __name__ == "__main__":
    main()
