# SPDX-License-Identifier: MPL-2.0
"""Build the CrySirror library for the CoreKit package producer."""

import argparse
import subprocess
from pathlib import Path


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", required=True, choices=["x86_64-pc-windows-msvc"])
    parser.add_argument("--mode", required=True, choices=["standalone"])
    parser.add_argument("--out", required=True, type=Path)
    args = parser.parse_args()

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
