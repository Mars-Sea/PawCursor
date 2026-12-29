#!/usr/bin/env python3
"""Run bounded, sequential desktop scenarios. See README.md for limitations."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import tempfile

from monitor import monitor, sampler

DURATIONS = dict(desktop=20, intro=6, live=60, idle=70, move=30, fast=30,
                 click=25, drag=25, scroll=25, steps=45, nest=35, hidden=25, toy=35, play=25,
                 cycle=600)


def run(lib, directory, binary, scenario, duration, pet="black", size=100, interval=1.):
    prefix = directory / scenario
    command = None
    env = os.environ.copy()
    trace = prefix.with_suffix(".frames")
    if scenario != "desktop":
        if trace.exists():
            raise FileExistsError(trace)
        env.update(PAW_TRACE=str(trace), PAW_SCENARIO=scenario)
        command = [str(binary.resolve()), "--follow", "--seconds", str(duration),
                   "--cat", pet, "--size", str(size)]
    print(f"{scenario} ({duration}s)", flush=True)
    monitor(lib, prefix.with_suffix(".csv"), duration, interval, command=command, env=env)
    if command and not trace.exists():
        raise RuntimeError("trace not created. Build with --features perf")


def hardware():
    info = {}
    for key in ("hw.model", "machdep.cpu.brand_string", "hw.logicalcpu", "hw.memsize"):
        result = subprocess.run(["/usr/sbin/sysctl", "-n", key], text=True, capture_output=True)
        if not result.returncode:
            info[key] = result.stdout.strip()
    return info


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/release/cat-cursor"))
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--pet", default="black")
    parser.add_argument("--size", default=100, type=int)
    parser.add_argument("--seconds", type=float, help="override run length for each scenario")
    parser.add_argument("--interval", type=float, default=1.)
    parser.add_argument("scenarios", nargs="+", choices=list(DURATIONS) + ["suite"])
    opts = parser.parse_args()
    cases = opts.scenarios
    if cases == ["suite"]:
        cases = [s for s in DURATIONS if s != "cycle"]
    if "suite" in cases or len(set(cases)) < len(cases):
        parser.error("use suite alone or list distinct scenarios")
    for case in cases:
        duration = DURATIONS[case] if opts.seconds is None else opts.seconds
        if not (0.1 <= opts.interval <= duration/2 < float("inf")):
            parser.error("need at least two sample intervals, each >= 0.1 seconds")
    digest = None
    if cases != ["desktop"]:
        if not opts.binary.is_file() or not os.access(opts.binary, os.X_OK):
            parser.error("need an executable built with --features perf")
        digest = hashlib.sha256(opts.binary.read_bytes()).hexdigest()
    with tempfile.TemporaryDirectory() as tmp:
        lib = sampler(tmp)
        opts.out.mkdir(parents=True)
        (opts.out / "run.json").write_text(json.dumps(dict(
            args=vars(opts), macos=platform.mac_ver()[0], machine=platform.machine(),
            hardware=hardware(), sha256=digest), default=str, indent=2))
        for case in cases:
            run(lib, opts.out, opts.binary, case, opts.seconds or DURATIONS[case],
                opts.pet, opts.size, opts.interval)


if __name__ == "__main__":
    main()
