"""Compare authored spans with shorter attention groups on frozen Firefox replies."""
from collections import Counter
import json
from pathlib import Path
import re
from subprocess import PIPE, Popen
from time import perf_counter_ns

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "target"
WORKER = OUT / "x86_64-pc-windows-msvc/release/samp-worker.exe"
WORDS = re.compile(r"\w+|[^\w\s]")


def groups(source, marks, split):
    # Source ownership comes only from the authored marks. The alternative
    # changes the size of the attention sum, keeping the model input identical.
    runs = []
    for i, word in enumerate(WORDS.finditer(source)):
        role = tuple(j for j, mark in enumerate(marks) if i in mark)
        if not runs or split or role != runs[-1][1]:
            runs.append((word.start(), role))
    parts = [source[start:end] for (start, _), end in
             zip(runs, [r[0] for r in runs[1:]] + [len(source)])]
    assert len(parts) <= 32 and "".join(parts) == source
    return parts, [r[1] for r in runs]


def align(worker, case, split):
    parts, owners = groups(case["source"], case["marks"], split)
    start = perf_counter_ns()
    worker.stdin.write("\x1e" + "\x1f".join(parts) + "\n")
    worker.stdin.flush()
    reply = worker.stdout.readline()
    ms = round((perf_counter_ns() - start) / 1e6, 3)
    if not reply:
        raise RuntimeError("Worker closed")
    text, spans = "", []
    for run in reply.rstrip("\r\n").split("\x1f") if reply.strip() else ():
        index, value = run.split(":", 1)
        text += value
        spans.extend([owners[int(index)]] * len(value))
    target, expected = case["firefox"]
    gold = {(j, i) for j, indices in enumerate(expected) for i in indices}
    found = set()
    status = "empty" if not text else "different" if text != target else "ok"
    if status == "ok":
        for i, match in enumerate(WORDS.finditer(target)):
            roles = spans[match.start():match.end()]
            if len(set(roles)) == 1:
                found.update((j, i) for j in roles[0])
            elif any(roles):
                # A partially highlighted word cannot count as a full match.
                found.add((-1, i))
    return dict(status=status, ms=ms, exact=found == gold, correct=len(found & gold),
                missed=len(gold - found), extra=len(found - gold), links=sorted(found))


def main():
    rows = [json.loads(s) for s in (ROOT / "bench/frozen-holdout.jsonl").read_text(encoding="utf-8").splitlines()]
    results = []
    for pair in sorted({r["route"] for r in rows}):
        with Popen([WORKER, OUT / "models", pair, "offline"], stdin=PIPE, stdout=PIPE,
                   text=True, encoding="utf-8") as worker:
            if not any(s.strip() == "READY" for s in worker.stdout):
                raise RuntimeError(pair)
            for i, case in enumerate(rows):
                if case["route"] != pair:
                    continue
                for split in (bool(i % 2), not bool(i % 2)):
                    results.append(dict(id=i, pair=pair, split=split, **align(worker, case, split)))
            worker.stdin.close()
            assert worker.wait(timeout=10) == 0
    assert len(results) == 64
    (OUT / "attention-groups.json").write_text(json.dumps(results, indent=2))
    for split in [False, True]:
        group = [r for r in results if r["split"] == split]
        print("split", split, Counter(r["status"] for r in group),
              {k:sum(r[k] for r in group) for k in ("exact","correct","missed","extra")},
              "p95 ms", sorted(r["ms"] for r in group)[30])


if __name__ == "__main__":
    main()
