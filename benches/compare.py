#!/usr/bin/env python3
"""
flojo-bench compare tool.

Measures round-trip latency for identical workloads across:
  - FlojoMCP (Rust, stdio)
  - FastMCP  (Python, stdio)
"""

import argparse
import glob
import json
import os
import statistics
import subprocess
import sys
import time
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

# ---------------------------------------------------------------------------
# MCP JSON-RPC over stdio
# ---------------------------------------------------------------------------

@dataclass
class MCPProcess:
    process: subprocess.Popen
    msg_id: int = 0

    def request(self, method: str, params: dict[str, Any] | None = None) -> Any:
        self.msg_id += 1
        req = {
            "jsonrpc": "2.0",
            "id": self.msg_id,
            "method": method,
            "params": params or {},
        }
        line = json.dumps(req, ensure_ascii=False) + "\n"
        t0 = time.perf_counter()
        self.process.stdin.write(line.encode("utf-8"))
        self.process.stdin.flush()
        resp = self.process.stdout.readline()
        elapsed = time.perf_counter() - t0
        if not resp:
            self.process.terminate()
            raise RuntimeError("MCP process closed stdout")
        data = json.loads(resp)
        if "error" in data:
            raise RuntimeError(f"MCP error: {data['error']}")
        return data.get("result"), elapsed

    def close(self):
        self.process.terminate()
        try:
            self.process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            self.process.kill()

    def notify(self, method: str, params: dict[str, Any] | None = None):
        """Send a JSON-RPC notification (no 'id' field)."""
        msg = {
            "jsonrpc": "2.0",
            "method": method,
            "params": params or {},
        }
        line = json.dumps(msg, ensure_ascii=False) + "\n"
        self.process.stdin.write(line.encode("utf-8"))
        self.process.stdin.flush()


def start_flojo(path: str) -> MCPProcess:
    return MCPProcess(
        subprocess.Popen(
            [path],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
        )
    )


def start_fastmcp(cli: str, script: str) -> MCPProcess:
    return MCPProcess(
        subprocess.Popen(
            [cli, "run", script],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
        )
    )


def handshake(proc: MCPProcess) -> float:
    result, dur = proc.request("initialize", {
        "protocolVersion": "2024-11-05",
        "capabilities": {},
        "clientInfo": {"name": "bench", "version": "1.0"},
    })
    proc.notify("notifications/initialized")
    return dur


# ---------------------------------------------------------------------------
# Benchmark helpers
# ---------------------------------------------------------------------------

@dataclass
class BenchSample:
    values: list[float] = field(default_factory=list)

    def add(self, v: float):
        self.values.append(v)

    @property
    def count(self) -> int:
        return len(self.values)

    @property
    def mean(self) -> float:
        return statistics.mean(self.values) if self.values else 0.0

    @property
    def stdev(self) -> float:
        return statistics.stdev(self.values) if len(self.values) > 1 else 0.0

    @property
    def p50(self) -> float:
        return statistics.median(self.values) if self.values else 0.0

    @property
    def p95(self) -> float:
        if not self.values:
            return 0.0
        s = sorted(self.values)
        return s[int(len(s) * 0.95)]

    @property
    def p99(self) -> float:
        if not self.values:
            return 0.0
        s = sorted(self.values)
        return s[int(len(s) * 0.99)]


def run_bench(
    proc: MCPProcess,
    method: str,
    params: dict[str, Any] | None,
    runs: int,
    warmup: int,
) -> BenchSample:
    sample = BenchSample()
    total = warmup + runs

    for i in range(total):
        _, elapsed = proc.request(method, params)
        if i >= warmup:
            sample.add(elapsed * 1000)  # convert to ms

    return sample


WIDTH = 80


def header(text: str):
    print(f"\n{'=' * WIDTH}")
    print(f"  {text}")
    print(f"{'=' * WIDTH}")


# ---------------------------------------------------------------------------
# Main
# ---------------------------------------------------------------------------

