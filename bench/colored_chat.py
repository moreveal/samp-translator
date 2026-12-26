"""Compare offline color transfer on fixed CPU and GPU translations."""
from collections import Counter
import csv
from statistics import median

from color_links import ROOT, TARGET, run
from color_score import reference, score


def replay(name):
    print(name, flush=True)
    samples = {"ru": [], "en": []}
    gold = {mode: {"ru-en": {}, "en-ru": {}} for mode in ("offline", "cuda")}
    with (ROOT / "bench" / name).open(encoding="utf-8") as file:
        for route, fields, cpu, gpu in csv.reader(file, delimiter="\t"):
            labels = reference(cpu)[1].keys()
            assert labels == reference(gpu)[1].keys()
            samples[route[:2]].append((fields, ",".join(sorted(labels))))
            gold["offline"][route][fields] = cpu
            gold["cuda"][route][fields] = gpu
    log = TARGET / name
    with log.open("w", encoding="utf-8", newline="") as file:
        writer = csv.writer(file, delimiter="\t")
        writer.writerow("mode pair input highlights plain plain_ms links link_ms status".split())
        for route in gold["offline"]:
            run("offline", [route], writer, samples)
        run("cuda", list(gold["cuda"]), writer, samples)
    with log.open(encoding="utf-8", newline="") as file:
        rows = list(csv.DictReader(file, delimiter="\t"))
    for mode, targets in gold.items():
        counts = Counter()
        subset = [r for r in rows if r["mode"] == mode]
        for row in subset:
            expected = targets[row["pair"]][row["input"]]
            if row["plain"] != reference(expected)[0]:
                raise ValueError(f"Review changed wording for {mode} {row['input']}")
            # A refused alignment leaves the exact plain target unhighlighted.
            if not row["links"]:
                row["links"] = "32:" + row["plain"]
            score(row, counts, targets)
        print(mode, dict(counts))
        for field in ("plain_ms", "link_ms"):
            values = sorted(float(r[field]) for r in subset)
            print(field, "median / p95", round(median(values), 2), values[(95 * len(values)-1)//100])


if __name__ == "__main__":
    replay("colored-chat.tsv")
    replay("colored-chat-holdout.tsv")
