"""Export fixed byte links for the ASI presentation replay. No model needed."""
import json
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]
WORDS = re.compile(r"\w+|[^\w\s]")


def spans(text):
    return [(len(text[:w.start()].encode()), len(text[:w.end()].encode()))
            for w in WORDS.finditer(text)]


def marked(text, ranges, colors):
    data = text.encode()
    out, offset, current = b"", 0, None
    for i, (start, end) in enumerate(ranges):
        color = colors.get(i)
        if current is not None and (start > offset or color != current):
            out += b"{123456}"
            current = None
        out += data[offset:start]
        if color != current:
            out += color
            current = color
        out += data[start:end]
        offset = end
    if current is not None and offset < len(data):
        out += b"{123456}"
    return (out + data[offset:]).decode()


def export():
    for row in json.loads((ROOT / "target/gpu-word-links.json").read_text()):
        fixture, engine, index = row["fixture"], row["engine"], row["index"]
        if fixture == "direct":
            continue  # scored by compare_fixed.py against the same CPU pairs
        lines = (ROOT / f"bench/frozen-{fixture}.jsonl").read_text(encoding="utf-8").splitlines()
        case = json.loads(lines[index])
        src, dst = case["source"], case[engine][0]
        a, b = spans(src), spans(dst)
        links = row["links"]["mutual"]
        assert len({j for i, j in links}) == len(links)
        colors = {i: color for mark, color in zip(case["marks"], [b"{AA0000}", b"{00AA00}"])
                  for i in mark}
        target = {j: colors[i] for i, j in links if i in colors}
        edges = " ".join(f"{a[i][0]}:{a[i][1]}:{b[j][0]}:{b[j][1]}" for i, j in links)
        yield "\t".join((f"{fixture}/{engine}/{index}", src, dst, marked(src, a, colors),
                         marked(dst, b, target), edges or "-"))


if __name__ == "__main__":
    (ROOT / "bench/score-replay.tsv").write_text("\n".join(export()) + "\n", encoding="utf-8")
