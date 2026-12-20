"""Validate and install the ZIP in an isolated Blender profile."""
import argparse
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

from build import ROOT, archive_path


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--blender", default="blender")
    parser.add_argument("--zip", type=Path, default=archive_path())
    options = parser.parse_args()
    archive = options.zip.resolve(strict=True)
    with TemporaryDirectory() as directory:
        profile = dict(os.environ, BLENDER_USER_RESOURCES=directory)
        for key in ("CONFIG", "EXTENSIONS", "SCRIPTS", "DATAFILES"):
            profile["BLENDER_USER_" + key] = str(Path(directory, key.lower()))
        blender = [options.blender, "-b", "--factory-startup", "-t", "6"]
        subprocess.run(
            [*blender, "--command", "extension", "validate", str(archive)],
            env=profile,
            check=True,
        )
        subprocess.run(
            [*blender, "--python-exit-code", "1", "-P", str(ROOT / "check_extension.py"),
             "--", str(archive), directory],
            env=profile,
            check=True,
        )


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    main()
