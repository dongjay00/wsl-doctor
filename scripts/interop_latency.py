#!/usr/bin/env python3
"""Measure Windows interop call latency from WSL (read-only).

Runs the same Windows commands wsl-doctor's probe uses, in the same mixed
order, and reports how many exceeded the probe's timeouts. Use it when the
real-system test suite fails only with `timeout` reasons: if this also shows
stalls, the failure is an interop episode in the environment, not the code.

Usage: python3 -I scripts/interop_latency.py [runs]   (default 140)
"""

import statistics
import subprocess
import sys
import time

# The same commands as probe (crates/probe/src/{windows,vhdx}.rs); a probe
# test checks that they stay the same.
LXSS_QUERY = r"[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-ChildItem HKCU:\Software\Microsoft\Windows\CurrentVersion\Lxss | ForEach-Object { $p = Get-ItemProperty $_.PSPath; [pscustomobject]@{Name=$p.DistributionName; Base=$p.BasePath} } | ConvertTo-Json -Compress"

# (command, probe timeout in seconds)
SEQUENCE = [
    (["cmd.exe", "/d", "/v:on", "/c", "echo !USERPROFILE!"], 2),
    (["wslpath", "-u", r"C:\Users"], 2),
    (["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", LXSS_QUERY], 3),
    (["wslpath", "-u", r"C:\Windows"], 2),
]
HARD_LIMIT = 10  # seconds; never wait longer than this for one call


def main() -> int:
    runs = int(sys.argv[1]) if len(sys.argv) > 1 else 140
    by_program: dict[str, list[float]] = {}
    over = []
    for i in range(runs):
        cmd, limit = SEQUENCE[i % len(SEQUENCE)]
        started = time.monotonic()
        try:
            subprocess.run(cmd, capture_output=True, timeout=HARD_LIMIT, check=False)
        except subprocess.TimeoutExpired:
            pass
        elapsed = time.monotonic() - started
        by_program.setdefault(cmd[0], []).append(elapsed)
        if elapsed > limit:
            over.append((i, cmd[0], elapsed, limit))

    for program, times in by_program.items():
        ms = sorted(t * 1000 for t in times)
        print(
            f"{program:15} n={len(ms):3}  median={statistics.median(ms):7.0f}ms"
            f"  max={ms[-1]:7.0f}ms"
        )
    for i, program, elapsed, limit in over:
        print(f"  run {i}: {program} took {elapsed:.2f}s (probe timeout {limit}s)")
    print(f"runs={runs} over_probe_timeout={len(over)}")
    return 1 if over else 0


if __name__ == "__main__":
    sys.exit(main())
