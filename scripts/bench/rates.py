"""Fixed request rates for a rate-mode run, taken from an earlier VU run's results.

Usage: rates.py <VU run dir> <percent>...
Prints one line per scenario: the scenario, then that percent of its peak iteration rate for each percent given.
A scenario's iteration rate is the sum of its endpoints' rps (create and delete count one measured request per
iteration). Rust's rate runs read the same Java run, so both backends get exactly the same rates.
"""
import json
import sys
from pathlib import Path


def peak_rates(run_dir):
    path = Path(run_dir) / "results.json"
    if not path.exists():
        sys.exit(f"rates.py: no {path}; give a finished VU run's directory")
    results = json.loads(path.read_text())
    if results["config"].get("mode", "vus") != "vus":
        sys.exit(f"rates.py: {run_dir} is a rate run; give a VU run")
    peaks = {}
    for cell in results["cells"]:
        rate = sum(e["rps"] for e in cell["endpoints"].values())
        peaks[cell["scenario"]] = max(peaks.get(cell["scenario"], 0.0), rate)
    return peaks


def main():
    if len(sys.argv) < 3:
        sys.exit("Usage: rates.py <VU run dir> <percent>...")
    percents = [float(p) for p in sys.argv[2:]]
    for scenario, peak in peak_rates(sys.argv[1]).items():
        print(scenario, *(max(1, round(peak * p / 100)) for p in percents))


if __name__ == "__main__":
    main()