def main():
    parser = argparse.ArgumentParser(description="Compare FlojoMCP vs FastMCP")
    parser.add_argument(
        "--flojo-path",
        default=os.path.join(
            os.path.dirname(__file__),
            "..",
            "target",
            "release",
            "flojo-bench-server.exe",
        ),
    )
    parser.add_argument(
        "--fastmcp-path",
        default=None,
        help="Path to FastMCP CLI (auto-detected)",
    )
    parser.add_argument("--runs", type=int, default=200)
    parser.add_argument("--warmup", type=int, default=50)
    args = parser.parse_args()

    # Resolve paths
    flojo_path = os.path.abspath(args.flojo_path)
    fastmcp_cli = args.fastmcp_path
    if fastmcp_cli is None:
        candidates = list(glob.glob(
            os.path.join(
                os.environ.get("APPDATA", ""),
                "Python", "Python312", "Scripts", "fastmcp*.exe"
            )
        ))
        if candidates:
            fastmcp_cli = candidates[0]
        else:
            # Also try under Python Scripts dir
            scripts_dir = os.path.join(os.path.dirname(sys.executable), "Scripts")
            candidates = list(glob.glob(os.path.join(scripts_dir, "fastmcp*.exe")))
            if candidates:
                fastmcp_cli = candidates[0]
    if not fastmcp_cli or not os.path.exists(fastmcp_cli):
        print(f"  ERROR: FastMCP CLI not found. Install with: pip install fastmcp")
        sys.exit(1)

    fastmcp_script = os.path.join(os.path.dirname(__file__), "fastmcp_server.py")

    print(f"{'=' * WIDTH}")
    print(f"  FlojoMCP vs FastMCP — Benchmark Comparison")
    print(f"  Runs: {args.runs}  |  Warmup: {args.warmup}")
    print(f"  FlojoMCP:  {flojo_path}")
    print(f"  FastMCP:   {fastmcp_cli}")
    print(f"{'=' * WIDTH}")

    # Workload definitions
    workloads = [
        ("tool/add", "tools/call",
         {"name": "add", "arguments": {"a": 1.0, "b": 2.0}}),
        ("tool/echo", "tools/call",
         {"name": "echo", "arguments": {"msg": "hello"}}),
        ("tool/fetch_1ms", "tools/call",
         {"name": "fetch", "arguments": {"delay_ms": 1}}),
        ("tools/list", "tools/list", None),
        ("resource/read", "resources/read",
         {"uri": "calc://result/42"}),
        ("prompt/get", "prompts/get",
         {"name": "help", "arguments": {"topic": "math"}}),
    ]

    results: dict[str, dict[str, BenchSample]] = {}

    for label, method, params in workloads:
        print(f"\n  --- {label} ---")

        for framework, starter in [
            ("FlojoMCP", lambda: start_flojo(flojo_path)),
            ("FastMCP", lambda: start_fastmcp(fastmcp_cli, fastmcp_script)),
        ]:
            try:
                proc = starter()
                # Give FastMCP extra time to boot
                if framework == "FastMCP":
                    time.sleep(1.5)
                handshake(proc)
                sample = run_bench(proc, method, params, args.runs, args.warmup)
                proc.close()
                results.setdefault(label, {})[framework] = sample
                avg = sample.mean
                print(f"  {framework:<14} {label:<25} {sample.count:>6} samples  "
                      f"{avg:>8.3f} ms  (p50={sample.p50:.3f}  p95={sample.p95:.3f})")
            except Exception as e:
                print(f"  {framework:<14} {label:<25} ERROR: {e}")

    # Summary table
    if results:
        header("Summary — Mean latency (ms)")
        print(f"  {'Operation':<25} {'FlojoMCP':>10} {'FastMCP':>10} {'Ratio':>10}")
        print(f"  {'-' * 57}")
        for op in sorted(results):
            f_sample = results[op].get("FlojoMCP")
            p_sample = results[op].get("FastMCP")
            if f_sample and p_sample:
                ratio = p_sample.mean / f_sample.mean if f_sample.mean > 0 else float("inf")
                print(f"  {op:<25} {f_sample.mean:>10.3f} {p_sample.mean:>10.3f} {ratio:>9.2f}x")

        header("Summary — P95 latency (ms)")
        print(f"  {'Operation':<25} {'FlojoMCP':>10} {'FastMCP':>10} {'Ratio':>10}")
        print(f"  {'-' * 57}")
        for op in sorted(results):
            f_sample = results[op].get("FlojoMCP")
            p_sample = results[op].get("FastMCP")
            if f_sample and p_sample:
                ratio = p_sample.p95 / f_sample.p95 if f_sample.p95 > 0 else float("inf")
                print(f"  {op:<25} {f_sample.p95:>10.3f} {p_sample.p95:>10.3f} {ratio:>9.2f}x")


if __name__ == "__main__":
    main()
