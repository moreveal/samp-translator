"""Evaluate saved fixed-target scores for two translators without generating any text."""
from collections import Counter
import json
import math
from statistics import median
from contrast import ROOT, lexical, best


def read(suite="holdout"):
    rows = {}
    log = (ROOT / "target/goal-delta.log").read_text(encoding="utf-8")
    assert "test contrast_test::fixed_target_delta ... ok" in log
    for line in log.splitlines():
        if "DELTA\t" not in line:
            continue
        series, model, key, route, a, b, us, values = line.split("DELTA\t")[1].split("\t")
        if series != suite:
            continue
        key = model, int(key), route
        matrix = json.loads(values)
        assert len(matrix) == len(lexical(a))
        assert all(len(row) == len(lexical(b)) and all(map(math.isfinite, row)) for row in matrix)
        assert key not in rows
        rows[key] = (a, b, int(us) / 1000, matrix)
    assert len(rows) == (80 if suite == "direct" else 64)
    return rows


def links(matrix):
    return {(i, j) for j, values in enumerate(zip(*matrix, strict=True))
            if (i := best(values)) is not None}


def score(case, model, pairs):
    counts = Counter(lines=1)
    exact = True
    for mark, expected in zip(case["marks"], case[model][1], strict=True):
        predicted = {j for i, j in pairs if i in mark}
        counts.update(hit=len(predicted.intersection(expected)), extra=len(predicted.difference(expected)),
                      missed=len(set(expected) - predicted), empty=int(not predicted))
        exact &= predicted == set(expected)
    counts["exact"] = int(exact)
    return counts


def report(rows, model, fixture):
    totals = {m: Counter() for m in ("forward", "reverse", "mutual", "reciprocal")}
    times = []
    for i, line in enumerate((ROOT / "bench" / fixture).read_text(encoding="utf-8").splitlines()):
        case = json.loads(line)
        route = case["route"]
        if route not in ("ru-en", "en-ru"):
            continue
        x, y = route.split("-")
        a, b, ms, f = rows[model, i, route]
        c, d, back, r = rows[model, i, f"{y}-{x}"]
        assert a == d == case["source"] and b == c == case[model][0]
        times.append((ms, ms + back))
        forward = links(f)
        reverse = {(i, j) for j, i in links(r)}
        mutual = {(i, j) for i, j in forward if best(f[i]) == j}
        for method, pairs in zip(totals, [forward, reverse, mutual, forward & reverse], strict=True):
            totals[method].update(score(case, model, pairs))
    assert len(times) == 16
    for key, counts in totals.items():
        print(model, key, dict(counts))
    for mode, samples in zip(["one", "both"], zip(*times)):
        print(mode, "median / p95 ms", round(median(samples), 2),
              round(sorted(samples)[math.ceil(.95 * len(samples)) - 1], 2))


if __name__ == "__main__":
    data = read()
    report(data, "firefox", "frozen-holdout.jsonl")
    report(data, "madlad", "frozen-madlad.jsonl")
