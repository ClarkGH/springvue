"""Combines one bench run's k6 summaries, resource samples and statement counts into results.json and summary.md.

Usage: report.py <run dir>   (the dir run.sh made: config.json, raw/*.json, samples/*.csv, sql/*.tsv)
Each cell (scenario, VUs or rate) ran once per round; every reported number is the median across rounds.
"""
import csv
import json
import re
import statistics
import sys
from pathlib import Path

# A process averaging this share of its pinned CPUs may be what limits throughput, not the backend.
BUSY_SHARE = 0.75
# CPU used by other programs. An idle desktop with an editor open sits around 0.6; above 1, something else on
# the machine may have skewed a round.
OTHER_BUSY_CPUS = 1.0
CONTAINERS = {"postgres": "springvue-bench-db", "k6": "springvue-bench-k6"}
# One measured request per iteration, plus one unmeasured request that keeps the todo count level.
CYCLES = {"create": "create, then an unmeasured delete", "delete": "an unmeasured create, then delete"}
# Left out of the counts: pg_stat_statements misses a COMMIT sent as a prepared statement, which is how
# Java's driver sends it, so counting them would favor one driver. The parity check counts them from the log.
TRANSACTION_CONTROL = re.compile(r"^\s*(BEGIN|COMMIT|ROLLBACK|START TRANSACTION|END)\b", re.IGNORECASE)


def cpu_count(spec):
    """Number of CPUs in a taskset list such as 0-3,8-11."""
    count = 0
    for part in spec.split(","):
        low, _, high = part.partition("-")
        count += int(high or low) - int(low) + 1
    return count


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


def statement_counts(sql_path):
    """{statement: calls} from run.sh's pg_stat_statements dump, or None for runs made before it existed."""
    if not sql_path.exists():
        return None
    counts = {}
    for line in sql_path.read_text().splitlines():
        calls, _, query = line.partition("\t")
        if calls.isdigit() and not TRANSACTION_CONTROL.match(query):
            counts[query] = counts.get(query, 0) + int(calls)
    return counts


def median_of(values):
    values = [v for v in values if v is not None]
    return statistics.median(values) if values else None


def per_iteration(rnd):
    """Backend CPU ms, statements, and each statement's calls per iteration, for one round."""
    iterations = sum(e["requests"] for e in rnd["endpoints"].values())
    rate = sum(e["rps"] for e in rnd["endpoints"].values())
    backend = (rnd["resources"] or {}).get("backendCpus")
    out = {"cpuMs": backend * 1000 / rate if backend is not None and rate else None, "sql": None, "statements": {}}
    if rnd["statements"] is not None and iterations:
        out["sql"] = sum(rnd["statements"].values()) / iterations
        out["statements"] = {q: calls / iterations for q, calls in rnd["statements"].items()}
    return out


def combine(rounds):
    """Medians across rounds for every endpoint number, resource and per-iteration cost, plus each round's rps."""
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
    costs = [per_iteration(r) for r in rounds]
    queries = {q for c in costs for q in c["statements"]}
    cost = {
        "backendCpuMsPerIteration": median_of([c["cpuMs"] for c in costs]),
        "statementsPerIteration": median_of([c["sql"] for c in costs]),
        "statements": {q: median_of([c["statements"].get(q, 0.0) for c in costs]) for q in queries},
        "droppedIterations": median_of([r["dropped"] for r in rounds]),
    }
    return endpoints, combined, cost


def fmt(value, digits=2):
    return "–" if value is None else f"{value:.{digits}f}"


def load_cells(run_dir, duration_ms):
    rounds_by_cell = {}
    for raw_path in sorted((run_dir / "raw").glob("*.json")):
        summary = json.loads(raw_path.read_text())
        samples_path = run_dir / "samples" / f"{raw_path.stem}.csv"
        stats = (window_stats(samples_path, summary["endedAt"] - duration_ms, summary["endedAt"])
                 if samples_path.exists() else None)
        match = re.search(r"-r(\d+)$", raw_path.stem)
        key = (summary["scenario"], summary["vus"], summary.get("rate"))
        rounds_by_cell.setdefault(key, []).append({
            "round": int(match.group(1)) if match else 1,
            "endpoints": summary["endpoints"],
            "resources": stats,
            "statements": statement_counts(run_dir / "sql" / f"{raw_path.stem}.tsv"),
            "dropped": summary.get("droppedIterations", 0),
        })
    cells = []
    for (scenario, vus, rate), rounds in rounds_by_cell.items():
        rounds.sort(key=lambda r: r["round"])
        endpoints, resources, cost = combine(rounds)
        cells.append({"scenario": scenario, "vus": vus, "rate": rate, "rounds": len(rounds),
                      "endpoints": endpoints, "resources": resources, **cost})
    return cells


