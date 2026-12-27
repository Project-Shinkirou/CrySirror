# SPDX-License-Identifier: MPL-2.0
"""Build the CrySirror library for the CoreKit package producer."""

import argparse
import json
import os
import subprocess
import sys
from pathlib import Path


# Native host tests are fixture-only. Cross rows must link the actual cdylib;
# a cross-compiled test binary cannot run on the build host.
DESKTOP = {
    "x86_64-pc-windows-msvc": "Windows",
    "x86_64-unknown-linux-gnu": "Linux",
    "x86_64-apple-darwin": "Darwin",
    "aarch64-apple-darwin": "Darwin",
}
ANDROID = ("aarch64-linux-android", "x86_64-linux-android")
IOS = {
    "aarch64-apple-ios": "iphoneos",
    "aarch64-apple-ios-sim": "iphonesimulator",
    "x86_64-apple-ios": "iphonesimulator",
}
OHOS = {
    "aarch64-unknown-linux-ohos": "aarch64-linux-ohos",
    "x86_64-unknown-linux-ohos": "x86_64-linux-ohos",
}
LINUX_DEPS = ("build-essential", "clang", "pkg-config", "libasound2-dev", "libx11-dev")
LINUX_JDK = "openjdk-17-jdk-headless"
NDK_VERSION = "30.0.16248370"


def configure_host_java(host: str, target: str) -> None:
    # Ruffle's ASC looks up `java` on PATH, while sdkmanager prefers JAVA_HOME.
    hosted = os.environ.get("GITHUB_ACTIONS") == "true"
    home = os.environ.get("JAVA_HOME")
    if hosted and host == "Linux":
        packages = (*LINUX_DEPS, LINUX_JDK) if target in DESKTOP else (LINUX_JDK,)
        subprocess.run(["sudo", "apt-get", "update"], check=True)
        subprocess.run(["sudo", "apt-get", "install", "-y", "--no-install-recommends", *packages], check=True)
        home = "/usr/lib/jvm/java-17-openjdk-amd64"
    elif hosted:
        arch = os.environ["RUNNER_ARCH"]
        home = os.environ.get(f"JAVA_HOME_17_{arch.lower()}") or os.environ.get(f"JAVA_HOME_17_{arch}")
        if not home:
            raise RuntimeError(f"The {host} {arch} runner must provide a Java 17 JDK")
    elif host == "Darwin" and not home:
        located = subprocess.run(["/usr/libexec/java_home", "-F", "-v", "17"],
                                 capture_output=True, text=True, check=False)
        if located.returncode == 0:
            home = located.stdout.strip()

    java = "java"
    if home:
        bin_dir = Path(home) / "bin"
        java = str(bin_dir / ("java.exe" if host == "Windows" else "java"))
        os.environ["JAVA_HOME"] = home
        os.environ["PATH"] = str(bin_dir) + os.pathsep + os.environ["PATH"]
    try:
        subprocess.run([java, "-version"], check=True)
    except (OSError, subprocess.CalledProcessError) as error:
        raise RuntimeError("Install a host Java 17 JDK and set JAVA_HOME for Ruffle and Android SDK tools") from error


def configure_android(target: str) -> None:
    configured = os.environ.get("ANDROID_NDK_HOME")
    sdk = os.environ.get("ANDROID_HOME") or os.environ.get("ANDROID_SDK_ROOT")
    hosted = os.environ.get("GITHUB_ACTIONS") == "true"
    if hosted and sdk:
        # Hosted runners also export their default NDK, which is not our pin.
        ndk = Path(sdk) / "ndk" / NDK_VERSION
        if not (ndk / "source.properties").is_file():
            subprocess.run(["sdkmanager", f"--sdk_root={sdk}", f"ndk;{NDK_VERSION}"], check=True)
    elif configured:
        ndk = Path(configured)
    elif sdk:
        ndk = Path(sdk) / "ndk" / NDK_VERSION
    else:
        raise RuntimeError("Set ANDROID_NDK_HOME or ANDROID_HOME for the pinned Android NDK")
    if hosted:
        subprocess.run(["cargo", "install", "cargo-ndk", "-j", "1", "--locked", "--version", "4.1.2"], check=True)
    properties = (ndk / "source.properties").read_text(encoding="utf-8")
    revision = next((value.strip() for key, _, value in
                     (line.partition("=") for line in properties.splitlines())
                     if key.strip() == "Pkg.Revision"), None)
    if revision != NDK_VERSION:
        raise RuntimeError(f"Use Android NDK {NDK_VERSION}, found {ndk}")
    ndk = ndk.resolve()
    export_env("ANDROID_NDK_HOME", str(ndk))
    os.environ["CARGO_NDK_HOME"] = str(ndk)
    # Import the toolchain without going through cargo-ndk's output filtering.
    settings = json.loads(subprocess.check_output(
        ["cargo", "ndk-env", "--target", target, "-P", "28", "--link-libcxx-shared", "--json"],
    ))
    os.environ.update(settings)
    os.environ["_CARGO_NDK_LINK_CLANG"] = settings["CLANG_PATH"]
    os.environ["_CARGO_NDK_LINK_TARGET"] = f"--target={target}28"


