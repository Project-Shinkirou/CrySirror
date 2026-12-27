#!/usr/bin/env python3
# SPDX-License-Identifier: MPL-2.0
"""Compare the same Windows IL2CPP startup with caching off, cold and warm."""
import argparse
import csv
import hashlib
import json
import math
import os
from pathlib import Path
import re
import statistics
import subprocess
import sys
import tempfile
import time


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def run(args, root, ordinal, mode, player, role):
    path = root / f"{ordinal}-{mode}"
    path.mkdir()
    capture = path / "last.png"
    timeline = path / "frames.csv"
    cmd = [str(player.resolve()), "play", str(args.game.resolve()), "--headless",
           "--no-audio", "--data-dir", str(path / "state"), "--frames", str(args.frames),
           "--capture", str(capture)]
    env = dict(os.environ, CRYSIRROR_IL2CPP_GUEST="1", CRYSIRROR_GUEST_CACHE_REPORT="1",
               CRYSIRROR_GUEST_CACHE="0" if mode == "off" else str(root / f"cache-{role}"),
               CRYSIRROR_UNITY_DRAW_REPORT=str(path / "draw.txt"),
               CRYSIRROR_HEADLESS_FRAME_CSV=str(timeline))
    start = time.monotonic()
    with (path / "run.log").open("wb") as log, subprocess.Popen(
            cmd, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT) as child:
        connected = None
        cache = None
        for line in child.stdout:
            log.write(line)
            if line.startswith(b"unity il2cpp-guest: connected"):
                connected = time.monotonic() - start
            if line.startswith(b"guest stencils:"):
                cache = dict(re.findall(r"(\w+)=(\w+)", line.decode()))
        # Per-process peak. RUSAGE_CHILDREN would carry the previous peak forward.
        _, status, usage = os.wait4(child.pid, 0)
        child.returncode = os.waitstatus_to_exitcode(status)
    elapsed = time.monotonic() - start
    if child.returncode or connected is None:
        raise RuntimeError(f"guest startup failed, see {path / 'run.log'}")
    if (cache is not None) != (mode != "off"):
        raise RuntimeError(f"unexpected cache state in {path}")
    if cache:
        if cache["flushed"] != "true" or int(cache["rejected"]):
            raise RuntimeError(f"failed writes or rejected stencils in {path}")
        if mode == "hot" and not int(cache["hits"]):
            raise RuntimeError(f"no cross-process reuse in {path}")
    with timeline.open() as stream:
        ordered = [int(row["work_us"]) / 1000 for row in csv.DictReader(stream)]
    frames = sorted(ordered)
    if len(frames) != args.frames:
        raise RuntimeError(f"got {len(frames)} frames in {path}")
    peak = usage.ru_maxrss * (1 if sys.platform == "darwin" else 1024)
    return dict(mode=mode, role=role, command=cmd, seconds=elapsed, connected_seconds=connected,
                first_frame_ms=ordered[0], worst_frame=ordered.index(frames[-1]), max_ms=frames[-1],
                stalls_250ms=[(i, ms) for i, ms in enumerate(ordered) if ms >= 250],
                cpu_user_seconds=usage.ru_utime, cpu_system_seconds=usage.ru_stime,
                median_ms=statistics.median(frames), p95_ms=frames[math.ceil(.95 * len(frames)) - 1],
                p99_ms=frames[math.ceil(.99 * len(frames)) - 1], peak_rss_bytes=peak,
                png=digest(capture), cache=cache)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("player", type=Path)
    parser.add_argument("game", type=Path)
    parser.add_argument("--baseline", type=Path,
                        help="prime each binary separately, then measure warm baseline, new, new, baseline")
    parser.add_argument("--output", default=Path("target"), type=Path)
    parser.add_argument("--frames", type=int, default=8)
    args = parser.parse_args()
    if args.frames < 1 or sys.platform not in ("darwin", "linux"):
        parser.error("requires macOS or Linux and a positive frame count")
    for key in ("CRYSIRROR_NO_JIT", "CRYSIRROR_IL2CPP_TRACE_CALLS", "CRYSIRROR_GUEST_JIT_MAP"):
        if key in os.environ:
            parser.error(f"unset {key} before measuring")
    args.output.mkdir(parents=True, exist_ok=True)
    root = Path(tempfile.mkdtemp(prefix="guest-cache-", dir=args.output.resolve()))
    print(root, flush=True)
    players = {"new": args.player}
    schedule = [("new", mode) for mode in ("off", "cold", "hot", "hot", "off")]
    if args.baseline:
        # Avoid sharing compiled output across binaries. Balance drift in machine
        # temperature by placing the baseline on both sides of the candidate.
        players["baseline"] = args.baseline
        schedule = [("baseline", "cold"), ("new", "cold"),
                    ("baseline", "hot"), ("new", "hot"), ("new", "hot"), ("baseline", "hot")]
    hashes = {role: digest(player) for role, player in players.items()}
    rows = []
    for i, (role, mode) in enumerate(schedule):
        player = players[role]
        if hashes[role] != digest(player):
            raise RuntimeError("binary changed between runs")
        row = run(args, root, i, mode, player, role)
        print(json.dumps(row), flush=True)
        rows.append(row)
        (root / "metrics.json").write_text(json.dumps(dict(
            binary=hashes["new"], binaries=hashes, runs=rows), indent=2))
    if len({row["png"] for row in rows}) != 1:
        raise RuntimeError("last frames differ, review the images before comparing performance")


if __name__ == "__main__":
    main()
