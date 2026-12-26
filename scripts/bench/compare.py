"""Compares two bench runs cell by cell: the repeatability check now, Java vs Rust later.

Usage: compare.py <run dir A> <run dir B> [out.md]
Prints (or writes) a table of rps and p50/p99 for each scenario, VU level and endpoint, with B's
difference from A in percent. Rows that differ by more than THRESHOLD_PCT are marked; latency also has to
move by LATENCY_FLOOR_MS, since at 1 VU a 0.5 ms wobble on a 2 ms p99 is already 25%.
"""
import json
import sys
from pathlib import Path

THRESHOLD_PCT = 10.0
LATENCY_FLOOR_MS = 1.0


def level(cell):
    """VU count, or the target rate in a rate-mode run."""
    return cell.get("rate") or cell["vus"]


def load(run_dir):
    results = json.loads((Path(run_dir) / "results.json").read_text())
    cells, per_cell = {}, {}
    for cell in results["cells"]:
        per_cell[(cell["scenario"], level(cell))] = cell
        for name, endpoint in cell["endpoints"].items():
            cells[(cell["scenario"], level(cell), name)] = endpoint
    return results["config"], cells, per_cell


def cost_table(config_a, a, b):
    """Backend CPU and statements per iteration: the numbers that still compare backends when Postgres is the limit."""
    lines = ["", "## Cost per iteration", "",
             "| Scenario | Level | CPU ms A | CPU ms B | Δ CPU | SQL A | SQL B |", "|---|---:|---:|---:|---:|---:|---:|"]
    order = config_a["run"]["scenarios"]
    for key in sorted(a.keys() & b.keys(), key=lambda k: (order.index(k[0]) if k[0] in order else 99, k[1])):
        ca, cb = a[key], b[key]
        cpu_a, cpu_b = ca.get("backendCpuMsPerIteration"), cb.get("backendCpuMsPerIteration")
        delta = f"{diff_pct(cpu_a, cpu_b):+.1f}%" if cpu_a and cpu_b is not None else "–"
        sql_a, sql_b = ca.get("statementsPerIteration"), cb.get("statementsPerIteration")
        lines.append(f"| {key[0]} | {key[1]} | {fmt(cpu_a)} | {fmt(cpu_b)} | {delta} | {fmt(sql_a)} | {fmt(sql_b)} |")
    lines.append("")
    lines.append("SQL per iteration should match; a difference means one backend does different database work.")
    return lines


def fmt(value):
    return "–" if value is None else f"{value:.2f}"


def diff_pct(a, b):
    return 0.0 if a == 0 else (b - a) / a * 100


def main():
    config_a, a, cells_a = load(sys.argv[1])
    config_b, b, cells_b = load(sys.argv[2])
    level_name = "Rate/s" if config_a.get("mode") == "rate" else "VUs"
    lines = [f"# {config_a['backend']} {config_a['startedAt']} (A) vs {config_b['backend']} {config_b['startedAt']} (B)", "",
             f"Differences are B relative to A; ⚠ marks a difference over {THRESHOLD_PCT:.0f}% "
             f"(and, for latency, at least {LATENCY_FLOOR_MS:.0f} ms).", "",
             f"| Scenario | {level_name} | Endpoint | rps A | rps B | Δ rps | p50 A | p50 B | Δ p50 | p99 A | p99 B | Δ p99 |",
             "|---|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|"]
    flagged = []
    for key in sorted(a.keys() & b.keys(), key=lambda k: (config_a["run"]["scenarios"].index(k[0]), k[1], k[2])):
        ea, eb = a[key], b[key]
        deltas = {
            "rps": diff_pct(ea["rps"], eb["rps"]),
            "p50": diff_pct(ea["latencyMs"]["med"], eb["latencyMs"]["med"]),
            "p99": diff_pct(ea["latencyMs"]["p(99)"], eb["latencyMs"]["p(99)"]),
        }
        moved_ms = {
            "rps": float("inf"),
            "p50": abs(eb["latencyMs"]["med"] - ea["latencyMs"]["med"]),
            "p99": abs(eb["latencyMs"]["p(99)"] - ea["latencyMs"]["p(99)"]),
        }
        over = {name: abs(deltas[name]) > THRESHOLD_PCT and moved_ms[name] >= LATENCY_FLOOR_MS for name in deltas}

        def cell(name):
            return f"{deltas[name]:+.1f}%{' ⚠' if over[name] else ''}"

        if any(over.values()):
            flagged.append(key)
        lines.append(
            f"| {key[0]} | {key[1]} | {key[2]} | {ea['rps']:.0f} | {eb['rps']:.0f} | {cell('rps')} | "
            f"{ea['latencyMs']['med']:.2f} | {eb['latencyMs']['med']:.2f} | {cell('p50')} | "
            f"{ea['latencyMs']['p(99)']:.2f} | {eb['latencyMs']['p(99)']:.2f} | {cell('p99')} |")
    missing = a.keys() ^ b.keys()
    lines += ["", f"{len(flagged)} of {len(a.keys() & b.keys())} rows differ by more than {THRESHOLD_PCT:.0f}% somewhere."]
    if missing:
        lines.append(f"In only one run: {', '.join(f'{s} {v} {e}' for s, v, e in sorted(missing))}.")
    lines += cost_table(config_a, cells_a, cells_b)
    text = "\n".join(lines) + "\n"
    if len(sys.argv) > 3:
        Path(sys.argv[3]).write_text(text)
        print(f"Wrote {sys.argv[3]}")
    else:
        print(text)


if __name__ == "__main__":
    main()