def configure_ohos(target: str, out: Path) -> None:
    if not (configured := os.environ.get("OHOS_SDK_NATIVE")):
        raise RuntimeError("Set OHOS_SDK_NATIVE to the DevEco native SDK directory")
    sdk = Path(configured).resolve()
    sysroot = sdk / "sysroot"
    bin_dir = sdk / "llvm/bin"
    ext = ".exe" if os.name == "nt" else ""
    clang, clangxx, ar, lld = (
        bin_dir / f"{name}{ext}" for name in ("clang", "clang++", "llvm-ar", "ld.lld")
    )
    if not sysroot.is_dir() or not all(tool.is_file() for tool in (clang, clangxx, ar, lld)):
        raise RuntimeError("OHOS_SDK_NATIVE must contain the LLVM tools and target sysroot")
    rsp = out.resolve() / "clang-target.rsp"
    if any(char.isspace() for char in rsp.as_posix()):
        raise RuntimeError("Use a space-free --out path for OHOS compiler flags")
    rsp.write_text(f'--target={OHOS[target]}\n"--sysroot={sysroot.as_posix()}"\n', encoding="utf-8", newline="\n")
    key = target.replace("-", "_")
    os.environ.update({
        f"CARGO_TARGET_{key.upper()}_LINKER": str(clang),
        f"CC_{key}": str(clang),
        f"CXX_{key}": str(clangxx),
        f"AR_{key}": str(ar),
        f"CFLAGS_{key}": f"@{rsp.as_posix()}",
        f"CXXFLAGS_{key}": f"@{rsp.as_posix()}",
        f"CXXSTDLIB_{key}": "c++_shared",
        f"BINDGEN_EXTRA_CLANG_ARGS_{key}": f'--target={OHOS[target]} --sysroot="{sysroot.as_posix()}"',
    })
    export_env("OHOS_SDK_NATIVE", str(sdk))
    # Dependency cdylibs need the same target and sysroot as the final core.
    # Apply Rust flags to every target crate; --target keeps them off host tools.
    encoded = os.environ.get("CARGO_ENCODED_RUSTFLAGS")
    if encoded is None:
        flags = os.environ.get("RUSTFLAGS", "").split()
    else:
        flags = encoded.split("\x1f") if encoded else []
    flags.extend(["-C", f"link-arg=@{rsp.as_posix()}", "-C", f"link-arg=--ld-path={lld.as_posix()}"])
    os.environ["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(flags)


def export_env(key: str, value: str) -> None:
    os.environ[key] = value
    if github_env := os.environ.get("GITHUB_ENV"):
        with Path(github_env).open("a", encoding="utf-8") as environment:
            environment.write(f"{key}={value}\n")

def configure_msvc_redist() -> None:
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
    export_env("VCToolsRedistDir", str(redist))


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", required=True, choices=[*DESKTOP, *ANDROID, *IOS, *OHOS])
    parser.add_argument("--mode", required=True, choices=["standalone", "signed-input"])
    parser.add_argument("--out", required=True, type=Path)
    args = parser.parse_args()

    target = args.target
    if args.mode != ("signed-input" if target in IOS or target in OHOS else "standalone"):
        parser.error(f"{target} does not support {args.mode}")

    host = {"win32": "Windows", "linux": "Linux", "darwin": "Darwin"}[sys.platform]
    expected = DESKTOP.get(target, "Darwin" if target in IOS else host)
    if host != expected:
        parser.error(f"{target} requires a {expected} host")
    jobs = "1"
    if os.environ.get("GITHUB_ACTIONS") == "true":
        # Keep both the desktop tests and cdylib build within the hosted
        # deadline, reserving time for CoreKit's target/license closure.
        desktop_pc = target in {"x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu"}
        # Avoid single-unit LLVM memory spikes on Unity mobile builds.
        if desktop_pc or target.endswith(("-apple-darwin", "-apple-ios")) or target in ANDROID or target in OHOS:
            os.environ["CARGO_PROFILE_RELEASE_LTO"] = "off"
            os.environ["CARGO_PROFILE_RELEASE_CODEGEN_UNITS"] = "16"
        if desktop_pc:
            os.environ["CARGO_PROFILE_RELEASE_OPT_LEVEL"] = "1"
            jobs = "2"
    configure_host_java(host, target)
    args.out.mkdir(parents=True, exist_ok=True)
    common = ["-j", jobs, "--locked", "--release", "--lib", "-p", "crysirror-shinkiemu"]
    if target in ANDROID:
        configure_android(target)
        build = ["cargo", "rustc", *common, "--target", target,
                 "--message-format=json-render-diagnostics", "--", "-l", "dylib=c++_shared"]
    elif target in OHOS:
        configure_ohos(target, args.out)
        build = ["cargo", "build", *common, "--target", target, "--message-format=json-render-diagnostics"]
    else:
        build = ["cargo", "build", *common, "--target", target, "--message-format=json-render-diagnostics"]
        if host == "Windows":
            configure_msvc_redist()
        elif host == "Darwin":
            if target in IOS:
                # Cargo also builds macOS host tools, including dependencies
                # that compile C. Let rustc and cc pick the SDK per target.
                os.environ.pop("SDKROOT", None)
                os.environ["IPHONEOS_DEPLOYMENT_TARGET"] = "16.0"
            else:
                os.environ["SDKROOT"] = subprocess.check_output(
                    ["xcrun", "--sdk", "macosx", "--show-sdk-path"], text=True,
                ).strip()
                os.environ["MACOSX_DEPLOYMENT_TARGET"] = "13.0"

    if os.environ.get("GITHUB_ACTIONS") == "true":
        subprocess.run(["rustup", "target", "add", target], check=True)
    root = Path(__file__).resolve().parents[1]
    if target in DESKTOP:
        version = subprocess.check_output(["rustc", "-vV"], cwd=root, text=True)
        if f"host: {target}" in version.splitlines():
            subprocess.run(["cargo", "test", *common, "--target", target], cwd=root, check=True)
    with (args.out / "cargo.jsonl").open("wb") as messages:
        subprocess.run(build, cwd=root, stdout=messages, check=True)


if __name__ == "__main__":
    main()
