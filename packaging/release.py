"""Prepare the same Arch package from a local checkout or a GitHub release."""

import hashlib
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tomllib
from pathlib import Path

from cargo import build_id

WORKSPACE = tomllib.loads(Path("Cargo.toml").read_text())["workspace"]


def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()


def number(version):
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
        raise SystemExit(f"Expected a stable major.minor.patch version, got {version}")
    return tuple(map(int, version.split(".")))


def release_version():
    version = WORKSPACE["package"]["version"]
    current = number(version)
    releases = subprocess.check_output(
        ["gh", "api", "--paginate", f"repos/{os.environ['GITHUB_REPOSITORY']}/releases?per_page=100",
         "--jq", ".[].tag_name"], text=True
    )
    if f"v{version}" in releases.splitlines():
        return None

    for tag in git("tag", "--list", "v*").splitlines():
        if tag == f"v{version}" and git("rev-parse", f"{tag}^{{commit}}") != git("rev-parse", "HEAD"):
            raise SystemExit(f"{tag} already points to a different commit")
        if re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", tag) and number(tag[1:]) > current:
            raise SystemExit(f"Cannot release v{version} after {tag}")
    return version


def stage(version, out, *, local=False):
    out.mkdir(parents=True, exist_ok=True)
    archive = out / f"axial-{version}.tar.gz"
    inputs = ["Cargo.toml", "Cargo.lock", "LICENSE", "src",
              "packaging/cargo.py", "packaging/patches",
              *WORKSPACE["members"], "session", "images", "third_party", "THIRD_PARTY.md",
              "config.yaml", "rd.yaml", "wmc.yaml", "examples"]
    if local:
        # Include local edits without requiring a Git checkout or a published tag.
        with tarfile.open(archive, "w:gz") as tar:
            for path in inputs:
                tar.add(path, arcname=f"axial/{path}")
        source = archive.name
    else:
        git("archive", "--prefix=axial/", "-o", archive, "HEAD", "--", *inputs)
        source = "$url/releases/download/v$pkgver/axial-$pkgver.tar.gz"

    vcs = Path("packaging/aur/axial-git")
    for filename in ("LICENSE", "axial-session", "axial.desktop", "axial.install"):
        shutil.copy(vcs / filename, out)

    # Keep the dependency list and build functions identical across both packages.
    recipe = (vcs / "PKGBUILD").read_text()
    header = recipe[:recipe.index("pkgname=")]
    metadata = recipe[recipe.index("pkgdesc="):recipe.index("provides=")]
    functions = recipe[recipe.index("prepare()"):]
    # makepkg builds the extracted sources without Git metadata.
    rev = build_id(Path.cwd()) if local else git("rev-parse", "--short=12", "HEAD")
    if rev:
        functions = f'export AXIAL_BUILD_ID="${{AXIAL_BUILD_ID:-{rev}}}"\n\n{functions}'
    sources = (archive, out / "axial-session", out / "axial.desktop")
    hashes = "\n            ".join(f"'{hashlib.sha256(p.read_bytes()).hexdigest()}'" for p in sources)
    (out / "PKGBUILD").write_text(
        f"{header}pkgname=axial\npkgver={version}\npkgrel=1\n{metadata}"
        f'source=("{source}" axial-session axial.desktop)\n'
        f"sha256sums=({hashes})\n\n{functions}"
    )


if __name__ == "__main__":
    if sys.argv[1:] == ["version"]:
        if version := release_version():
            print(f"version={version}")
    elif sys.argv[1:2] == ["local"]:
        version = WORKSPACE["package"]["version"]
        number(version)
        stage(version, Path(sys.argv[2]), local=True)
    else:
        stage(os.environ["VERSION"], Path(os.environ["RELEASE_DIR"]))
