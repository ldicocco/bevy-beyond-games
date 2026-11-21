#!/usr/bin/env python3
"""Verify every runnable program of the course, in every volume's Cargo workspace.

Each example (and each binary in volume-N/code/crates/*) carries a directive on one
of its first lines:

    // harness: headless [timeout=SECONDS] [args="..."]   must exit with code 0
    // harness: window [frame=N] [args="..."]             run unattended, screenshot at frame N
    // harness: build-only                                 only compiled

Usage:
    tools/run_examples.py                       # every volume
    tools/run_examples.py --volume 1            # one volume
    tools/run_examples.py --volume 1 --only ch05   # names starting with ch05
    tools/run_examples.py --screens             # also refresh volume-N/book/images/screens/*.png
    tools/run_examples.py --tests               # also run `cargo test` for the crates and examples

Honours CARGO_TARGET_DIR. Windowed programs briefly open a window.
"""

from __future__ import annotations

import argparse
import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import time
import tomllib
from dataclasses import dataclass, field
from pathlib import Path

import twin_release
import volumes
from volumes import Volume

HARNESS_RE = re.compile(r"^\s*//\s*harness:\s*(\S+)(.*)$")


@dataclass
class Program:
    volume: Volume
    name: str          # example or binary name
    package: str
    kind: str          # "example" | "bin"
    mode: str          # headless | window | build-only
    opts: dict = field(default_factory=dict)
    path: Path = Path()
    workspace: Path = Path()   # the Cargo workspace's folder

    @property
    def manifest(self) -> Path:
        return self.workspace / "Cargo.toml"


def parse_directive(path: Path) -> tuple[str, dict] | None:
    try:
        head = path.read_text().splitlines()[:5]
    except OSError:
        return None
    for line in head:
        m = HARNESS_RE.match(line)
        if m:
            opts = {}
            for tok in shlex.split(m.group(2)):
                if "=" in tok:
                    k, v = tok.split("=", 1)
                    opts[k] = v
            return m.group(1), opts
    return None


def package_name(crate_dir: Path) -> str:
    return tomllib.loads((crate_dir / "Cargo.toml").read_text())["package"]["name"]


def examples_package(vol: Volume) -> str | None:
    """The volume's package of single-file examples (`code/examples`), if it has one."""
    pkg = vol.code / "examples"
    return package_name(pkg) if (pkg / "Cargo.toml").exists() else None


def crates(workspace: Path) -> list[Path]:
    root = workspace / "crates"
    return [c for c in sorted(root.iterdir()) if (c / "Cargo.toml").exists()] if root.is_dir() else []


def prepare(workspace: Path) -> None:
    """Volume 3's twin workspace builds on an exported release of Volume 2's twin."""
    if workspace == twin_release.workspace():
        twin_release.export(workspace)


def discover(vol: Volume) -> list[Program]:
    progs: list[Program] = []
    examples_pkg = examples_package(vol)
    ex_dir = vol.code / "examples" / "examples"
    for p in sorted(ex_dir.iterdir()) if examples_pkg and ex_dir.is_dir() else []:
        src = p / "main.rs" if p.is_dir() else p
        if src.suffix != ".rs" or not src.exists():
            continue
        d = parse_directive(src)
        if d:
            progs.append(Program(vol, p.stem, examples_pkg, "example", d[0], d[1], src, vol.code))
    for workspace in vol.workspaces:
        progs += discover_crates(vol, workspace)
    return progs


def discover_crates(vol: Volume, workspace: Path) -> list[Program]:
    progs: list[Program] = []
    for crate in crates(workspace):
        pkg = package_name(crate)
        cands = []
        if (crate / "src" / "main.rs").exists():
            cands.append(("bin", pkg, crate / "src" / "main.rs"))
        for b in sorted((crate / "src" / "bin").glob("*.rs")) if (crate / "src" / "bin").exists() else []:
            cands.append(("bin", b.stem, b))
        for e in sorted((crate / "examples").glob("*.rs")) if (crate / "examples").exists() else []:
            cands.append(("example", e.stem, e))
        # A longer example is a folder with a main.rs, named after the folder.
        for e in sorted((crate / "examples").glob("*/main.rs")) if (crate / "examples").exists() else []:
            cands.append(("example", e.parent.name, e))
        for kind, name, src in cands:
            d = parse_directive(src)
            if d:
                progs.append(Program(vol, name, pkg, kind, d[0], d[1], src, workspace))
    return progs


def cargo_target(p: Program) -> list[str]:
    return ["-p", p.package, f"--{p.kind}", p.name]


