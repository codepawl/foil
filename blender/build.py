"""Build an offline Blender extension for this host's OS and architecture."""
import os
from pathlib import Path
import platform
import shlex
import subprocess
import sys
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


def build():
    environment = dict(os.environ, PYO3_NO_PYTHON="1", CARGO_TARGET_DIR=str(TARGET))
    # Keep local usernames and build directories out of panic messages and debug paths.
    flags = environment.get("CARGO_ENCODED_RUSTFLAGS", "").split("\x1f")
    if flags == [""]:
        flags = shlex.split(environment.get("RUSTFLAGS", ""), posix=sys.platform != "win32")
    for path, label in ((ROOT.parent, "foil"), (Path.home(), "home")):
        flags.append(f"--remap-path-prefix={path}={label}")
    if sys.platform == "darwin":
        flags.extend(["-C", "link-arg=-undefined", "-C", "link-arg=dynamic_lookup"])
    environment["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(flags)
    subprocess.run(["cargo", "build", "--locked", "--release"], cwd=ROOT, env=environment, check=True)
    library = {
        "win32": "foil_native.dll",
        "darwin": "libfoil_native.dylib",
        "linux": "libfoil_native.so",
    }[sys.platform]
    module = "foil_native.pyd" if sys.platform == "win32" else "foil_native.so"
    manifest = (EXTENSION / "blender_manifest.toml").read_text(encoding="utf-8")
    with ZipFile(archive_path(), "w", ZIP_DEFLATED) as archive:
        archive.writestr("blender_manifest.toml", manifest + f'\nplatforms = ["{host_platform()}"]\n')
        archive.write(EXTENSION / "__init__.py", "__init__.py")
        archive.write(ROOT.parent / "LICENSE", "LICENSE")
        archive.write(ROOT / "THIRD_PARTY.txt", "THIRD_PARTY.txt")
        archive.write(TARGET / "release" / library, module)
    print(archive_path())


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    build()