def main():
    run_dir = Path(sys.argv[1])
    config = json.loads((run_dir / "config.json").read_text())
    duration_ms = config["run"]["durationSeconds"] * 1000
    rate_mode = config.get("mode") == "rate"
    busy = {name: BUSY_SHARE * cpu_count(config["cpus"][name]) for name in ("postgres", "k6")}

    cells = load_cells(run_dir, duration_ms)
    (run_dir / "results.json").write_text(json.dumps({"config": config, "cells": cells}, indent=2) + "\n")

    lines = [f"# Bench run: {config['backend']} ({config['startedAt']})", ""]
    lines += [f"- **{k}:** {v}" for k, v in config["summary"].items()]
    lines += ["", "Every number is the median across rounds; \"rps by round\" shows the spread. CPU columns are "
              "average CPUs busy over the timed window (1.00 = one CPU thread). \"CPU ms / iter\" is backend CPU "
              "time per iteration and \"SQL / iter\" the queries the backend sent per iteration "
              "(pg_stat_statements; BEGIN and COMMIT left out, since it misses Java's COMMIT); both still compare the backends when Postgres "
              "is the limit. \"Other CPU\" is the most anything other programs used in any round (kernel work "
              "and the containers excluded). RSS is the backend process's resident memory.", ""]
    if rate_mode:
        lines += ["Rate mode: k6 starts a fixed number of iterations a second, whatever the backend's speed, so "
                  "latencies are compared at the same load. \"Dropped\" counts iterations k6 couldn't start on "
                  "time because every VU was busy; any at all means the backend fell behind that rate.", ""]
    level_name = "Rate/s" if rate_mode else "VUs"
    notes = set()
    for scenario in config["run"]["scenarios"]:
        rows = sorted((c for c in cells if c["scenario"] == scenario), key=lambda c: (c["rate"] or 0, c["vus"]))
        if not rows:
            continue
        lines += [f"## {scenario}", ""]
        if scenario in CYCLES:
            lines += [f"Each iteration is a cycle ({CYCLES[scenario]}), so rps is the cycle rate, not what "
                      f"{scenario} alone can do. Latency is the {scenario} request's own; CPU and SQL per "
                      "iteration cover the whole cycle.", ""]
        if scenario == "login":
            lines += ["Login is bound by bcrypt (cost 10), so this compares the backends' bcrypt libraries more "
                      "than their frameworks. CPU ms / iter is roughly the cost of one hash.", ""]
        dropped_head = " Dropped |" if rate_mode else ""
        lines += [f"| {level_name} | Endpoint | rps | rps by round | p50 ms | p95 ms | p99 ms | Failed |{dropped_head} "
                  "Backend CPU | CPU ms / iter | SQL / iter | RSS MB avg / peak | Postgres CPU | k6 CPU | Other CPU |",
                  "|---:|---|---:|---|---:|---:|---:|---:|" + ("---:|" if rate_mode else "")
                  + "---:|---:|---:|---:|---:|---:|---:|"]
        for cell in rows:
            r = cell["resources"]
            marks = {
                "postgres": " ⚠" if (r.get("postgresCpus") or 0) >= busy["postgres"] else "",
                "k6": " ⚠" if (r.get("k6Cpus") or 0) >= busy["k6"] else "",
                "other": " ⚠" if (r.get("otherCpusMax") or 0) >= OTHER_BUSY_CPUS else "",
            }
            notes.update(name for name, mark in marks.items() if mark)
            level = cell["rate"] if rate_mode else cell["vus"]
            dropped = f" {fmt(cell['droppedIterations'], 0)} |" if rate_mode else ""
            for name, e in cell["endpoints"].items():
                ms = e["latencyMs"]
                lines.append(
                    f"| {level} | {name} | {e['rps']:.0f} | {' / '.join(f'{v:.0f}' for v in e['rpsByRound'])} | "
                    f"{ms['med']:.2f} | {ms['p(95)']:.2f} | {ms['p(99)']:.2f} | {e['failedRate'] * 100:.2f}% |{dropped} "
                    f"{fmt(r.get('backendCpus'))} | {fmt(cell['backendCpuMsPerIteration'])} | "
                    f"{fmt(cell['statementsPerIteration'])} | {fmt(r.get('backendRssMbAvg'), 0)} / "
                    f"{fmt(r.get('backendRssMbPeak'), 0)} | {fmt(r.get('postgresCpus'))}{marks['postgres']} | "
                    f"{fmt(r.get('k6Cpus'))}{marks['k6']} | {fmt(r.get('otherCpusMax'))}{marks['other']} |")
        lines.append("")
    if "postgres" in notes:
        lines += [f"⚠ in Postgres CPU: Postgres averaged {busy['postgres']:.0f}+ of its "
                  f"{cpu_count(config['cpus']['postgres'])} CPUs, so the database may have capped that row's "
                  "throughput; compare CPU ms / iter instead of rps there.", ""]
    if "k6" in notes:
        lines += [f"⚠ in k6 CPU: k6 averaged {busy['k6']:.0f}+ of its {cpu_count(config['cpus']['k6'])} CPUs, so "
                  "the load generator may have capped that row's throughput.", ""]
    if "other" in notes:
        lines += [f"⚠ in Other CPU: other programs used {OTHER_BUSY_CPUS:.0f} CPU or more in at "
                  "least one round; check that row's rps by round.", ""]

    sql_lines = []
    for scenario in config["run"]["scenarios"]:
        rows = [c for c in cells if c["scenario"] == scenario and c["statements"]]
        if not rows:
            continue
        top = max(rows, key=lambda c: (c["rate"] or 0, c["vus"]))
        level = f"{top['rate']}/s" if rate_mode else f"{top['vus']} VUs"
        sql_lines += [f"**{scenario}** (at {level}):", ""]
        for query, calls in sorted(top["statements"].items(), key=lambda kv: -kv[1]):
            if calls >= 0.01:
                short = query if len(query) <= 110 else query[:107] + "..."
                sql_lines.append(f"- {calls:.2f} × `{short}`")
        sql_lines.append("")
    if sql_lines:
        lines += ["## Statements per iteration", "",
                  "What the backend sent Postgres per iteration, at each scenario's highest level. Both backends "
                  "should show the same queries here (BEGIN and COMMIT left out; the parity check covers those). "
                  "k6's setup logins add a few calls per run.", ""] + sql_lines
    (run_dir / "summary.md").write_text("\n".join(lines))
    print(f"Wrote {run_dir / 'results.json'} and {run_dir / 'summary.md'}")


if __name__ == "__main__":
    main()
