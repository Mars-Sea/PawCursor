#!/usr/bin/env python3
"""Sample a macOS process or a bounded Release run, without changing its code."""
import argparse
import csv
import ctypes as ct
import pathlib
import sys
import subprocess
import tempfile
import time

FIELDS = "cpu_ns footprint rss peak_footprint wakeups idle_wakeups energy_nj cycles instructions switches threads".split()


def sampler(directory):
    if sys.platform != "darwin":
        raise RuntimeError("this sampler needs macOS and the Xcode command line tools")
    path = pathlib.Path(directory, "metrics.dylib")
    subprocess.run(["xcrun", "clang", "-O2", "-dynamiclib", "-framework", "CoreFoundation",
                    "-framework", "IOKit", "-framework", "CoreGraphics",
                    str(pathlib.Path(__file__).with_name("metrics.c")),
                    "-o", str(path)], check=True)
    lib = ct.CDLL(str(path))
    lib.measure.argtypes = (ct.c_int, ct.POINTER(ct.c_uint64))
    lib.metal_time.argtypes = (ct.c_int, ct.c_int, ct.POINTER(ct.c_int64))
    lib.metal_time.restype = None
    lib.screen_hz.argtypes = ()
    lib.screen_hz.restype = ct.c_double
    lib.screen_awake.argtypes = ()
    lib.screen_awake.restype = ct.c_int
    lib.screen_overlay.argtypes = ()
    lib.screen_overlay.restype = ct.c_int
    lib.screen_hz()  # Initialize CoreGraphics before starting the measured process.
    return lib


def window_server(pid):
    # proc_pid_rusage may deny access to the system's WindowServer.
    line = subprocess.run(["/bin/ps", "-p", str(pid), "-o", "time=,rss="],
                          text=True, capture_output=True).stdout.split()
    if len(line) != 2:
        return None, None
    total = 0.
    for field in line[0].replace(",", ".").split(":"):
        total = total * 60 + float(field)
    return round(total * 1e9), int(line[1]) * 1024


def monitor(lib, out, seconds, interval=1., pid=None, command=None, env=None):
    ws = subprocess.run(["pgrep", "-x", "WindowServer"], text=True, capture_output=True).stdout.split()
    server = int(ws[0]) if len(ws) == 1 else 0
    data = (ct.c_uint64 * len(FIELDS))()
    gpu = (ct.c_int64 * 2)()
    with open(out, "x", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(["s", "pid", *FIELDS, "gpu_ns", "ws_gpu_ns", "ws_cpu_ns", "ws_rss",
                         "screen_hz", "screen_awake", "screen_overlay", "probe_ms"])
        start = time.monotonic()
        child = subprocess.Popen(command, env=env) if command else None
        if child:
            pid = child.pid
        try:
            index = 0
            while True:
                if child and child.poll() is not None:
                    break
                now = time.monotonic()
                if pid and lib.measure(pid, data):
                    if not index:
                        raise RuntimeError(f"cannot sample PID {pid}")
                    break
                lib.metal_time(pid or 0, server, gpu)
                ws_data = window_server(server) if server else (None, None)
                overlay = lib.screen_overlay()
                writer.writerow([round(now-start, 6), pid, *data,
                                 *(x if x >= 0 else None for x in gpu), *ws_data, lib.screen_hz() or None,
                                 lib.screen_awake(), overlay if overlay >= 0 else None,
                                 round((time.monotonic()-now)*1000, 3)])
                stream.flush()
                if now-start >= seconds:
                    break
                # Skip elapsed deadlines after suspend or a slow system call.
                index = max(index+1, int((time.monotonic()-start)/interval)+1)
                time.sleep(max(0, start + min(index*interval, seconds) - time.monotonic()))
        except BaseException:
            # Never signal a process attached with --pid.
            if child and child.poll() is None:
                child.terminate()
                child.wait(timeout=5)
            raise
        else:
            if child:
                try:
                    code = child.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    child.terminate()
                    child.wait(timeout=5)
                    raise
                if code:
                    raise subprocess.CalledProcessError(code, command)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    mode = p.add_mutually_exclusive_group(required=True)
    mode.add_argument("--pid", type=int)
    mode.add_argument("--desktop", action="store_true", help="WindowServer control only")
    mode.add_argument("--binary", help="run with --follow --seconds and optional trailing args")
    p.add_argument("--seconds", type=float, default=30)
    p.add_argument("--interval", type=float, default=1)
    p.add_argument("--out", required=True)
    p.add_argument("args", nargs=argparse.REMAINDER)
    opts = p.parse_args()
    if not (0.1 <= opts.interval <= opts.seconds < float("inf")):
        p.error("require 0.1 <= interval <= seconds < infinity")
    if opts.pid is not None and opts.pid <= 0:
        p.error("--pid must be positive")
    args = opts.args[1:] if opts.args[:1] == ["--"] else opts.args
    cmd = [opts.binary, *args, "--follow", "--seconds", str(opts.seconds)] if opts.binary else None
    with tempfile.TemporaryDirectory() as tmp:
        monitor(sampler(tmp), opts.out, opts.seconds, opts.interval, opts.pid, cmd)
