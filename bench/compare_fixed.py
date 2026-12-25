"""Compare two aligners on identical frozen strings. No translation or model calls."""
from collections import Counter, defaultdict
import json
import math
from statistics import median

from delta import ROOT, best, links, read, score
from export_replay import marked, spans
from word_boundaries import groups

BENCH = ROOT / "bench"
COLORS = (b"{AA0000}", b"{00AA00}")


def project(target, pairs):
    result = set()
    for group in groups(target):
        sources = {i for i, j in pairs if j in group}
        if len(sources) == 1:
            result.update((i, j) for i in sources for j in group)
    return result


def paint(text, marks):
    colors = {i: color for mark, color in zip(marks, COLORS, strict=True) for i in mark}
    assert len(colors) == sum(map(len, marks))
    assert set(colors) <= set(range(len(spans(text))))
    return marked(text, spans(text), colors)


def main():
    cpu = read("direct")
    gpu = {}
    for row in json.loads((ROOT / "target/gpu-word-links.json").read_text()):
        if row["fixture"] == "direct":
            key = row["engine"], row["index"]
            assert key not in gpu
            gpu[key] = row
    cases = [json.loads(s) for s in (BENCH / "frozen-direct.jsonl").read_text(encoding="utf-8").splitlines()]
    assert len(cases) == len({c["source"] for c in cases}) == 20
    counts = defaultdict(Counter)
    times = defaultdict(list)
    replay = []
    review = ["id\tsource\texpected\tCPU\tGPU"]
    for engine in ("firefox", "madlad"):
        for n, case in enumerate(cases):
            route = case["route"]
            src, dst, ms, f = cpu[engine, n, route]
            back = cpu[engine, n, "-".join(reversed(route.split("-")))]
            row = gpu.pop((engine, n))
            assert src == case["source"] == row["source"] == back[1]
            assert dst == case[engine][0] == row["target"] == back[0]
            assert route == row["route"]
            a, b = spans(src), spans(dst)
            source = paint(src, case["marks"])
            name = f"direct/{engine}/{n+1}"
            line = [name, source, paint(dst, case[engine][1])]
            times["CPU"].append(ms)
            times["GPU"].append(row["times"][1])
            for mode, raw in [("CPU", {(i, j) for i, j in links(f) if best(f[i]) == j}),
                              ("GPU", set(map(tuple, row["links"]["mutual"])))]:
                assert all(0 <= i < len(a) and 0 <= j < len(b) for i, j in raw)
                assert len(raw) == len({j for i, j in raw})
                pairs = project(dst, raw)
                for stage, edges in [("raw", raw), ("whole", pairs)]:
                    result = score(case, engine, edges)
                    for category in (engine, "all"):
                        counts[category, mode, stage].update(result)
                painted = paint(dst, [{j for i, j in pairs if i in mark} for mark in case["marks"]])
                line.append(painted)
                offsets = " ".join(f"{a[i][0]}:{a[i][1]}:{b[j][0]}:{b[j][1]}" for i, j in sorted(pairs))
                replay.append("\t".join((name + "/" + mode, src, dst, source, painted, offsets or "-")))
            review.append("\t".join(line))
    assert not gpu
    for key, c in sorted(counts.items()):
        print(*key, dict(c))
    for mode, samples in times.items():
        print(mode, "median / p95 ms", round(median(samples), 2),
              round(sorted(samples)[math.ceil(.95 * len(samples)) - 1], 2))
    for file, lines in [("paired-replay.tsv", replay), ("paired-review.tsv", review)]:
        (BENCH / file).write_text("\n".join(lines) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
