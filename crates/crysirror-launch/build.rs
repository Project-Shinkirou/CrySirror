// SPDX-License-Identifier: MPL-2.0
//! The native launcher stays untouched. Browser builds bind only its timer
//! and monotonic clock. Keep the cancellation, readiness and deadline tests
//! around the same await point. Refuse unreviewed changes to the source.
use sha2::{Digest, Sha256};
use std::{env, fs, path::PathBuf};

const DIGEST: &str = "d897c47b6815fbbfa843947f82023edce2af5e2b1d3c9f0c9ff9606cc6411a96";
const BINDINGS: [(&str, &str); 5] = [
    (
        "pub fn bootstrap_interruptible(",
        "pub async fn bootstrap_browser(",
    ),
    (
        "let started = std::time::Instant::now();",
        "let started = web_time::Instant::now();",
    ),
    (
        "let result = (|| -> Result<bool> {",
        "let result: Result<bool> = async {",
    ),
    (
        "std::thread::sleep(std::time::Duration::from_millis(1));",
        "gloo_timers::future::TimeoutFuture::new(1).await;",
    ),
    (
        "            })();\n            let release",
        "            }.await;\n            let release",
    ),
];

fn main() {
    println!("cargo:rerun-if-changed=src/core.rs");
    if env::var("TARGET").as_deref() != Ok("wasm32-unknown-unknown") {
        return;
    }
    let source = fs::read_to_string("src/core.rs")
        .unwrap()
        .replace("\r\n", "\n");
    let start = source.find("pub fn bootstrap_interruptible(").unwrap();
    let end = source[start..]
        .find("#[cfg(all(target_arch=\"wasm32\", target_os=\"unknown\"))]\ninclude!")
        .unwrap();
    let native = &source[start..start + end];
    assert_eq!(
        format!("{:x}", Sha256::digest(native.as_bytes())),
        DIGEST,
        "review the upstream bootstrap before updating the browser timer binding"
    );
    let mut worker = native.to_owned();
    for (from, to) in BINDINGS {
        assert_eq!(
            worker.matches(from).count(),
            1,
            "missing or ambiguous timer binding"
        );
        worker = worker.replacen(from, to, 1);
    }
    let mut restored = worker.clone();
    for (from, to) in BINDINGS.into_iter().rev() {
        assert_eq!(restored.matches(to).count(), 1);
        restored = restored.replacen(to, from, 1);
    }
    assert_eq!(restored, native, "Worker changed the bootstrap logic");
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("browser_bootstrap.rs"),
        worker,
    )
    .unwrap();
}