def run_headless(p: Program) -> tuple[bool, str]:
    timeout = int(p.opts.get("timeout", 120))
    args = shlex.split(p.opts.get("args", ""))
    # Build first without a time limit; the timeout applies to running only.
    manifest, code = str(p.manifest), p.volume.code
    build = subprocess.run(["cargo", "build", "-q", "--manifest-path", manifest, *cargo_target(p)],
                           capture_output=True, text=True, cwd=code)
    if build.returncode != 0:
        return False, "build failed: " + build.stderr.strip()[-300:]
    cmd = ["cargo", "run", "-q", "--manifest-path", manifest, *cargo_target(p)]
    if args:
        cmd += ["--", *args]
    try:
        res = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout, cwd=code)
    except subprocess.TimeoutExpired:
        return False, f"timed out after {timeout}s"
    tail = (res.stdout + res.stderr).strip().splitlines()[-3:]
    return res.returncode == 0, f"exit {res.returncode}: " + " | ".join(tail)


def run_window(p: Program, screens: bool) -> tuple[bool, str]:
    frame = p.opts.get("frame", "120")
    out = p.volume.screens / f"{p.name}.png" if screens else Path(
        tempfile.mkdtemp(prefix="shot-")) / f"{p.name}.png"
    cmd = [sys.executable, str(volumes.TOOLS / "screenshot.py"), "--volume", str(p.volume.number),
           "--frame", frame, "--out", str(out)]
    if p.workspace != p.volume.code:
        cmd += ["--workspace", str(p.workspace.relative_to(p.volume.code))]
    if p.kind == "example" and p.package == examples_package(p.volume):
        cmd.append(p.name)
    elif p.kind == "example":
        cmd += ["--package", p.package, p.name]
    else:
        cmd += ["--package", p.package, "--bin", p.name, "--name", p.name]
    args = shlex.split(p.opts.get("args", ""))
    if args:
        cmd += ["--", *args]
    res = subprocess.run(cmd, capture_output=True, text=True, timeout=600)
    ok = res.returncode == 0 and out.exists()
    return ok, (str(out) if ok else (res.stdout + res.stderr).strip().splitlines()[-1:][0] if (res.stdout + res.stderr).strip() else f"exit {res.returncode}")


def build_only(p: Program, features: list[str] | None = None) -> tuple[bool, str]:
    cmd = ["cargo", "build", "-q", "--manifest-path", str(p.manifest), *cargo_target(p)]
    res = subprocess.run(cmd, capture_output=True, text=True)
    return res.returncode == 0, "built" if res.returncode == 0 else res.stderr.strip()[-300:]


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--only", help="only programs whose name starts with this prefix")
    ap.add_argument("--package", action="append", help="only programs of this package (repeatable)")
    ap.add_argument("--screens", action="store_true", help="refresh volume-N/book/images/screens/*.png")
    ap.add_argument("--tests", action="store_true", help="also run `cargo test` for the crates and the examples package (with --package, those only)")
    volumes.add_argument(ap, help="only this volume (default: every volume with a Cargo workspace)")
    a = ap.parse_args()

    vols = [v for v in volumes.select(a.volume) if v.has_code]
    progs = [p for v in vols for p in discover(v) if not a.only or p.name.startswith(a.only)]
    if a.package:
        progs = [p for p in progs if p.package in a.package]
    for workspace in {p.workspace for p in progs}:
        prepare(workspace)
    results = []
    for p in progs:
        t0 = time.time()
        if p.mode == "headless":
            ok, info = run_headless(p)
        elif p.mode == "window":
            ok, info = run_window(p, a.screens)
        else:
            ok, info = build_only(p)
        dt = time.time() - t0
        results.append((p, ok, info, dt))
        print(f"{'PASS' if ok else 'FAIL'}  {p.mode:<10} {p.volume.number}:{p.package}/{p.name:<32} {dt:6.1f}s  {info[:140]}", flush=True)

    if a.tests:
        for vol in vols:
            for workspace in vol.workspaces:
                prepare(workspace)
                # The examples package's tests live in its example files, which a
                # plain `cargo test` builds but does not run: `--examples` runs them.
                examples_pkg = examples_package(vol) if workspace == vol.code else None
                suites = [(examples_pkg, ["--examples"])] if examples_pkg else []
                suites += [(package_name(crate), []) for crate in crates(workspace)]
                for pkg, extra in suites:
                    if a.package and pkg not in a.package:
                        continue
                    t0 = time.time()
                    res = subprocess.run(["cargo", "test", "-q", "--manifest-path", str(workspace / "Cargo.toml"),
                                          "-p", pkg, *extra], capture_output=True, text=True)
                    ok = res.returncode == 0
                    summary = [ln for ln in (res.stdout + res.stderr).splitlines() if ln.startswith("test result")]
                    print(f"{'PASS' if ok else 'FAIL'}  tests      {vol.number}:{pkg:<41} {time.time() - t0:6.1f}s  {' / '.join(summary)[:140]}")
                    results.append((Program(vol, pkg, pkg, "test", "tests"), ok, "", 0))

    failed = [r for r in results if not r[1]]
    print(f"\n{len(results) - len(failed)} passed, {len(failed)} failed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
