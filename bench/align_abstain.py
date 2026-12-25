"""Offline-only comparison of two masks on the same frozen Q4 features."""
from collections import Counter
import os
from pathlib import Path

os.environ["HF_HUB_OFFLINE"] = "1"

import torch
from transformers import BertTokenizerFast

from frozen_q4 import load, packed
from score_attention import lexical, read_rows


def predictions(model, tokenizer, source, target, marks):
    batch = tokenizer([source, target], is_split_into_words=True, padding=True, return_tensors="pt")
    hidden = model(**batch, output_hidden_states=True).hidden_states[8]
    ids = [[i for i in batch.word_ids(k) if i is not None] for k in range(2)]
    a, b = [hidden[k, 1:len(row)+1] for k, row in enumerate(ids)]
    scores = a @ b.T
    forward = scores.softmax(1)
    reverse = scores.softmax(0)
    baseline = (forward > .001) & (reverse > .001)
    best = (scores == scores.amax(1, keepdim=True)) & (scores == scores.amax(0, keepdim=True))
    candidate = best & (forward >= .80) & (reverse >= .80)

    def project(mask):
        links = {(ids[0][i], ids[1][j]) for i, j in mask.nonzero().tolist()}
        return [{j for i, j in links if i in mark} for mark in marks]

    return project(baseline), project(candidate)


def collisions(groups):
    counts = Counter(j for group in groups for j in group)
    return {j for j, count in counts.items() if count > 1}


def measure(rows, model, tokenizer, engine):
    stats = {name: Counter() for name in ("baseline", "reciprocal")}
    for line, row in enumerate(rows, 1):
        source = lexical(row["source"])
        target, expected = row[engine]
        target = lexical(target)
        masks = predictions(model, tokenizer, source, target, row["marks"])
        veto = collisions(masks[0])
        gold = list(map(set, expected))
        assert all(g and all(0 <= j < len(target) for j in g) for g in gold)
        assert all(m and all(0 <= i < len(source) for i in m) for m in row["marks"])
        for (name, counts), spans in zip(stats.items(), masks, strict=True):
            empty = sum(not span for span in spans)
            show = not empty and not veto
            counts["lines"] += 1
            counts["marks"] += len(spans)
            counts["empty_marks"] += empty
            counts["empty_lines"] += bool(empty)
            counts["raw_merge_lines"] += bool(collisions(spans))
            counts["veto_lines"] += bool(veto)
            counts["gold_merge_lines"] += bool(collisions(gold))
            counts["shown_merges"] += show and bool(collisions(gold))
            counts["raw_exact"] += spans == gold
            counts["shown"] += show
            counts["exact"] += show and spans == gold
            counts["wrong"] += show and spans != gold
            for linked, wanted in zip(spans, gold, strict=True):
                counts["gold"] += len(wanted)
                counts["raw_tp"] += len(linked & wanted)
                counts["raw_pred"] += len(linked)
                if show:
                    counts["tp"] += len(linked & wanted)
                    counts["pred"] += len(linked)
            print(engine, line, row["route"], name, "show" if show else "withheld",
                  "links", list(map(sorted, spans)), "gold", list(map(sorted, gold)))
    for name, counts in stats.items():
        print("summary", engine, name, dict(counts))
    return stats


@torch.inference_mode()
def main():
    torch.set_num_threads(4)
    model = load()
    tokenizer = BertTokenizerFast.from_pretrained(packed, do_lower_case=False, local_files_only=True)
    root = Path(__file__).parent
    diagnostics = read_rows(root / "frozen-pairs.jsonl")
    holdout = read_rows(root / "frozen-holdout.jsonl")
    assert len(diagnostics) == 10 and len(holdout) == 32
    assert not {p["source"] for p in diagnostics}.intersection(p["source"] for p in holdout)
    for engine in ("madlad", "firefox"):
        measure(diagnostics, model, tokenizer, engine)
    stats = measure(holdout, model, tokenizer, "firefox")
    base, strict = stats["baseline"], stats["reciprocal"]
    passed = (strict["shown"] >= .80 * strict["lines"] and strict["exact"] >= base["exact"]
              and strict["wrong"] < base["wrong"] and strict["shown_merges"] == 0)
    print("holdout acceptance", passed)


if __name__ == "__main__":
    main()
