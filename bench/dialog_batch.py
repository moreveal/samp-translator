"""Compare bounded worker writes with one request per simulated game tick."""
import argparse
import math
from pathlib import Path
import statistics
import subprocess
import time

import psutil

ROOT = Path(__file__).resolve().parents[1] / "target"
WORKER = ROOT / "x86_64-pc-windows-msvc/release/samp-worker.exe"
ROWS = [
    "Выберите место назначения", "Железнодорожный вокзал", "Центральный рынок",
    "Городская больница", "Аэропорт", "Автобусная остановка",
    "Полицейский участок", "Автосалон", "Аренда транспорта",
    "Мастерская", "Банк", "Магазин одежды", "Выйти", "Аэропорт",
]
CHAT = "Подожди меня у входа."
DRAFT = "Можно заплатить картой?"


def run(width, tick, repetitions):
    with subprocess.Popen(
        [WORKER, ROOT / "models", "ru-en", "offline"],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE,
    ) as worker:
        process = psutil.Process(worker.pid)

        def exchange(lines):
            payload = "".join(line + "\n" for line in lines).encode()
            worker.stdin.write(payload)
            worker.stdin.flush()
            results = []
            for source in lines:
                reply = worker.stdout.readline().decode().rstrip("\r\n")
                while source.startswith("\t") and reply.startswith("\t"):
                    reply = worker.stdout.readline().decode().rstrip("\r\n")
                if not reply or reply.startswith("\t"):
                    raise ValueError("Missing or unexpected worker reply")
                results.append(reply)
            return results

        if worker.stdout.readline().strip() != b"READY":
            raise RuntimeError("Worker failed to load")
        for trial in range(repetitions):
            cache = {}
            start = time.perf_counter()
            pending = list(dict.fromkeys(ROWS))
            first = True
            while pending:
                group = pending[:width]
                del pending[:width]
                ready = time.perf_counter()
                cache.update(zip(group, exchange(group), strict=True))
                time.sleep(tick)
                if first:
                    # Both arrive just after the first group starts.
                    chat = exchange([CHAT])[0]
                    chat_ms = (time.perf_counter() - ready) * 1000
                    time.sleep(tick)
                    draft = exchange(["\t" + DRAFT])[0]
                    draft_ms = (time.perf_counter() - ready) * 1000
                    first = False
            elapsed = (time.perf_counter() - start) * 1000
            peak = process.memory_info().peak_wset / (1024 * 1024)
            yield elapsed, chat_ms, draft_ms, peak, ([cache[row] for row in ROWS], chat, draft)
        worker.stdin.close()
        if worker.wait(timeout=10):
            raise RuntimeError("Worker failed during shutdown")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--runs", type=int, default=20)
    parser.add_argument("--fps", type=int, default=60)
    args = parser.parse_args()
    if args.runs < 1 or args.fps < 1:
        parser.error("Use positive run and frame counts")
    reference = None
    print("width state dialog_median_ms chat_p95_ms draft_p95_ms peak_MiB")
    for width in (1, 2, 4):
        samples = list(run(width, 1 / args.fps, args.runs + 1))
        if reference is None:
            reference = samples[0][-1]
        if any(row[-1] != reference for row in samples):
            raise ValueError("Translation or row order changed")
        for state, group in (("cold", samples[:1]), ("warm", samples[1:])):
            dialog, chat, draft, memory, _ = zip(*group)
            index = math.ceil(len(group) * .95) - 1
            print(width, state, round(statistics.median(dialog), 1),
                  round(sorted(chat)[index], 1), round(sorted(draft)[index], 1),
                  round(max(memory), 1), flush=True)


if __name__ == "__main__":
    main()
