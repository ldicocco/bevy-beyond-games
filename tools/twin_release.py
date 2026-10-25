#!/usr/bin/env python3
"""Export the tagged release of Volume 2's twin that Volume 3's twin pieces build on.

Volume 3's twin pieces (`volume-3/code/twin/`, a Cargo workspace of their own) never
build against Volume 2's working tree: they depend on a tagged release of the
`twin2-*` crates, `volume-2-twin-<version>` (plan, decision 30). The workspace names
the release it uses in its manifest,

    [workspace.metadata.twin2]
    release = "volume-2-twin-0.1.0"

and its path dependencies point into a directory of that name next to the manifest.
This tool fills that directory with the tag's `volume-2/code/`, through `git archive`,
and leaves a stamp with the tag's commit, so that a second run does nothing and
`--check` can tell a stale export from a current one. The directory is not committed
(`.gitignore`); delete it to export again.

Usage:
    tools/twin_release.py            # export the release if it is missing
    tools/twin_release.py --check    # exit 1 unless the export matches its tag
"""

from __future__ import annotations

import argparse
import io
import subprocess
import sys
import tarfile
import tomllib
from pathlib import Path

import volumes

STAMP = ".twin-release"


def workspace() -> Path:
    """Volume 3's workspace of twin pieces."""
    return volumes.get(3).code / "twin"


def release_name(ws: Path) -> str:
    manifest = tomllib.loads((ws / "Cargo.toml").read_text())
    try:
        return manifest["workspace"]["metadata"]["twin2"]["release"]
    except KeyError:
        raise SystemExit(f"{ws / 'Cargo.toml'}: no [workspace.metadata.twin2] release")


def tag_commit(tag: str) -> str:
    res = subprocess.run(["git", "rev-parse", "--verify", "--quiet", f"{tag}^{{commit}}"],
                         capture_output=True, text=True, cwd=volumes.ROOT)
    if res.returncode != 0:
        raise SystemExit(
            f"the tag {tag} is not in this repository: fetch it with "
            f"`git fetch origin tag {tag}`")
    return res.stdout.strip()


def export_dir(ws: Path) -> Path:
    return ws / release_name(ws)


def is_current(ws: Path) -> bool:
    stamp = export_dir(ws) / STAMP
    tag = release_name(ws)
    return stamp.exists() and stamp.read_text().strip() == tag_commit(tag)


def export(ws: Path) -> Path:
    """Exports the release named in the manifest, unless it is already there."""
    tag = release_name(ws)
    out = export_dir(ws)
    commit = tag_commit(tag)
    if is_current(ws):
        return out
    if out.exists():
        raise SystemExit(f"{out} exists but is not {tag} ({commit[:8]}): delete it and run again")
    prefix = "volume-2/code/"
    archive = subprocess.run(["git", "archive", "--format=tar", commit, prefix],
                             capture_output=True, cwd=volumes.ROOT, check=True).stdout
    with tarfile.open(fileobj=io.BytesIO(archive)) as tar:
        members = []
        for member in tar.getmembers():
            if not member.name.startswith(prefix) or member.name == prefix.rstrip("/"):
                continue
            member.name = member.name[len(prefix):]
            members.append(member)
        out.mkdir(parents=True)
        tar.extractall(out, members=members, filter="data")
    (out / STAMP).write_text(commit + "\n")
    print(f"exported {tag} ({commit[:8]}) to {out.relative_to(volumes.ROOT)}")
    return out


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--check", action="store_true", help="only check that the export matches its tag")
    a = ap.parse_args()
    ws = workspace()
    if a.check:
        ok = is_current(ws)
        print(f"{export_dir(ws).relative_to(volumes.ROOT)}: {'current' if ok else 'missing or stale'}")
        return 0 if ok else 1
    export(ws)
    return 0


if __name__ == "__main__":
    sys.exit(main())
