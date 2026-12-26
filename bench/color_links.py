"""Offline color-link audit against the release worker. Run from repository root."""
import csv
from pathlib import Path
from statistics import median
import subprocess
import time
import psutil

ROOT = Path(__file__).resolve().parents[1]
TARGET = ROOT / "target"
WORKER = TARGET / "x86_64-pc-windows-msvc/release/samp-worker.exe"
# Each | separates source runs. Use explicit indices for authored highlights.
SAMPLES = {
    "ru": [
        ("Красную| машину купил |Алексей|.", "0,2"),
        ("Вам |запрещено| использовать эту команду.", "1"),
        ("Я |не| согласен.", "1"),
        ("Выключи| его.", "0"),
        ("Синие| машины купили |2| |брата|.", "0,4"),
        ("Открой |ворота|, потом |дверь|.", "1,3"),
        ("Ключ |у меня| 🔑", "1"),
    ],
    "en": [
        ("Turn| it |off|.", "0,2"),
        ("I |disagree|.", "1"),
        ("Do |not| wait at the station.", "1"),
        ("The |blue| car belongs to |Alex|.", "1,3"),
        ("Meet me at the |north gate|.", "1"),
    ],
    "ko": [
        ("지금 |문|을 닫아 주세요.", "1"),
        ("저는 |동의하지 않습니다|.", "1"),
        ("역에서 |기다리지| 마세요.", "1"),
        ("차는 |파란색|이에요.", "1"),
    ],
}
ROUTES = ["ru-en", "en-ru", "ru-ko", "ko-ru", "en-ko", "ko-en"]


def vram():
    return subprocess.check_output([
        "nvidia-smi", "--query-gpu=memory.used", "--format=csv,noheader,nounits"
    ], text=True).strip().splitlines()[0]


def run(mode, routes, writer, samples=SAMPLES):
    gpu = mode == "cuda"
    storage = TARGET / "gpu-lab/models" if gpu else TARGET / "models"
    before = vram() if gpu else "-"
    start = time.perf_counter()
    with subprocess.Popen(
        [WORKER, storage, "madlad" if gpu else routes[0],
         "offline-beam3" if mode == "beam3" else "offline"],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding="utf-8"
    ) as worker:
        if gpu:
            worker.stdin.write("START\n")
            worker.stdin.flush()
        for line in worker.stdout:
            if line.strip() == "READY":
                break
            if line.startswith("ERROR "):
                raise RuntimeError(line.strip())
        else:
            raise RuntimeError("Start failed")
        ready_ms = round((time.perf_counter() - start) * 1000)
        warm = vram() if gpu else "-"

        def query(value):
            start = time.perf_counter_ns()
            worker.stdin.write(value + "\n")
            worker.stdin.flush()
            result = worker.stdout.readline()
            if not result or result.startswith("ERROR "):
                raise RuntimeError("Missing final result")
            return result.rstrip("\r\n"), round((time.perf_counter_ns() - start) / 1e6, 2)

        query("en\t0\tПроверка." if gpu else samples[routes[0][:2]][0][0].replace("|", ""))
        for route in routes:
            for sample, colors in samples[route[:2]]:
                plain, ms = query((route[-2:] + "\t0\t" if gpu else "") + sample.replace("|", ""))
                prefix = f"{route[-2:]}\t{route[:2]}\t" if gpu else ""
                links, cost = query(prefix + "\x1e" + sample.replace("|", "\x1f"))
                if links and "".join(v.split(":", 1)[1] for v in links.split("\x1f")) != plain:
                    raise ValueError(f"{mode} {route}: links for a different final reply")
                links = links.replace("\x1f", "|")
                ids = {run.partition(":")[0] for run in links.split("|")}
                status = "links" if links else "empty"
                if links and not set(colors.split(",")) <= ids:
                    status = "missing-highlight"
                writer.writerow([mode, route, sample, colors, plain, ms, links, cost, status])
        peak = psutil.Process(worker.pid).memory_info().peak_wset
        print(mode, routes[0], "ready ms", ready_ms, "peak MiB", round(peak / 2**20),
              "device MiB before / warm / after", before, warm, vram() if gpu else "-")
        worker.stdin.close()
        if worker.wait(timeout=20):
            raise RuntimeError("Shutdown failed")


if __name__ == "__main__":
    path = TARGET / "color-links.tsv"
    with path.open("w", encoding="utf-8", newline="") as stream:
        writer = csv.writer(stream, delimiter="\t")
        writer.writerow("mode pair input highlights plain plain_ms links link_ms status".split())
        for mode in ["offline", "beam3"]:
            for route in ROUTES:
                run(mode, [route], writer)
        run("cuda", ROUTES, writer)
    with path.open(encoding="utf-8") as file:
        rows = list(csv.DictReader(file, delimiter="\t"))
    for mode in ["offline", "beam3", "cuda"]:
        subset = [r for r in rows if r["mode"] == mode]
        for field in ["plain_ms", "link_ms"]:
            values = sorted(float(r[field]) for r in subset if r[field])
            if values:
                print(mode, field, len(values), median(values), values[(95 * len(values)-1)//100])
