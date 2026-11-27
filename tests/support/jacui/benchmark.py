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

STAGES = ["define-roi", "aggregate", "prepare", "terrain-products", "sample-minis"]
NETWORKS = ["bhae", "tdxhydro", "hydrosheds"]


def measure():
    destination, executable, *arguments = sys.argv[2:]
    stage = arguments[1]
    start = time.perf_counter()
    child = subprocess.Popen([executable, *arguments])
    _, status, usage = os.wait4(child.pid, 0)
    child.returncode = os.waitstatus_to_exitcode(status)
    result = {
        "elapsed_seconds": time.perf_counter() - start,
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
    args = parser.parse_args()
    repo = Path(__file__).resolve().parents[3]
    output = args.output.resolve()
    if not output.is_relative_to(repo / "runs"):
        parser.error("output must be beneath this repository's runs directory")
    if args.pairs < 1 or args.workers < 1:
        parser.error("pairs and workers must be positive")
    output.mkdir(parents=True, exist_ok=False)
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
    summary = {"workers": args.workers, "pairs": args.pairs, "executables": provenance, "measurements": {}}
    for network in args.networks:
        for stage in args.stages:
            values = {name: [] for name in binaries}
            validated_signatures = {name: set() for name in binaries}
            # One unmeasured warmup pair, then alternate execution order.
            for pair in range(args.pairs + 1):
                order = list(binaries) if pair % 2 == 0 else list(reversed(binaries))
                for name in order:
                    run = output / network / stage / f"{pair:02}-{name}"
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
                        subprocess.run(command, stdout=log, stderr=subprocess.STDOUT, check=True)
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
                                           stderr=subprocess.STDOUT, check=True)
                            validated_signatures[name].add(signature)
                    result = json.loads((measurements / (stage + ".json")).read_text())
                    if pair:
                        values[name].append(result)
                    print(network, stage, pair, name, result, flush=True)
                    if not args.keep_products:
                        # Remove only products emitted by this successful, compared run.
                        for file in products.iterdir():
                            if file.suffix in {".tif", ".fgb", ".csv"}:
                                file.unlink()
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
