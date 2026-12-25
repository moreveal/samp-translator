"""Evaluate Unicode word boundaries on saved scores. No inference or text edits."""
import json
from collections import Counter
import regex
from contrast import ROOT, best, lexical, read


def groups(text):
    # Join whole matrix columns only when no original token would be split.
    edges = [m.start() for m in regex.finditer(r"\b", text, flags=regex.WORD)]
    spans = list(regex.finditer(r"\w+|[^\w\s]", text))
    assert [m.group() for m in spans] == lexical(text)
    result = []
    for a, b in zip(edges, edges[1:]):
        ids = tuple(i for i, m in enumerate(spans) if a <= m.start() and m.end() <= b)
        if ids:
            result.append(ids)
    assert [i for g in result for i in g] == list(range(len(spans)))
    return result


def compare(case, engine, links):
    total = Counter(lines=1)
    exact = True
    for mark, expected in zip(case["marks"], case[engine][1], strict=True):
        predicted = {j for i, j in links if i in mark}
        total.update(hit=len(predicted.intersection(expected)), extra=len(predicted.difference(expected)),
                     missed=len(set(expected) - predicted), empty=int(not predicted))
        exact &= predicted == set(expected)
    total["exact"] = int(exact)
    return total


def cpu():
    totals = [Counter(), Counter()]
    for case, matrix, _ in read().values():
        dst = case["firefox"][0]
        for total, units in zip(totals, [[(i,) for i in range(len(matrix[0]))], groups(dst)]):
            pooled = [[sum(scores[j] for j in g) / len(g) for g in units] for scores in matrix]
            links = {(i, j) for k, column in enumerate(zip(*pooled, strict=True))
                     if (i := best(column)) is not None and best(pooled[i]) == k
                     for j in units[k]}
            total.update(compare(case, "firefox", links))
    print("CPU mutual original / pooled", *totals)


def gpu():
    rows = json.loads((ROOT / "target/gpu-word-links.json").read_text())
    totals = {}
    for row in rows:
        fixture, engine = row["fixture"], row["engine"]
        path = ROOT / f"bench/frozen-{fixture}.jsonl"
        case = json.loads(path.read_text(encoding="utf-8").splitlines()[row["index"]])
        units = groups(case[engine][0])
        for method in ["mutual", "reverse"]:
            links = row["links"][method]
            projected = set()
            for group in units:
                sources = {i for i, j in links if j in group}
                if len(group) == 1 or len(sources) == 1:
                    projected.update((i, j) for i in sources for j in group)
            key = fixture, engine, method
            raw, whole = totals.setdefault(key, (Counter(), Counter()))
            raw.update(compare(case, engine, links))
            whole.update(compare(case, engine, projected))
    for key, counts in totals.items():
        print(*key, "original / projected", *counts)


if __name__ == "__main__":
    cpu()
    gpu()
