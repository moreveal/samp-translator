"""Replay authored mini-dialogs through the two installed single-line engines."""
import argparse
from pathlib import Path
import statistics
import subprocess
import time


# The first column describes the scene for the reviewer. Each item on
# the wire is a separate utterance. No live chat or participant data.
CASES = [
    ("Where is the car?", "I can see it.", "feminine"),
    ("Where is the entrance?", "I can see it.", "masculine"),
    ("Did you find the station?", "I didn't find it.", "feminine"),
    ("Did you find the bank?", "I didn't find it.", "masculine"),
    ("Did you lock the door?", "I locked it.", "feminine"),
    ("Did you lock the garage?", "I locked it.", "masculine"),
    ("Can I take the bag?", "Don't take it.", "feminine"),
    ("Can I take the key?", "Don't take it.", "masculine"),
    ("Where are you?", "At the main entrance.", "location"),
    ("How much do I owe you?", "Nothing yet.", "negation"),
    ("Should I turn left?", "No, turn right.", "negation"),
    ("How many tickets?", "Two, please.", "quantity"),
]


def replay(worker, root, gpu):
    pair = "madlad" if gpu else "en-ru"
    with subprocess.Popen(
        [worker, root, pair, "offline"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        encoding="utf-8", text=True,
    ) as process:
        if gpu:
            process.stdin.write("START\n")
            process.stdin.flush()
        for line in process.stdout:
            if line.strip() == "READY":
                break
            if line.startswith("ERROR "):
                raise RuntimeError(line.strip())
        else:
            raise RuntimeError("Worker closed during start")

        def translate(text):
            start = time.perf_counter_ns()
            process.stdin.write(("ru\t0\t" if gpu else "") + text + "\n")
            process.stdin.flush()
            answer = process.stdout.readline().rstrip("\r\n")
            if not answer or answer.startswith(("ERROR ", "\t")):
                raise RuntimeError("Expected one final result")
            return answer, (time.perf_counter_ns() - start) / 1e6

        translate("Where is the station?")
        elapsed = []
        seen = {}
        for index, (prior, current, _) in enumerate(CASES):
            translate(prior)
            answer, _ = translate(current)
            print(index + 1, pair, answer)
            if seen.setdefault(current, answer) != answer:
                raise ValueError("Unstable output after changing the previous sentence")
        for _ in range(5):
            for prior, current, _ in CASES:
                translate(prior)
                answer, duration = translate(current)
                if seen[current] != answer:
                    raise ValueError("Unstable replay")
                elapsed.append(duration)
        process.stdin.close()
        if process.wait(timeout=20):
            raise RuntimeError("Worker failed at shutdown")
        print(pair, "n", len(elapsed), "median_ms", round(statistics.median(elapsed), 2),
              "p95_ms", round(sorted(elapsed)[56], 2))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--gpu-root", type=Path)
    options = parser.parse_args()
    target = Path(__file__).resolve().parents[1] / "target"
    binary = target / "x86_64-pc-windows-msvc/release/samp-worker.exe"
    replay(binary, target / "models", False)
    if options.gpu_root:
        replay(binary, options.gpu_root.resolve() / "models", True)
