"""A/A calibration for autoresearch: measure noise floor.

Runs N identity pairs (candidate == baseline) and reports:
- mean gain, std gain, min_gain recommendation (2*std)
- per-pair results
"""
from __future__ import annotations

import argparse
import json
import statistics
import subprocess
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parent


def run_bench(repo: Path) -> float:
    r = subprocess.run(
        ["sh", "bench.sh"], cwd=repo, capture_output=True, text=True,
    )
    for line in r.stdout.splitlines():
        line = line.strip()
        if line.startswith("{"):
            return json.loads(line)["score"]
    raise RuntimeError(f"no score in bench output: {r.stdout}")


def run_gate(repo: Path) -> bool:
    r = subprocess.run(
        ["sh", "gate.sh"], cwd=repo, capture_output=True, text=True,
    )
    return r.returncode == 0


def gain(baseline: float, candidate: float, direction: str = "minimize") -> float:
    if direction == "minimize":
        if candidate == 0:
            return 0.0
        return baseline / candidate - 1.0
    if baseline == 0:
        return 0.0
    return candidate / baseline - 1.0


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--pairs", type=int, default=36)
    parser.add_argument("--json", type=Path, default=None)
    args = parser.parse_args()

    repo = REPO
    gains = []
    results = []
    for i in range(args.pairs):
        b = run_bench(repo)
        c = run_bench(repo)  # identity: same bench
        g = gain(b, c)
        gains.append(g)
        results.append({"pair": i + 1, "baseline": b, "candidate": c, "gain": round(g, 6)})
        print(f"pair {i+1:3d}: baseline={b} candidate={c} gain={g:.6f}")

    mean_g = statistics.mean(gains)
    std_g = statistics.stdev(gains) if len(gains) > 1 else 0.0
    min_gain = 2.0 * std_g
    print(f"\nA/A results ({len(gains)} pairs):")
    print(f"  mean gain: {mean_g:.6f}")
    print(f"  std gain:  {std_g:.6f}")
    print(f"  min_gain recommendation: {min_gain:.6f} (2*std)")
    print(f"  min_gain (llm-homelab style, 0.0503): 0.0503")

    report = {
        "pairs": len(gains),
        "mean_gain": round(mean_g, 6),
        "std_gain": round(std_g, 6),
        "min_gain_recommended": round(min_gain, 6),
        "min_gain_llm_homelab": 0.0503,
        "results": results,
    }
    if args.json:
        args.json.write_text(json.dumps(report, indent=2) + "\n")
        print(f"\nwritten to {args.json}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
PY