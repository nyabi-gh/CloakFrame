"""Write the CycloneDX build inventory beside a release package. Requires Python 3.11+."""

import json
import re
import subprocess
import sys
import tomllib
from pathlib import Path
from urllib.parse import quote

ROOT = Path(__file__).resolve().parents[2]
TARGETS = {
    "windows-x64": "x86_64-pc-windows-msvc",
    "linux-x86_64": "x86_64-unknown-linux-gnu",
    "macos-arm64": "aarch64-apple-darwin",
}


def read(path):
    with (ROOT / path).open("rb") as stream:
        return tomllib.load(stream)


def hashes(digest):
    if not re.fullmatch("[0-9a-f]{64}", digest):
        raise ValueError("invalid SHA-256")
    return [{"alg": "SHA-256", "content": digest}]


def crates(target):
    # Cargo.lock also contains tests and dependencies exclusive to other platforms.
    tree = subprocess.check_output(
        ["cargo", "tree", "--locked", "--offline", "-p", "cloakframe-app",
         "--features", "require-simd", "--target", target, "--edges", "normal,build",
         "--prefix", "none", "--color", "never", "--format", "{p}|{l}"],
        cwd=ROOT, encoding="utf-8",
    )
    locked = {(p["name"], p["version"]): p for p in read("Cargo.lock")["package"]}
    packages = {}
    for line in tree.splitlines():
        package, license_name = line.removesuffix(" (*)").split("|")
        name, version, *_ = package.split()
        key = name, version.removeprefix("v")
        entry = locked[key]
        component = {"type": "library", "name": name, "version": key[1]}
        if license_name:
            component["licenses"] = [{"license": {"name": license_name}}]
        if "source" in entry:
            if entry["source"] != "registry+https://github.com/rust-lang/crates.io-index":
                raise ValueError(f"unknown registry for {name}")
            component["purl"] = f"pkg:cargo/{name}@{quote(key[1])}"
            component["hashes"] = hashes(entry["checksum"])
        packages[key] = component
    return packages


def native_components(platform):
    # Sparkle is pinned for a future macOS package, but the preview zip omits it.
    runtime = "windows-ml" if platform == "windows-x64" else "onnxruntime"
    expected = {runtime, "ffmpeg", "libjpeg-turbo", "libwebp", "noto-sans-kr",
                "noto-sans-kr-medium", "noto-sans-jp", "noto-sans-jp-medium"}
    for item in read("manifests/native.toml")["artifact"]:
        if item["platform"] not in (platform, "all") or item["use"] not in ("build", "bundle"):
            continue
        name = item["id"]
        if name == "sparkle":
            continue
        expected.remove(name)
        # The digest identifies the upstream archive, not an extracted DLL or subset font.
        yield {
            "type": "file" if name.startswith("noto-") else "library",
            "name": name,
            "version": item["version"],
            "licenses": [{"license": {"name": item["license"]}}],
            "externalReferences": [{
                "type": "distribution", "url": item["url"], "hashes": hashes(item["sha256"]),
            }],
        }
    if expected:
        raise ValueError(f"missing native components for {platform}: {sorted(expected)}")


def main(platform, output):
    version = read("Cargo.toml")["workspace"]["package"]["version"]
    target = TARGETS[platform]
    packages = crates(target)
    app = packages.pop(("cloakframe-app", version))
    app.update(type="application", properties=[{"name": "cloakframe:target", "value": target}])
    document = {
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "version": 1,
        "metadata": {"component": app},
        "components": [packages[key] for key in sorted(packages)] + list(native_components(platform)),
    }
    path = Path(output) / f"CloakFrame-{version}-{platform}.cdx.json"
    path.write_text(json.dumps(document, indent=2) + "\n", encoding="utf-8", newline="\n")
    print(path)


if __name__ == "__main__":
    main(*sys.argv[1:])
