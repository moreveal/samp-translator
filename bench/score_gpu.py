"""Score frozen bilingual pairs on MADLAD CUDA without generating any translation."""
import ctypes as c
from collections import Counter
import json
import math
import os
from pathlib import Path
import re
from statistics import median
import subprocess
from time import perf_counter

import psutil
import sentencepiece as spm

ROOT = Path(__file__).resolve().parents[1]
LAB = ROOT / "target"
WORDS = re.compile(r"\w+|[^\w\s]")
MIN_GAIN = 0.1  # fixed before evaluation, natural log probability


def init():
    os.chdir(LAB / "gpu-lab/models/madlad-v1")
    directory = os.add_dll_directory(os.getcwd())
    libraries = [c.CDLL(str(Path(name).resolve())) for name in
                 ("cudart64_12.dll", "cublasLt64_12.dll", "cublas64_12.dll",
                  "libiomp5md.dll", "ctranslate2.dll")]
    lib = c.CDLL(os.environ.get("SAMP_BRIDGE", str(LAB / "gpu-cache/score_gpu.dll")))
    lib.init_model.restype = lib.score_pairs.restype = c.c_bool
    lib.score_pairs.argtypes = [c.POINTER(c.c_char_p), c.c_size_t, c.c_char_p,
                               c.POINTER(c.c_float), c.c_size_t]
    if not lib.init_model():
        raise RuntimeError("CUDA initialization failed")
    return directory, libraries, lib, spm.SentencePieceProcessor(model_file="spiece.model")


def packed(tokens):
    assert all(t and "\x1f" not in t and "\0" not in t for t in tokens)
    return "\x1f".join(tokens).encode()


def matrix(lib, sp, lang, src, dst):
    # A row removes one source item. All targets are identical and scored in
    # a single batch. Each token is checked against the exact target in C++.
    prefix = f"<2{lang}> "
    def encode(text):
        return packed(sp.encode(prefix + text, out_type=str) + ["</s>"])
    inputs = [encode(src)]
    for word in WORDS.finditer(src):
        inputs.append(encode(src[:word.start()] + src[word.end():]))
    encoded = sp.encode(dst, out_type="immutable_proto")
    pieces = list(encoded.pieces)
    target = [p.piece for p in pieces]
    if sp.decode(target) != dst:
        raise ValueError(f"Target normalization changed {dst!r}")
    width = len(target)
    scores = (c.c_float * (width * len(inputs)))()
    if not lib.score_pairs((c.c_char_p * len(inputs))(*inputs), len(inputs), packed(target), scores, width):
        raise RuntimeError(f"Scoring failed for {lang} with {len(inputs)} rows and {width} tokens")
    spans = []
    for word in WORDS.finditer(dst):
        ids = [i for i, p in enumerate(pieces)
               if p.begin < word.end() and p.end > word.start()]
        spans.append(ids)
    return [[sum(scores[i] - scores[r * width + i] for i in ids) / max(len(ids), 1)
             for ids in spans] for r in range(1, len(inputs))]


def strongest(rows):
    for j, column in enumerate(zip(*rows, strict=True)):
        value = max(column)
        if value > MIN_GAIN and column.count(value) == 1:
            yield column.index(value), j


def measure(links, case, engine):
    counts = Counter(lines=1)
    exact = True
    for mark, truth in zip(case["marks"], case[engine][1], strict=True):
        predicted = {j for i, j in links if i in mark}
        counts.update(correct=len(predicted.intersection(truth)), extra=len(predicted.difference(truth)),
                      missed=len(set(truth) - predicted), empty=int(not predicted))
        exact &= predicted == set(truth)
    counts["exact"] = int(exact)
    return counts


def vram():
    return subprocess.check_output(["nvidia-smi", "--query-gpu=memory.used",
                                    "--format=csv,noheader,nounits"], text=True).strip()


def main():
    before = vram()
    start = perf_counter()
    directory, libraries, lib, sp = init()
    import atexit
    lib.release_model.restype = None
    atexit.register(lib.release_model)
    print("load ms", round((perf_counter() - start) * 1000), flush=True)
    matrix(lib, sp, "en", "Проверка.", "Test.")
    print("device MiB before / warm", before, vram(), flush=True)
    records = []
    for fixture, engine in [("pairs", "firefox"), ("pairs", "madlad"), ("holdout", "firefox"), ("madlad", "madlad"),
                            ("direct", "firefox"), ("direct", "madlad")]:
        cases = (ROOT / f"bench/frozen-{fixture}.jsonl").read_text(encoding="utf-8").splitlines()
        totals = {k: Counter() for k in ["forward", "reverse", "mutual", "sum"]}
        times = []
        for idx, line in enumerate(cases):
            case = json.loads(line)
            src, dst = case["source"], case[engine][0]
            a, b = case["route"].split("-")
            start = perf_counter()
            f = matrix(lib, sp, b, src, dst)
            middle = perf_counter()
            r = matrix(lib, sp, a, dst, src)
            times.append(((middle-start)*1000, (perf_counter()-start)*1000))
            forward = set(strongest(f))
            reverse = {(i, j) for j, i in strongest(r)}
            avg = [[(value + r[j][i]) / 2 for j, value in enumerate(row)] for i, row in enumerate(f)]
            links = dict(forward=forward, reverse=reverse, mutual=forward & reverse, sum=set(strongest(avg)))
            for key, pairs in links.items():
                totals[key].update(measure(pairs, case, engine))
            records.append(dict(fixture=fixture, engine=engine, index=idx, times=times[-1],
                                route=case["route"], source=src, target=dst,
                                links={k: sorted(v) for k, v in links.items()}))
        for key, counts in totals.items():
            print(fixture, engine, key, dict(counts))
        for method, samples in zip(["forward", "both"], zip(*times)):
            print(method, "median / p95 ms", round(median(samples), 2),
                  round(sorted(samples)[math.ceil(.95 * len(samples))-1], 2))
    (LAB / "gpu-word-links.json").write_text(json.dumps(records, indent=2))
    print("peak working set MiB", round(psutil.Process().memory_info().peak_wset/2**20),
          "device MiB after", vram())


if __name__ == "__main__":
    main()
