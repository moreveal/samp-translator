"""Capture plain offline worker output against the exact MADLAD probe inputs."""
from collections import defaultdict
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import time

root = Path("target/audit2")
worker = Path("target/x86_64-pc-windows-msvc/release/samp-worker.exe").resolve()
models = Path("target/models").resolve()


def capture(holdout=False):
    pairs = defaultdict(list)
    source = Path(__file__).with_name("frozen-holdout.jsonl") if holdout else root / "attention.jsonl"
    output = root / ("firefox-holdout.jsonl" if holdout else "firefox.jsonl")
    rows = source.read_text(encoding="utf-8").splitlines()
    for line in rows:
        record = json.loads(line)
        if holdout or not record["attention"]:
            pairs[record["route"]].append(record["source"].replace("|", ""))
    print("Worker SHA256", hashlib.sha256(worker.read_bytes()).hexdigest())
    with output.open("w", encoding="utf-8") as file:
        for route, texts in pairs.items():
            start = time.perf_counter()
            with subprocess.Popen([worker, models, route, "offline"], stdin=subprocess.PIPE,
                                  stdout=subprocess.PIPE, text=True, encoding="utf-8") as child:
                try:
                    if child.stdout.readline().rstrip() != "READY":
                        raise RuntimeError(f"Missing offline models for {route}")
                    print(route, "startup ms", round((time.perf_counter()-start)*1000))
                    for src in texts:
                        times, results = [], set()
                        for _ in range(6):
                            start = time.perf_counter()
                            child.stdin.write(src + "\n")
                            child.stdin.flush()
                            results.add(child.stdout.readline().rstrip("\r\n"))
                            times.append(round((time.perf_counter()-start)*1000, 2))
                        if len(results) != 1 or "" in results:
                            raise ValueError(f"Invalid translation for {src}: {results}")
                        row = dict(route=route, source=src, result=results.pop(), ms=times)
                        print(src, "=>", row["result"])
                        print(json.dumps(row, ensure_ascii=False), file=file)
                    child.stdin.close()
                    if child.wait(timeout=10):
                        raise RuntimeError(f"Worker failed for {route}")
                finally:
                    if child.poll() is None:
                        child.kill()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--holdout", action="store_true")
    capture(parser.parse_args().holdout)
