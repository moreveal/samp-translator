"""Score the fixed-target log without loading a model or translating text."""
import json
import math
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]


def lexical(text):
    return re.findall(r"\w+|[^\w\s]", text)


def read():
    rows = {i: row for i, line in enumerate(
        (ROOT / "bench/frozen-holdout.jsonl").read_text(encoding="utf-8").splitlines())
        if (row := json.loads(line))["route"] in ("ru-en", "en-ru")}
    values = {}
    log = (ROOT / "target/goal-contrast.log").read_text(encoding="utf-8")
    assert "test result: ok. 1 passed" in log
    for line in log.splitlines():
        if "CONTRAST\t" not in line:
            continue
        index, source, target, elapsed, scores = line.split("CONTRAST\t")[1].split("\t")
        key = int(index)
        row = rows[key]
        assert key not in values
        assert source == row["source"] and target == row["firefox"][0]
        matrix = json.loads(scores)
        assert len(matrix) == len(lexical(source))
        assert all(len(s) == len(lexical(target)) and all(map(math.isfinite, s)) for s in matrix)
        times = json.loads(elapsed)
        assert len(times) == 3
        values[key] = (row, matrix, times)
    assert values.keys() == rows.keys() and len(values) == 16
    return values


def best(scores):
    peak = max(scores)
    return scores.index(peak) if peak > 0 and scores.count(peak) == 1 else None


def evaluate(cases, mutual):
    tp = fp = fn = exact = empty = total = 0
    failures = []
    for key, (row, matrix, _) in cases.items():
        links = {(i, j) for j, column in enumerate(zip(*matrix, strict=True))
                 if (i := best(column)) is not None and (not mutual or best(matrix[i]) == j)}
        correct = True
        for mark, expected in zip(row["marks"], row["firefox"][1], strict=True):
            gold = set(expected)
            predicted = {j for i, j in links if i in mark}
            tp += len(predicted & gold)
            fp += len(predicted - gold)
            fn += len(gold - predicted)
            correct &= predicted == gold
            empty += not predicted
            total += 1
            if predicted != gold:
                failures.append((key + 1, mark, sorted(predicted), expected))
        exact += correct
    print("mutual" if mutual else "target", "precision", f"{tp}/{tp+fp}",
          "recall", f"{tp}/{tp+fn}", "exact", f"{exact}/{len(cases)}",
          "extra", fp, "empty", f"{empty}/{total}")
    if len(cases) == 16:
        print("line, source, predicted, expected", failures)


if __name__ == "__main__":
    records = read()
    for route in ("ru-en", "en-ru", "all"):
        cases = {i: item for i, item in records.items() if route == "all" or item[0]["route"] == route}
        elapsed = sorted(t / 1000 for _, _, times in cases.values() for t in times)
        print(route, "n", len(elapsed), "p50/p95 ms",
              *(round(elapsed[math.ceil(q * len(elapsed)) - 1], 2) for q in (.5, .95)))
        for mutual in (False, True):
            evaluate(cases, mutual)
