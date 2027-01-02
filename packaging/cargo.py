"""Apply local Wayland patches to private copies of the locked dependencies."""

import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile


def build_id(root):
    if "AXIAL_BUILD_ID" in os.environ:
        value = os.environ["AXIAL_BUILD_ID"]
        if not re.fullmatch(r"[A-Za-z0-9._+-]+", value):
            raise SystemExit("AXIAL_BUILD_ID must be a non-empty build identifier (letters, digits, . _ + -)")
        return value
    # Only inspect this checkout. A release archive may be nested in another repository.
    if (root / ".git").exists():
        return subprocess.check_output(
            ["git", "describe", "--always", "--exclude=*", "--abbrev=12", "--dirty"],
            cwd=root, text=True,
        ).strip()
    return None


def patched(metadata, name, *fixes):
    package, = (p for p in metadata["packages"] if p["name"] == name)
    root = Path(__file__).resolve().with_name("patches")
    patches = [root / f"{name}-{fix}.patch" for fix in fixes]
    digest = hashlib.sha256(package["id"].encode() + b"".join(p.read_bytes() for p in patches)).hexdigest()
    target = Path(metadata["target_directory"])
    dest = target / f"{name}-{digest[:16]}"
    if not dest.exists():
        target.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=target) as tmp:
            source = Path(package["manifest_path"]).parent
            copy = shutil.copytree(source, Path(tmp) / name, ignore=shutil.ignore_patterns(".git"))
            subprocess.run(["git", "apply", *patches], cwd=copy, check=True)
            if not dest.exists():
                copy.rename(dest)
    return str(dest)


if __name__ == "__main__":
    args = ["cargo", "metadata", "--format-version=1", "--filter-platform", "host-tuple",
            "--frozen" if "--frozen" in sys.argv else "--locked"]
    metadata = json.loads(subprocess.check_output(args))
    paths = json.dumps([
        patched(metadata, "smithay", "xwm", "selection", "subsurface", "cursor", "compositor"),
        patched(metadata, "wayland-backend", "counts", "removal"),
    ])
    if rev := build_id(Path(metadata["workspace_root"])):
        os.environ["AXIAL_BUILD_ID"] = rev
    os.environ["AXIAL_PATCHED_SMITHAY"] = "1"
    os.execvp("cargo", ["cargo", *sys.argv[1:2], "--config", f"paths={paths}", *sys.argv[2:]])
