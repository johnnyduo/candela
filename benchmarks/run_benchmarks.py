#!/usr/bin/env python3
"""Reproducible multi-regime benchmark runner for TCS-1 (Kronos comparison).

Runs:
1. Native Rust CLI benchmarks (`tokcandle bench --json`)
2. Python ctypes binding throughput check (100,000 bars)
3. Node.js WebAssembly throughput check (100,000 bars)
4. Saves consolidated results to `benchmarks/results.json`.
"""

from __future__ import annotations

import json
import platform
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CLI = ROOT / "target" / "release" / "tokcandle"
WASM_PATH = ROOT / "target" / "wasm32-unknown-unknown" / "release" / "tokcandle_wasm.wasm"
LIB_PATH = ROOT / "target" / "release" / "libtokcandle_ffi.dylib"
if not LIB_PATH.exists():
    LIB_PATH = ROOT / "target" / "release" / "libtokcandle_ffi.so"
OUT_JSON = ROOT / "benchmarks" / "results.json"


def bench_python_ctypes(n: int = 100_000) -> dict:
    sys.path.insert(0, str(ROOT / "bindings" / "python"))
    from tokcandle import Tier, decode, encode, is_native_loaded
    import math

    bars = []
    c = 100.0
    for i in range(n):
        o = c * (1.0 + 0.0004 * math.sin(i * 0.07))
        c = o * (1.0 + 0.0012 * math.cos(i * 0.11))
        h = max(o, c) * 1.001
        l = min(o, c) * 0.999
        v = 10000.0 + (i % 500) * 10.0
        bars.append((o, h, l, c, v, v * c))

    t0 = time.perf_counter()
    toks, anchor = encode(bars, use_native=True)
    enc_s = time.perf_counter() - t0

    t1 = time.perf_counter()
    _ = decode(toks, anchor, tier=Tier.T2, use_native=True)
    dec_s = time.perf_counter() - t1

    return {
        "n": n,
        "native_loaded": is_native_loaded(),
        "encode_ms": round(enc_s * 1000.0, 3),
        "encode_bars_per_sec": round(n / enc_s),
        "decode_ms": round(dec_s * 1000.0, 3),
        "decode_bars_per_sec": round(n / dec_s),
    }


def bench_node_wasm(n: int = 100_000) -> dict:
    script = f"""
import {{ performance }} from 'node:perf_hooks';
import {{ Tier, loadTcsWasm }} from './bindings/ts/src/index.mjs';
const eng = await loadTcsWasm();
const bars = eng.generateRegime({n}, 0, 100.0, 42n);
eng.encode(bars.slice(0, 600));
const t0 = performance.now();
const {{ tokens, anchor }} = eng.encode(bars, 0.01, 60.0);
const encMs = performance.now() - t0;
const t1 = performance.now();
eng.decode(tokens, anchor, Tier.T2, 60.0);
const decMs = performance.now() - t1;
console.log(JSON.stringify({{
  n: {n},
  encode_ms: +encMs.toFixed(3),
  encode_bars_per_sec: Math.round({n} / (encMs / 1000)),
  decode_ms: +decMs.toFixed(3),
  decode_bars_per_sec: Math.round({n} / (decMs / 1000)),
}}));
"""
    proc = subprocess.run(
        ["node", "--input-type=module", "-e", script],
        cwd=str(ROOT),
        capture_output=True,
        text=True,
        check=True,
    )
    return json.loads(proc.stdout.strip())


def main() -> None:
    print("Running native Rust TCS-1 benchmarks...")
    proc = subprocess.run(
        [str(CLI), "bench", "--json"],
        cwd=str(ROOT),
        capture_output=True,
        text=True,
        check=True,
    )
    data = json.loads(proc.stdout)

    print("Running Python ctypes (100k bars)...")
    py_res = bench_python_ctypes(100_000)

    print("Running Node.js WASM (100k bars)...")
    wasm_res = bench_node_wasm(100_000)

    data["environment"] = {
        "os": platform.platform(),
        "machine": platform.machine(),
        "python": platform.python_version(),
        "node": subprocess.check_output(["node", "--version"], text=True).strip(),
        "rustc": subprocess.check_output(["rustc", "--version"], text=True).strip(),
    }
    data["artifacts"] = {
        "cli_bytes": CLI.stat().st_size if CLI.exists() else 0,
        "ffi_lib_bytes": LIB_PATH.stat().st_size if LIB_PATH.exists() else 0,
        "wasm_bytes": WASM_PATH.stat().st_size if WASM_PATH.exists() else 0,
        "neural_weight_bytes": 0,
        "spec_constant_bytes": 256,
    }
    data["bindings_bench"] = {
        "python_ctypes_100k": py_res,
        "node_wasm_100k": wasm_res,
    }

    OUT_JSON.parent.mkdir(parents=True, exist_ok=True)
    OUT_JSON.write_text(json.dumps(data, indent=2) + "\n")
    print(f"Wrote {OUT_JSON}")
    print(f"  WASM size: {data['artifacts']['wasm_bytes']:,} B")
    print(f"  FFI size:  {data['artifacts']['ffi_lib_bytes']:,} B")
    print(f"  Python ctypes 100k enc: {py_res['encode_bars_per_sec']:,} bars/s | dec: {py_res['decode_bars_per_sec']:,} bars/s")
    print(f"  Node WASM     100k enc: {wasm_res['encode_bars_per_sec']:,} bars/s | dec: {wasm_res['decode_bars_per_sec']:,} bars/s")


if __name__ == "__main__":
    main()
