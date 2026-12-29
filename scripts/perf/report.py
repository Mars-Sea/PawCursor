#!/usr/bin/env python3
"""Summarize a run directory, raw CSV or a pair of runs with the same cases."""
import argparse
from collections import Counter
import csv
import json
import math
from pathlib import Path
import statistics
import sys

MIB = 2**20


def quantile(values, q):
    return sorted(values)[math.ceil(len(values)*q)-1] if values else None


def read(path):
    with path.open(newline="") as stream:
        for row in csv.DictReader(stream):
            if None in row or None in row.values() or (path.suffix == ".frames" and "" in row.values()):
                raise ValueError(f"incomplete {path}, wait for the run to finish")
            yield {k: v if k == "state" else (float(v) if v else None)
                   for k, v in row.items()}


def rates(rows, key, divisor=1):
    total = duration = 0.
    per_interval = []
    for a, b in zip(rows, rows[1:]):
        dt = b["s"]-a["s"]
        if a[key] is None or b[key] is None or dt <= 0 or b[key] < a[key]:
            continue
        delta = (b[key]-a[key])/divisor
        total += delta
        duration += dt
        per_interval.append(delta/dt)
    return (total/duration if duration else None), per_interval


def frames(path, start, stop):
    # Keep quantile inputs, not a dictionary per event-loop turn in long runs.
    duration = stop-start
    counts = Counter()
    phases = Counter()
    states = Counter()
    presents, distance = [], []
    steps = path.stem.split("-")[-1] == "steps"
    delays = {"poll": {}, "position": {}, "present": {}}
    hz = None
    for r in read(path):
        if r["s"] < start:
            continue
        if r["s"] >= stop:
            break
        hz = r["hz"]
        states[r["state"]] += 1
        if r["cat_s"]:
            presents.append(r["cat_s"])
            distance.append(r["distance"])
        for key in ("moves", "cat", "bed", "toy", "dot", "miss", "pointer_changed", "held", "scroll"):
            counts[key] += r[key]
        for key in r:
            if key.endswith("_ns"):
                phases[key[:-3]] += r[key]
        if steps:
            i = math.floor(r["s"]/1.37)
            event = i*1.37
            if i > 0 and event >= start:
                for name, field in (("poll", "s"), ("position", "moved_s"), ("present", "cat_s")):
                    if r[field]:
                        delays[name].setdefault(i, (r[field]-event)*1000)
    if not states:
        return {}
    gaps = [(b-a)*1000 for a, b in zip(presents, presents[1:])]
    result = dict(tick_hz=sum(states.values())/duration, display_hz=hz, states=dict(states),
                  gap50=quantile(gaps, .50), gap95=quantile(gaps, .95),
                  gap99=quantile(gaps, .99), worst_ms=max(gaps, default=None),
                  over50=sum(g > 50 for g in gaps), over100=sum(g > 100 for g in gaps),
                  first_present_s=presents[0] if presents else None,
                  frames=len(presents), dist50=quantile(distance, .5), dist95=quantile(distance, .95),
                  dist99=quantile(distance, .99))
    result.update({k+"_hz": n/duration for k, n in counts.items()})
    result.update({k+"_ms_s": ns/duration/1e6 for k, ns in phases.items()})
    if steps:
        for name, events in delays.items():
            result[name+"_count"] = len(events)
            for q in (50, 95, 99):
                result[f"{name}{q}_ms"] = quantile(events.values(), q/100)
    return result


