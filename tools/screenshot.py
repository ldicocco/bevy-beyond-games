#!/usr/bin/env python3
"""Run a windowed course example, capture a screenshot at a given frame, then exit.

The example is built with the `screenshots` cargo feature, which turns on
Bevy's CI-testing harness (`bevy_dev_tools::ci_testing`). The harness reads a
RON file named by the `CI_TESTING_CONFIG` environment variable; we generate one
that takes a named screenshot at `--frame` and sends `AppExit` shortly after.
No code in the example itself needs to change.

Usage (from anywhere; `--volume` may be left out inside a volume's directory):
    tools/screenshot.py --volume 1 ch19_oscilloscope
    tools/screenshot.py --volume 1 ch19_oscilloscope --frame 240 --out /tmp/x.png
    tools/screenshot.py --volume 1 --package twin-app --bin twin-app --name ch27_twin_app
    tools/screenshot.py --volume 3 --workspace twin --package twin2-viz-extras twin2_view

Honours CARGO_TARGET_DIR like any cargo invocation.
"""

from __future__ import annotations

import argparse
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

import volumes


def main() -> int:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("example", nargs="?", help="example name (in the volume's examples package)")
    volumes.add_argument(p, help="the volume whose workspace has the program (default: the one around the current directory)")
    p.add_argument("--package", "-p", help="workspace package that owns the binary/example")
    p.add_argument("--workspace", help="the workspace's folder in the volume's code/, if not code/ itself (`twin`, `preview`)")
    p.add_argument("--bin", help="binary name (instead of an example)")
    p.add_argument("--name", help="output base name (default: example or bin name)")
    p.add_argument("--frame", type=int, default=120, help="frame at which to take the screenshot")
    p.add_argument("--out", help="output PNG path (default: volume-N/book/images/screens/<name>.png)")
    p.add_argument("--timeout", type=int, default=180, help="seconds before the run is killed")
    p.add_argument("--max-size", type=int, default=1600, help="downscale so the longest side is at most this")
    p.add_argument("--realtime", action="store_true",
                   help="do not force a fixed frame time (by default each frame advances time by 1/60 s)")
    argv = sys.argv[1:]
    extra: list[str] = []
    if "--" in argv:  # everything after `--` goes to the program
        i = argv.index("--")
        argv, extra = argv[:i], argv[i + 1:]
    a = p.parse_args(argv)

    if not a.example and not a.bin:
        p.error("give an example name or --bin")
    vol = volumes.get(a.volume) if a.volume else volumes.containing(Path.cwd())
    if vol is None:
        p.error("give --volume, or run from inside a volume's directory")
    name = a.name or a.example or a.bin
    out = Path(a.out) if a.out else vol.screens / f"{name}.png"
    out = out if out.is_absolute() else (Path.cwd() / out)
    out.parent.mkdir(parents=True, exist_ok=True)

    target = ["--example", a.example] if a.example else ["--bin", a.bin]
    pkg = ["-p", a.package] if a.package else []
    manifest = vol.code / a.workspace / "Cargo.toml" if a.workspace else vol.manifest
    cargo = ["cargo", "run", "--manifest-path", str(manifest), *pkg, "--features", "screenshots", *target]

    with tempfile.TemporaryDirectory(prefix="bevy-shot-") as tmp:
        tmpdir = Path(tmp)
        setup = "" if a.realtime else "setup: (fixed_frame_time: Some(0.0166667)), "
        exit_frame = a.frame + 30
        (tmpdir / "ci.ron").write_text(
            f'({setup}events: [({a.frame}, NamedScreenshot("capture")), ({exit_frame}, AppExit)])\n'
        )
        env = dict(os.environ, CI_TESTING_CONFIG=str(tmpdir / "ci.ron"))
        # Build first, without a time limit (compiling can be slow); the timeout
        # below only applies to running the program.
        build = ["cargo", "build"] + cargo[2:]
        if subprocess.run(build, cwd=tmpdir).returncode != 0:
            print("error: build failed", file=sys.stderr)
            return 5
        cmd = cargo + (["--", *extra] if extra else [])
        print("+", " ".join(cmd), file=sys.stderr)
        try:
            proc = subprocess.run(cmd, cwd=tmpdir, env=env, timeout=a.timeout)
        except subprocess.TimeoutExpired:
            print(f"error: timed out after {a.timeout}s (did the app exit on AppExit?)", file=sys.stderr)
            return 2
        shot = tmpdir / "screenshot-capture.png"
        if not shot.exists():
            print(f"error: no screenshot produced (exit code {proc.returncode})", file=sys.stderr)
            return 3
        shutil.copyfile(shot, out)
    # Downscale with macOS `sips` when available (Retina screenshots are huge).
    if shutil.which("sips"):
        subprocess.run(["sips", "-Z", str(a.max_size), str(out)], stdout=subprocess.DEVNULL, check=False)
    print(out)
    return 0 if proc.returncode == 0 else 4


if __name__ == "__main__":
    sys.exit(main())
