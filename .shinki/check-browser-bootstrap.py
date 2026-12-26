"""Cross-check browser clock binding against the reviewed native bootstrap."""

from pathlib import Path
import argparse
import hashlib
import json
import re

ROOT = Path(__file__).resolve().parents[1]
# The function is byte-identical in upstream 2692d046 and adapter c915c27.
DIGEST = "d897c47b6815fbbfa843947f82023edce2af5e2b1d3c9f0c9ff9606cc6411a96"


def verify(path):
    code = (ROOT / "crates/crysirror-launch/src/core.rs").read_text("utf8")
    start = code.index("pub fn bootstrap_interruptible(")
    native = code[start : code.index("\n}\n", start) + 4]
    if hashlib.sha256(native.encode()).hexdigest() != DIGEST:
        raise ValueError("review the changed upstream bootstrap")
    worker = path.read_text("utf8")
    expected = native.replace(
        "pub fn bootstrap_interruptible(", "pub async fn bootstrap_browser("
    )
    expected = expected.replace("std::time::Instant::now()", "web_time::Instant::now()")
    expected = expected.replace(
        "std::thread::sleep(std::time::Duration::from_millis(1));",
        "gloo_timers::future::TimeoutFuture::new(1).await;",
    )
    expected = expected.replace(
        "let result = (|| -> Result<bool> {", "let result: Result<bool> = async {"
    )
    expected = expected.replace(
        "})();\n            let release", "}.await;\n            let release"
    )
    if (
        worker != expected
        or worker.count(".await;") != 2
        or "started.elapsed().as_secs() < 120" not in worker
    ):
        raise ValueError(
            "browser bootstrap differs beyond reviewed clock and timer bindings"
        )
    for name in ["vfs.rs", "storage.rs"]:
        text = (ROOT / "crates/crysirror-runtime/src" / name).read_text("utf8")
        if not re.search(r"pub const MAX_PROVIDER_MOUNTS: usize = 256;", text):
            raise ValueError("unexpected mount budget")
    print(
        "Verified upstream bootstrap",
        DIGEST,
        "with 1 ms Worker timer and 120 s deadline",
    )


def from_log(path):
    dirs = set()
    for line in path.read_text("utf8").splitlines():
        row = json.loads(line)
        if (
            row.get("reason") == "build-script-executed"
            and "crysirror-launch" in row["package_id"]
        ):
            dirs.add(Path(row["out_dir"]) / "browser_bootstrap.rs")
    (generated,) = dirs
    return generated


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("path", type=Path)
    args = parser.parse_args()
    verify(from_log(args.path) if args.path.suffix == ".jsonl" else args.path)
