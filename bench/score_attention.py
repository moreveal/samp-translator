"""Score frozen text pairs without translation internals. Run once per aligner."""
import argparse
from collections import Counter
import json
import math
from pathlib import Path
import re
import time

import psutil
import torch
from simalign import SentenceAligner
from transformers import BertModel, BertTokenizerFast

root = Path("target/audit2")


def lexical(text):
    return re.findall(r"\w+|[^\w\s]", text)


def awesome(method):
    if method == "q4":
        from frozen_q4 import load, packed
        path, model = packed, load()
    else:
        path = root / "awesome-align-with-co"
        model = BertModel.from_pretrained(path, add_pooling_layer=False, weights_only=True).eval()
    if method == "compact":
        # Only layer 8 feeds the alignment head. The last four layers are dead work.
        from torch.ao.quantization import float_qparams_weight_only_qconfig, default_dynamic_qconfig
        model.encoder.layer = model.encoder.layer[:8]
        model = torch.ao.quantization.quantize_dynamic(
            model, {torch.nn.Linear: default_dynamic_qconfig,
                    torch.nn.Embedding: float_qparams_weight_only_qconfig}, inplace=True)
    tokenizer = BertTokenizerFast.from_pretrained(path, do_lower_case=False)

    def align(src, dst):
        batch = tokenizer([src, dst], is_split_into_words=True, padding=True, return_tensors="pt")
        hidden = model(**batch, output_hidden_states=True).hidden_states[8]
        ids = [[i for i in batch.word_ids(k) if i is not None] for k in range(2)]
        a, b = [hidden[k, 1:len(row)+1] for k, row in enumerate(ids)]
        scores = a @ b.T
        mutual = (scores.softmax(0) > .001) & (scores.softmax(1) > .001)
        return {(ids[0][i], ids[1][j]) for i, j in mutual.nonzero().tolist()}
    return align


def simalign():
    engine = SentenceAligner(model=str(root / "bert-base-multilingual-cased"), matching_methods="a")
    return lambda src, dst: engine.get_word_aligns(src, dst)["inter"]


def percentiles(times):
    ordered = sorted(times)
    return [round(ordered[math.ceil(q*len(times))-1], 2) for q in (.5, .95)]


def read_rows(path):
    return [json.loads(line) for line in path.read_text(encoding="utf8").splitlines()]


def check_captures(pairs):
    rows = read_rows(root / "attention.jsonl")
    firefox = read_rows(root / "firefox.jsonl")
    for plain, record, cpu, pair in zip(rows[::2], rows[1::2], firefox, pairs, strict=True):
        assert plain["route"] == record["route"] == cpu["route"] == pair["route"]
        assert plain["source"].replace("|", "") == record["source"].replace("|", "") == cpu["source"] == pair["source"]
        assert plain["result"] == record["result"] == pair["madlad"][0]
        assert cpu["result"] == pair["firefox"][0]
        assert len(record["rows"]) == len(record["words"])
        for row in record["rows"]:
            assert len(row) == len(record["tokens"]) and abs(sum(row)-1) < .01
            assert row.index(max(row)) == 0 and record["tokens"][0] == "▁"
    for name, group in (("madlad", rows[::2]), ("attention", rows[1::2]), ("firefox", firefox)):
        print(name, "translation ms", percentiles([ms for r in group for ms in r["ms"][1:]]))


def evaluate(align, pairs, engine):
    tp = fp = fn = exact = empty = total = 0
    times = []
    routes = Counter()
    for pair in pairs:
        source = lexical(pair["source"])
        target, expected = pair[engine]
        dst = lexical(target)
        for _ in range(3):
            start = time.perf_counter()
            links = align(source, dst)
            times.append((time.perf_counter()-start)*1000)
        correct = True
        for mark, gold in zip(pair["marks"], expected, strict=True):
            assert all(i < len(source) for i in mark) and all(j < len(dst) for j in gold)
            predicted = {j for i, j in links if i in mark}
            tp += len(predicted.intersection(gold))
            fp += len(predicted.difference(gold))
            fn += len(set(gold)-predicted)
            correct &= predicted == set(gold)
            empty += not predicted
            total += 1
        exact += correct
        routes[pair["route"]] += correct
        print(engine, target, sorted(links))
    print(engine, "exact by route", dict(routes))
    print(engine, dict(tp=tp, fp=fp, fn=fn, exact=exact, empty=empty, marks=total,
                       ms=percentiles(times)))


@torch.inference_mode()
def run():
    parser = argparse.ArgumentParser()
    parser.add_argument("method", choices=("simalign", "awesome", "compact", "q4", "verify"))
    parser.add_argument("--holdout", action="store_true")
    args = parser.parse_args()
    original = read_rows(Path(__file__).with_name("frozen-pairs.jsonl"))
    if args.holdout:
        pairs = read_rows(Path(__file__).with_name("frozen-holdout.jsonl"))
        assert not {p["source"] for p in pairs} & {p["source"] for p in original}
    else:
        pairs = original
    if args.method == "verify":
        if args.holdout:
            firefox = read_rows(root / "firefox-holdout.jsonl")
            for record, pair in zip(firefox, pairs, strict=True):
                assert record["route"] == pair["route"]
                assert record["source"] == pair["source"]
                assert record["result"] == pair["firefox"][0]
            print("firefox translation ms", percentiles([ms for r in firefox for ms in r["ms"][1:]]))
        else:
            check_captures(pairs)
        return
    torch.set_num_threads(4)
    process = psutil.Process()
    before = process.memory_info().rss
    start = time.perf_counter()
    align = simalign() if args.method == "simalign" else awesome(args.method)
    print(args.method, "load ms", round((time.perf_counter()-start)*1000))
    align(["Open"], ["Открой"])
    for engine in (("firefox",) if args.holdout else ("madlad", "firefox")):
        evaluate(align, pairs, engine)
    mem = process.memory_info()
    print("RSS baseline, final, peak MiB", *[round(n/2**20) for n in (before, mem.rss, mem.peak_wset)])


if __name__ == "__main__":
    run()
