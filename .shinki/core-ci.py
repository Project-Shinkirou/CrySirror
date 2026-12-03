# SPDX-License-Identifier: MPL-2.0
"""Build the CrySirror library for the CoreKit package producer."""

import argparse
import os
import subprocess
from pathlib import Path


def configure_msvc_redist() -> Path:
    configured = os.environ.get("VCToolsRedistDir")
    if configured:
        redist = Path(configured)
    else:
        vswhere = Path(os.environ["ProgramFiles(x86)"]) / "Microsoft Visual Studio/Installer/vswhere.exe"
        installation = subprocess.check_output(
            [vswhere, "-latest", "-products", "*", "-requires",
             "Microsoft.VisualStudio.Component.VC.Tools.x86.x64", "-property", "installationPath"],
            text=True,
            encoding="utf-8",
        ).strip()
        if not installation:
            raise RuntimeError("The Visual Studio C++ toolset is required to package CrySirror")
        vc = Path(installation) / "VC"
        version = (vc / "Auxiliary/Build/Microsoft.VCRedistVersion.default.txt").read_text(
            encoding="utf-8-sig"
        ).strip()
        redist = vc / "Redist/MSVC" / version
    if not any((redist / "x64").glob("Microsoft.VC*.CRT/msvcp140.dll")):
        raise RuntimeError("The x64 Visual C++ redistributable is required to package CrySirror")
    os.environ["VCToolsRedistDir"] = str(redist)
    if github_env := os.environ.get("GITHUB_ENV"):
        with Path(github_env).open("a", encoding="utf-8") as environment:
            environment.write(f"VCToolsRedistDir={redist}\n")
    return redist


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", required=True, choices=["x86_64-pc-windows-msvc"])
    parser.add_argument("--mode", required=True, choices=["standalone"])
    parser.add_argument("--out", required=True, type=Path)
    args = parser.parse_args()

    configure_msvc_redist()
    root = Path(__file__).resolve().parents[1]
    args.out.mkdir(parents=True, exist_ok=True)
    common = ["--locked", "--release", "--lib", "--target", args.target, "-p", "crysirror-shinkiemu"]
    subprocess.run(["cargo", "test", *common], cwd=root, check=True)
    with (args.out / "cargo.jsonl").open("wb") as messages:
        subprocess.run(
            ["cargo", "build", *common, "--message-format=json"],
            cwd=root,
            stdout=messages,
            check=True,
        )


if __name__ == "__main__":
    main()
