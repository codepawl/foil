"""Build an offline Blender extension for this host's OS and architecture."""
import os
from pathlib import Path
import platform
import shlex
import subprocess
import sys
from tempfile import TemporaryDirectory
import tomllib
from zipfile import ZIP_DEFLATED, ZipFile

ROOT = Path(__file__).resolve().parent
EXTENSION = ROOT / "extension"
TARGET = ROOT / "target"


def host_platform():
    system = {"darwin": "macos", "win32": "windows", "linux": "linux"}[sys.platform]
    machine = platform.machine().lower()
    architecture = {"amd64": "x64", "x86_64": "x64", "aarch64": "arm64"}.get(machine, machine)
    return f"{system}-{architecture}"


def archive_path():
    with (EXTENSION / "blender_manifest.toml").open("rb") as source:
        version = tomllib.load(source)["version"]
    return TARGET / f"foil-{version}-{host_platform()}.zip"


def build_wheel(directory):
    environment = dict(os.environ, CARGO_TARGET_DIR=str(TARGET))
    # Keep local usernames and build directories out of panic messages and debug paths.
    flags = environment.get("CARGO_ENCODED_RUSTFLAGS", "").split("\x1f")
    if flags == [""]:
        flags = shlex.split(environment.get("RUSTFLAGS", ""), posix=sys.platform != "win32")
    for path, label in ((ROOT.parent, "foil"), (Path.home(), "home")):
        flags.append(f"--remap-path-prefix={path}={label}")
    environment["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(flags)
    subprocess.run(
        ["maturin", "build", "--release", "--locked", "--out", directory],
        cwd=ROOT, env=environment, check=True,
    )
    wheel, = Path(directory).glob("codepawl_foil_native-*-abi3-*.whl")
    return wheel


def add_sources(archive):
    core = ROOT.parent / "crates" / "foil-core"
    sources = [ROOT / "Cargo.lock", ROOT / "Cargo.toml", core / "Cargo.toml"]
    for folder in (ROOT / "src", core / "src", core / "benches"):
        sources.extend(sorted(folder.rglob("*.rs")))
    for path in sources:
        archive.write(path, "source/" + path.relative_to(ROOT.parent).as_posix())


def build():
    manifest = (EXTENSION / "blender_manifest.toml").read_text(encoding="utf-8")
    with TemporaryDirectory() as directory:
        wheel = build_wheel(directory)
        version = tomllib.loads(manifest)["version"]
        if wheel.name.split("-")[1] != version:
            raise ValueError("Match the native wheel version to blender_manifest.toml")
        manifest += f'\nplatforms = ["{host_platform()}"]\nwheels = ["./wheels/{wheel.name}"]\n'
        with ZipFile(archive_path(), "w", ZIP_DEFLATED) as archive:
            archive.writestr("blender_manifest.toml", manifest)
            for module in sorted(EXTENSION.glob("*.py")):
                archive.write(module, module.name)
            archive.write(EXTENSION / "COPYING", "COPYING")
            archive.write(ROOT.parent / "LICENSE", "source/LICENSE")
            archive.write(ROOT / "THIRD_PARTY.txt", "THIRD_PARTY.txt")
            archive.write(wheel, "wheels/" + wheel.name)
            add_sources(archive)
    print(archive_path())


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    build()