def summarize(path, start=0., stop=math.inf):
    # Sample deadlines jitter slightly, so choose the nearest observed endpoints.
    raw = list(read(path))
    if len(raw) < 2:
        raise ValueError(f"insufficient samples in {path}")
    lo = min(range(len(raw)), key=lambda i: abs(raw[i]["s"]-start))
    hi = min(range(len(raw)), key=lambda i: abs(raw[i]["s"]-stop)) if math.isfinite(stop) else len(raw)-1
    if hi <= lo:
        raise ValueError(f"empty interval in {path}")
    rows = raw[lo:hi+1]
    elapsed = rows[-1]["s"]-rows[0]["s"]
    result = dict(seconds=elapsed, intervals=len(rows)-1, start=rows[0]["s"], end=rows[-1]["s"],
                  probe_ms=statistics.mean(r["probe_ms"] for r in rows))
    modes = [r["screen_hz"] for r in rows if r.get("screen_hz")]
    if modes:
        result.update(screen_min=min(modes), screen_max=max(modes))
    if "screen_awake" in rows[0]:
        result["inactive_samples"] = sum(r["screen_awake"] == 0 for r in rows)
    overlays = [r["screen_overlay"] for r in rows if r.get("screen_overlay") is not None]
    if overlays:
        result["overlay_samples"] = sum(v > 0 for v in overlays)
    for prefix in ("ws_", ""):
        if prefix == "" and not rows[0]["pid"]:
            continue
        cpu, samples = rates(rows, prefix+"cpu_ns", 1e7)
        gpu, gs = rates(rows, prefix+"gpu_ns", 1e6)
        rss = [r[prefix+"rss"]/MIB for r in rows if r[prefix+"rss"]]
        result.update({prefix+k: v for k, v in dict(
            cpu=cpu, p95=quantile(samples, .95), peak=max(samples, default=None),
            gpu_ms_s=gpu, gpu_samples=len(gs), rss=statistics.mean(rss) if rss else None,
            rss_peak=max(rss, default=None), rss_change=rss[-1]-rss[0] if rss else None).items()})
    if rows[0]["pid"]:
        fp = [r["footprint"]/MIB for r in rows]
        result.update(fp=statistics.mean(fp), fp_peak=max(fp), fp_change=fp[-1]-fp[0],
                      lifetime_peak=max(r["peak_footprint"] for r in rows)/MIB)
        threads = [r["threads"] for r in rows if r.get("threads")]
        if threads:
            result.update(threads=statistics.mean(threads), threads_peak=max(threads))
        for name, key, scale in [("wake_s", "wakeups", 1), ("idle_wake_s", "idle_wakeups", 1),
                                 ("mW", "energy_nj", 1e6), ("switch_s", "switches", 1),
                                 ("minstr_s", "instructions", 1e6), ("mcycles_s", "cycles", 1e6)]:
            result[name] = rates(rows, key, scale)[0]
            if key in ("energy_nj", "cycles", "instructions") and not any(r[key] for r in rows):
                result[name] = None
    trace = path.with_suffix(".frames")
    if trace.exists():
        result.update(frames(trace, rows[0]["s"], rows[-1]["s"]))
    return result


def collect(path, start, stop):
    paths = sorted(path.glob("*.csv")) if path.is_dir() else [path]
    if not paths:
        raise ValueError(f"no CSV in {path}")
    return {p.stem: summarize(p, start, stop) for p in paths}


def difference(first, second):
    return {k: b - first[k] for k, b in second.items()
            if isinstance(b, (int, float)) and isinstance(first.get(k), (int, float))}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("run", type=Path)
    parser.add_argument("other", type=Path, nargs="?")
    parser.add_argument("--start", type=float, default=0., help="first second, rounded to nearest sample")
    parser.add_argument("--stop", type=float, default=math.inf)
    parser.add_argument("--json", action="store_true")
    parser.add_argument("--delta", action="store_true", help="also show B minus A for matching cases")
    parser.add_argument("--keys", default="cpu,p95,peak,fp,rss,gpu_ms_s,wake_s,mW,tick_hz,moves_hz,cat_hz,gap50,gap95,gap99,ws_cpu,ws_gpu_ms_s")
    args = parser.parse_args()
    if not (0 <= args.start < args.stop):
        parser.error("require 0 <= start < stop")
    if args.delta and not args.other:
        parser.error("--delta requires two runs")
    try:
        results = [collect(p, args.start, args.stop) for p in (args.run, args.other) if p]
    except (OSError, ValueError) as error:
        parser.error(str(error))
    for run in results:
        for case, r in run.items():
            if r.get("screen_min") != r.get("screen_max"):
                print(f"warning: {case} changed screen mode during the run", file=sys.stderr)
            if r.get("inactive_samples"):
                print(f"warning: {case} main display was asleep or inactive", file=sys.stderr)
            if r.get("overlay_samples"):
                print(f"warning: {case} a full-screen overlay may have covered the pet", file=sys.stderr)
    if args.delta:
        a, b = results
        if args.run.is_file() and args.other.is_file() and a.keys() != b.keys():
            name = f"{args.run.stem} vs {args.other.stem}"
            a[name] = a.pop(args.run.stem)
            b[name] = b.pop(args.other.stem)
        common = sorted(a.keys() & b.keys())
        if not common:
            parser.error("--delta needs matching scenario filenames")
        for case in common:
            hz_a, hz_b = (r.get("screen_min") or r.get("display_hz") for r in (a[case], b[case]))
            if hz_a and hz_b and hz_a != hz_b:
                print(f"warning: {case} used different refresh rates ({hz_a} vs {hz_b} Hz)", file=sys.stderr)
        results.append({case: difference(a[case], b[case]) for case in common})
    if args.json:
        print(json.dumps(results, indent=2))
        return
    keys = [k.strip() for k in args.keys.split(",")]
    print("case/run", *keys, sep="\t")
    for case in sorted(set().union(*results)):
        for index, run in enumerate(results):
            if case not in run:
                continue
            def cell(key):
                value = run[case].get(key)
                if isinstance(value, dict):
                    return json.dumps(value, separators=(",", ":"))
                return "-" if value is None else f"{value:.2f}"
            print(case+"/"+("A", "B", "B-A")[index], *map(cell, keys), sep="\t")


if __name__ == "__main__":
    main()
