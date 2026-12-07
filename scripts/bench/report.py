"""Combines one bench run's k6 summaries and resource samples into results.json and summary.md.

Usage: report.py <run dir>   (the dir run.sh made: config.json, raw/*.json, samples/*.csv)
Each cell (scenario, VUs) ran once per round; every reported number is the median across rounds.
"""
import csv
import json
import re
import statistics
import sys
from pathlib import Path

# k6 has 4 CPUs (2 cores). Averaging above 3 means the load generator may be what limits throughput.
K6_BUSY_CPUS = 3.0
# CPU used by other programs. An idle desktop with an editor open sits around 0.6; above 1, something else on
# the machine may have skewed a round.
OTHER_BUSY_CPUS = 1.0
CONTAINERS = {"postgres": "springvue-bench-db", "k6": "springvue-bench-k6"}


def window_stats(samples_path, start_ms, end_ms):
    with open(samples_path) as f:
        rows = [r for r in csv.DictReader(f) if start_ms <= int(r["t_ms"]) <= end_ms]
    if len(rows) < 2:
        return None
    first, last = rows[0], rows[-1]
    seconds = (int(last["t_ms"]) - int(first["t_ms"])) / 1000

    def cpus(column):
        if first.get(column, "") == "" or last.get(column, "") == "":
            return None
        return (float(last[column]) - float(first[column])) / seconds

    rss_mb = [int(r["backend_rss_kb"]) / 1024 for r in rows]
    stats = {"otherCpus": cpus("other_cpu_s"), "backendCpus": cpus("backend_cpu_s"),
             "backendRssMbAvg": sum(rss_mb) / len(rss_mb), "backendRssMbPeak": max(rss_mb)}
    for label, name in CONTAINERS.items():
        stats[f"{label}Cpus"] = cpus(f"{name}_cpu_s")
    return stats


def median_of(values):
    values = [v for v in values if v is not None]
    return statistics.median(values) if values else None


def combine(rounds):
    """Medians across rounds for every endpoint number and resource, plus each round's rps."""
    endpoints = {}
    for name in rounds[0]["endpoints"]:
        per_round = [r["endpoints"][name] for r in rounds if name in r["endpoints"]]
        endpoints[name] = {
            "rps": median_of([e["rps"] for e in per_round]),
            "rpsByRound": [round(e["rps"], 1) for e in per_round],
            "failedRate": max(e["failedRate"] for e in per_round),
            "latencyMs": {stat: median_of([e["latencyMs"][stat] for e in per_round])
                          for stat in per_round[0]["latencyMs"]},
        }
    resources = [r["resources"] for r in rounds if r["resources"]]
    combined = {key: median_of([r.get(key) for r in resources]) for key in (resources[0] if resources else {})}
    if resources:
        combined["otherCpusMax"] = max((r.get("otherCpus") or 0.0) for r in resources)
        combined["backendRssMbPeak"] = max(r["backendRssMbPeak"] for r in resources)
    return endpoints, combined


def fmt(value, digits=2):
    return "–" if value is None else f"{value:.{digits}f}"


def main():
    run_dir = Path(sys.argv[1])
    config = json.loads((run_dir / "config.json").read_text())
    duration_ms = config["run"]["durationSeconds"] * 1000

    rounds_by_cell = {}
    for raw_path in sorted((run_dir / "raw").glob("*.json")):
        summary = json.loads(raw_path.read_text())
        samples_path = run_dir / "samples" / f"{raw_path.stem}.csv"
        stats = (window_stats(samples_path, summary["endedAt"] - duration_ms, summary["endedAt"])
                 if samples_path.exists() else None)
        match = re.search(r"-r(\d+)$", raw_path.stem)
        rounds_by_cell.setdefault((summary["scenario"], summary["vus"]), []).append(
            {"round": int(match.group(1)) if match else 1, "endpoints": summary["endpoints"], "resources": stats})

    cells = []
    for (scenario, vus), rounds in rounds_by_cell.items():
        rounds.sort(key=lambda r: r["round"])
        endpoints, resources = combine(rounds)
        cells.append({"scenario": scenario, "vus": vus, "rounds": len(rounds),
                      "endpoints": endpoints, "resources": resources})

    (run_dir / "results.json").write_text(json.dumps({"config": config, "cells": cells}, indent=2) + "\n")

    lines = [f"# Bench run: {config['backend']} ({config['startedAt']})", ""]
    lines += [f"- **{k}:** {v}" for k, v in config["summary"].items()]
    lines += ["", "Every number is the median across rounds; \"rps by round\" shows the spread. CPU columns are "
              "average CPUs busy over the timed window (1.00 = one CPU thread). \"Other CPU\" is the most anything "
              "other programs used in any round (kernel work and the containers excluded). RSS is the backend process's resident memory.", ""]
    notes = set()
    for scenario in config["run"]["scenarios"]:
        rows = sorted((c for c in cells if c["scenario"] == scenario), key=lambda c: c["vus"])
        if not rows:
            continue
        lines += [f"## {scenario}", "",
                  "| VUs | Endpoint | rps | rps by round | p50 ms | p95 ms | p99 ms | Failed | Backend CPU "
                  "| RSS MB avg / peak | Postgres CPU | k6 CPU | Other CPU |",
                  "|---:|---|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|"]
        for cell in rows:
            r = cell["resources"]
            k6_mark = " ⚠" if (r.get("k6Cpus") or 0) >= K6_BUSY_CPUS else ""
            other_mark = " ⚠" if (r.get("otherCpusMax") or 0) >= OTHER_BUSY_CPUS else ""
            if k6_mark:
                notes.add("k6")
            if other_mark:
                notes.add("other")
            for name, e in cell["endpoints"].items():
                ms = e["latencyMs"]
                lines.append(
                    f"| {cell['vus']} | {name} | {e['rps']:.0f} | {' / '.join(f'{v:.0f}' for v in e['rpsByRound'])} | "
                    f"{ms['med']:.2f} | {ms['p(95)']:.2f} | {ms['p(99)']:.2f} | {e['failedRate'] * 100:.2f}% | "
                    f"{fmt(r.get('backendCpus'))} | {fmt(r.get('backendRssMbAvg'), 0)} / "
                    f"{fmt(r.get('backendRssMbPeak'), 0)} | {fmt(r.get('postgresCpus'))} | "
                    f"{fmt(r.get('k6Cpus'))}{k6_mark} | {fmt(r.get('otherCpusMax'))}{other_mark} |")
        lines.append("")
    if "k6" in notes:
        lines += [f"⚠ in k6 CPU: k6 averaged {K6_BUSY_CPUS:.0f}+ of its 4 CPUs, so the load generator may have "
                  "capped that row's throughput.", ""]
    if "other" in notes:
        lines += [f"⚠ in Other CPU: other programs used {OTHER_BUSY_CPUS:.0f} CPU or more in at "
                  "least one round; check that row's rps by round.", ""]
    (run_dir / "summary.md").write_text("\n".join(lines))
    print(f"Wrote {run_dir / 'results.json'} and {run_dir / 'summary.md'}")


if __name__ == "__main__":
    main()
