"""Samples CPU and memory while a k6 run is going, until it gets SIGTERM.

Usage: sample.py <out.csv> <backend pid> <container name>...
Writes cumulative CPU seconds (other processes, backend, then each container) and the backend's RSS every 0.5 s;
report.py turns those into averages over the timed window. Reads /proc and cgroup files, so no root.
"""
import csv
import os
import signal
import subprocess
import sys
import time

INTERVAL_S = 0.5
CLOCK_TICKS = os.sysconf("SC_CLK_TCK")


def process_cpu_seconds(pid):
    with open(f"/proc/{pid}/stat") as f:
        # The command name (field 2) can contain spaces, so split after its closing parenthesis.
        fields = f.read().rsplit(")", 1)[1].split()
    utime, stime = int(fields[11]), int(fields[12])
    return (utime + stime) / CLOCK_TICKS


class OtherProcesses:
    """Running total of CPU used by processes outside the benchmark (desktop apps, editors, and so on).

    Skips the backend, anything in a Docker container, this sampler and its children, and kernel threads,
    whose network work for the benchmark's own traffic would otherwise look like outside load.
    Time from processes that start and exit between samples is missed; this is a noise check, not billing.
    """

    def __init__(self, backend_pid):
        self.skip = {backend_pid, os.getpid()}
        self.last = {}
        self.total = 0.0

    def _is_ours(self, pid, ppid):
        if pid in self.skip or ppid in self.skip or ppid == 2 or pid == 2:
            return True
        try:
            with open(f"/proc/{pid}/cgroup") as f:
                return "docker-" in f.read()
        except OSError:
            return True

    def update(self):
        seen = {}
        for entry in os.listdir("/proc"):
            if not entry.isdigit():
                continue
            pid = int(entry)
            try:
                with open(f"/proc/{pid}/stat") as f:
                    fields = f.read().rsplit(")", 1)[1].split()
            except OSError:
                continue
            ppid = int(fields[1])
            if self._is_ours(pid, ppid):
                continue
            seen[pid] = (int(fields[11]) + int(fields[12])) / CLOCK_TICKS
        self.total += sum(cpu - self.last[pid] for pid, cpu in seen.items() if pid in self.last)
        self.last = seen
        return self.total


def process_rss_kb(pid):
    with open(f"/proc/{pid}/status") as f:
        for line in f:
            if line.startswith("VmRSS:"):
                return int(line.split()[1])
    return 0


def container_cpu_file(name):
    result = subprocess.run(["docker", "inspect", "-f", "{{.Id}}", name], capture_output=True, text=True)
    if result.returncode != 0:
        return None
    path = f"/sys/fs/cgroup/system.slice/docker-{result.stdout.strip()}.scope/cpu.stat"
    return path if os.path.exists(path) else None


def container_cpu_seconds(path):
    if path is None:
        return ""
    try:
        with open(path) as f:
            for line in f:
                if line.startswith("usage_usec"):
                    return int(line.split()[1]) / 1_000_000
    except FileNotFoundError:
        pass
    return ""


def main():
    out_path, pid, containers = sys.argv[1], int(sys.argv[2]), sys.argv[3:]
    stop = False

    def on_term(*_):
        nonlocal stop
        stop = True

    signal.signal(signal.SIGTERM, on_term)
    cpu_files = {name: None for name in containers}
    others = OtherProcesses(pid)

    with open(out_path, "w", newline="") as f:
        writer = csv.writer(f)
        writer.writerow(["t_ms", "other_cpu_s", "backend_cpu_s", "backend_rss_kb"] + [f"{n}_cpu_s" for n in containers])
        while not stop:
            # k6's container starts after the sampler, so keep looking until it exists.
            for name, path in cpu_files.items():
                if path is None:
                    cpu_files[name] = container_cpu_file(name)
            try:
                row = [int(time.time() * 1000), others.update(), process_cpu_seconds(pid), process_rss_kb(pid)]
            except FileNotFoundError:
                print(f"sample.py: backend pid {pid} is gone", file=sys.stderr)
                return 1
            row += [container_cpu_seconds(cpu_files[n]) for n in containers]
            writer.writerow(row)
            f.flush()
            time.sleep(INTERVAL_S)
    return 0


if __name__ == "__main__":
    sys.exit(main())
