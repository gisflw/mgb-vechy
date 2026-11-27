#!/usr/bin/env python3
"""Paired Linux release measurements; compare every run before reporting ratios.

Requires independently preserved baseline mgb and Jacui oracle executables.
Products and measurements go only in a fresh directory beneath runs/.
"""

import argparse
import json
import os
from pathlib import Path
import statistics
import hashlib
import shutil
import subprocess
import sys
import time
import threading

STAGES = ["define-roi", "aggregate", "prepare", "terrain-products", "sample-minis"]
NETWORKS = ["bhae", "tdxhydro", "hydrosheds"]


def processes():
    snapshot = {}
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit():
            continue
        try:
            fields = (entry / "stat").read_text().rsplit(")", 1)[1].split()
            snapshot[int(entry.name)] = (int(fields[1]), int(fields[19]), int(fields[11]) + int(fields[12]))
        except (OSError, ValueError, IndexError):
            continue
    return snapshot


def external_ticks(previous, current, child):
    own = {os.getpid()}
    if child is not None:
        own.add(child)
    for _ in range(len(current)):
        descendants = {pid for pid, (parent, _, _) in current.items() if parent in own}
        if descendants.issubset(own):
            break
        own.update(descendants)
    total = 0
    for pid, (_, started, ticks) in current.items():
        if pid in own:
            continue
        before = previous.get(pid)
        total += max(0, ticks - before[2]) if before and before[1] == started else ticks
    return total


