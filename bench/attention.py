"""Offline lab only. Run from repository root with the probe build."""
import ctypes as c
import json
import os
from pathlib import Path
import statistics
import struct
import time

import psutil
import sentencepiece as spm

cases = [
    ("ru-en", "Красную| машину купил |Алексей|."),
    ("ru-en", "Вам |запрещено| использовать эту команду."),
    ("ru-en", "Я |не| согласен."),
    ("ru-en", "Выключи| его."),
    ("ru-en", "Открой |дверь| и закрой |дверь|."),
    ("ru-en", "Возьми |2| билета."),
    ("en-ru", "Please |turn off| the lights."),
    ("en-ru", "I need |21| tickets"),
    ("ru-ko", "Я |не| согласен."),
    ("ko-ru", "문을 |닫아| 주세요."),
]


def probe():
    lab = Path("target/audit2").resolve()
    os.chdir("target/gpu-lab/models/madlad-v1")
    directory = os.add_dll_directory(os.getcwd())
    c.windll.kernel32.SetErrorMode(3)
    libraries = [c.CDLL(str(Path(name).resolve())) for name in
                 ("cudart64_12.dll", "cublasLt64_12.dll", "cublas64_12.dll",
                  "libiomp5md.dll", "ctranslate2.dll")]
    lib = c.CDLL(str(lab / "probe.dll"))
    processor = spm.SentencePieceProcessor(model_file="spiece.model")
    start = time.perf_counter()
    lib.init_model.restype = c.c_bool
    lib.infer.restype = c.c_bool
    if not lib.init_model():
        raise RuntimeError("CUDA initialization failed")
    print("load ms", round(1000 * (time.perf_counter() - start)))
    process = psutil.Process()
    with (lab / "attention.jsonl").open("w", encoding="utf8") as file:
        for route, source in cases:
            tokens = processor.encode("<2" + route[-2:] + "> " + source.replace("|", ""), out_type=str) + ["</s>"]
            data = ("\0".join(tokens) + "\0").encode()
            rows, words = [], []

            @c.CFUNCTYPE(None, c.c_void_p, c.c_void_p, c.c_size_t, c.c_bool)
            def emit(_, ptr, size, attention):
                buf = c.string_at(ptr, size)
                if attention:
                    rows.append(struct.unpack(f"{size // 4}f", buf))
                else:
                    words.append(buf.decode())

            for attention in (False, True):
                times = []
                for i in range(6):
                    rows.clear()
                    words.clear()
                    start = time.perf_counter()
                    ok = lib.infer(data, c.c_size_t(len(data)), None, emit, c.c_bool(attention))
                    times.append(round(1000 * (time.perf_counter() - start), 2))
                    if not ok:
                        break
                result = processor.decode(words)
                print(route, attention, result, len(tokens), len(words), len(rows),
                      len(rows[0]) if rows else 0, statistics.median(times))
                print(json.dumps(dict(route=route, source=source, attention=attention,
                                      ok=ok, tokens=tokens, words=words, result=result, rows=rows,
                                      ms=times, rss=process.memory_info().rss), ensure_ascii=False),
                      file=file, flush=True)
    directory.close()


if __name__ == "__main__":
    probe()
