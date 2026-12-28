"""Build with the Wayland fixes until they land in the pinned Smithay revision."""

import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


def patched_smithay():
    args = ["cargo", "metadata", "--format-version=1", "--filter-platform", "host-tuple",
            "--frozen" if "--frozen" in sys.argv else "--locked"]
    metadata = json.loads(subprocess.check_output(args))
    smithay, = (p for p in metadata["packages"] if p["name"] == "smithay")
    root = Path(__file__).resolve().with_name("patches")
    patches = [root / "smithay-xwm.patch", root / "smithay-selection.patch", root / "smithay-subsurface.patch"]
    digest = hashlib.sha256(smithay["source"].encode() + b"".join(p.read_bytes() for p in patches)).hexdigest()
    target = Path(metadata["target_directory"])
    dest = target / f"smithay-{digest[:16]}"
    if not dest.exists():
        target.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=target) as tmp:
            source = Path(smithay["manifest_path"]).parent
            copy = shutil.copytree(source, Path(tmp) / "smithay", ignore=shutil.ignore_patterns(".git"))
            subprocess.run(["git", "apply", *patches], cwd=copy, check=True)
            if not dest.exists():
                copy.rename(dest)
    return str(dest)


if __name__ == "__main__":
    paths = json.dumps([patched_smithay()])
    os.environ["AXIAL_PATCHED_SMITHAY"] = "1"
    os.execvp("cargo", ["cargo", *sys.argv[1:2], "--config", f"paths={paths}", *sys.argv[2:]])