def measure():
    destination, executable, *arguments = sys.argv[2:]
    # Wait outside the measured interval; apply the same idle rule to either binary.
    threshold = float(os.environ.get("MGB_BENCH_MAX_EXTERNAL_CPU", "0.5"))
    quiet = 0
    previous = processes()
    while quiet < 2:
        tick = time.perf_counter()
        time.sleep(0.25)
        current = processes()
        busy = external_ticks(previous, current, None) / os.sysconf("SC_CLK_TCK") / (time.perf_counter() - tick)
        quiet = quiet + 1 if busy <= threshold else 0
        previous = current
    external = [0]
    done = threading.Event()
    stage = arguments[1]
    start = time.perf_counter()
    child = subprocess.Popen([executable, *arguments])
    def monitor():
        nonlocal previous
        while not done.wait(0.1):
            current = processes()
            external[0] += external_ticks(previous, current, child.pid)
            previous = current
    observer = threading.Thread(target=monitor, daemon=True)
    observer.start()
    _, status, usage = os.wait4(child.pid, 0)
    elapsed = time.perf_counter() - start
    done.set()
    observer.join()
    current = processes()
    external[0] += external_ticks(previous, current, child.pid)
    child.returncode = os.waitstatus_to_exitcode(status)
    result = {
        "elapsed_seconds": elapsed,
        "external_cpu_seconds": external[0] / os.sysconf("SC_CLK_TCK"),
        "external_cpu_cores": external[0] / os.sysconf("SC_CLK_TCK") / elapsed,
        "peak_rss_mib": usage.ru_maxrss / 1024,
        "cpu_seconds": usage.ru_utime + usage.ru_stime,
        "user_seconds": usage.ru_utime,
        "system_seconds": usage.ru_stime,
        "major_faults": usage.ru_majflt,
        "minor_faults": usage.ru_minflt,
        "input_blocks": usage.ru_inblock,
        "output_blocks": usage.ru_oublock,
        "exit_code": child.returncode,
    }
    Path(destination, stage + ".json").write_text(json.dumps(result, indent=2) + "\n")
    sys.exit(child.returncode)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fixture", type=Path, required=True)
    parser.add_argument("--oracle", type=Path, required=True)
    parser.add_argument("--baseline", type=Path, required=True)
    parser.add_argument("--candidate", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--networks", nargs="+", choices=NETWORKS, default=NETWORKS)
    parser.add_argument("--stages", nargs="+", choices=STAGES, default=STAGES)
    parser.add_argument("--pairs", type=int, default=5)
    parser.add_argument("--workers", type=int, default=4)
    parser.add_argument("--keep-products", action="store_true")
    parser.add_argument("--max-external-cpu", type=float, default=0.5,
                        help="Repeat measurements with more than this many busy external CPU cores")
    args = parser.parse_args()
    repo = Path(__file__).resolve().parents[3]
    output = args.output.resolve()
    if not output.is_relative_to(repo / "runs"):
        parser.error("output must be beneath this repository's runs directory")
    if args.pairs < 1 or args.workers < 1:
        parser.error("pairs and workers must be positive")
    output.mkdir(parents=True, exist_ok=False)
    # Frozen manifests checksum standalone files, excluding later GIS PAM statistics.
    oracle_env = {**os.environ, "GDAL_PAM_ENABLED": "NO"}
    common = [str(args.oracle.resolve()), "--fixture", str(args.fixture.resolve())]
    sources = {"baseline": args.baseline.resolve(), "candidate": args.candidate.resolve()}
    snapshots = output / "executables"
    snapshots.mkdir()
    binaries = {}
    provenance = {}
    for name, source in sources.items():
        destination = snapshots / name
        shutil.copy2(source, destination)
        binaries[name] = destination
        provenance[name] = {"source": str(source), "sha256": hashlib.sha256(destination.read_bytes()).hexdigest()}
    summary = {"workers": args.workers, "pairs": args.pairs, "max_external_cpu_cores": args.max_external_cpu, "oracle_environment": {"GDAL_PAM_ENABLED": "NO"}, "executables": provenance, "measurements": {}}
    for network in args.networks:
        for stage in args.stages:
            values = {name: [] for name in binaries}
            validated_signatures = {name: set() for name in binaries}
            # One unmeasured warmup pair, then alternate execution order.
            for pair in range(args.pairs + 1):
                order = list(binaries) if pair % 2 == 0 else list(reversed(binaries))
                for name in order:
                    attempt = 0
                    while True:
                        run = output / network / stage / f"{pair:02}-{name}-{attempt:02}"
                        measurements = run / "measurements"
                        measurements.mkdir(parents=True)
                        products = run / "products"
                        command = common + [
                            "run", "--network", network, "--stage", stage,
                            "--output-dir", str(products), "--workers", str(args.workers),
                            "--command", sys.executable,
                            "--command-arg", str(Path(__file__).resolve()),
                            "--command-arg", "_measure", "--command-arg", str(measurements),
                            "--command-arg", str(binaries[name]),
                        ]
                        with (run / "run.log").open("w") as log:
                            subprocess.run(command, stdout=log, stderr=subprocess.STDOUT, check=True,
                                           env={**oracle_env, "MGB_BENCH_MAX_EXTERNAL_CPU": str(args.max_external_cpu)})
                        signature = []
                        for file in sorted(products.iterdir()):
                            if file.suffix in {".tif", ".fgb", ".csv"}:
                                digest = hashlib.sha256()
                                with file.open("rb") as source:
                                    for block in iter(lambda: source.read(1024 * 1024), b""):
                                        digest.update(block)
                                signature.append((file.name, digest.hexdigest()))
                        signature = tuple(signature)
                        with (run / "compare.log").open("w") as log:
                            if signature in validated_signatures[name]:
                                log.write("Products are byte-identical to an oracle-validated run of this executable.\n")
                            else:
                                subprocess.run(common + ["compare", "--network", network, "--stage", stage,
                                               "--output-dir", str(products)], stdout=log,
                                               stderr=subprocess.STDOUT, check=True, env=oracle_env)
                                validated_signatures[name].add(signature)
                        result = json.loads((measurements / (stage + ".json")).read_text())
                        clean = result["external_cpu_cores"] <= args.max_external_cpu
                        if pair and clean:
                            values[name].append(result)
                        print(network, stage, pair, name, result, flush=True)
                        if not args.keep_products:
                            # Remove only products emitted by this successful, compared run.
                            for file in products.iterdir():
                                if file.suffix in {".tif", ".fgb", ".csv"}:
                                    file.unlink()
                        if clean or pair == 0:
                            break
                        print("Repeating contaminated measurement", network, stage, pair, name, flush=True)
                        attempt += 1
                        if attempt >= 20:
                            raise RuntimeError("No quiet measurement after 20 attempts; preserve logs and retry on an idle machine")
                        time.sleep(1)
            entry = {"runs": values}
            for metric in ["elapsed_seconds", "peak_rss_mib"]:
                medians = {name: statistics.median(v[metric] for v in runs)
                           for name, runs in values.items()}
                entry[metric] = {**medians, "ratio": medians["candidate"] / medians["baseline"]}
            entry["accepted"] = all(entry[m]["ratio"] <= 1.10
                                    for m in ["elapsed_seconds", "peak_rss_mib"])
            summary["measurements"][network + "/" + stage] = entry
            (output / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
            print(network, stage, "ACCEPTED" if entry["accepted"] else "REGRESSED", entry, flush=True)
    sys.exit(0 if all(v["accepted"] for v in summary["measurements"].values()) else 1)


if __name__ == "__main__":
    if len(sys.argv) > 1 and sys.argv[1] == "_measure":
        measure()
    main()
