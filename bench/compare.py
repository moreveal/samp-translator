"""Offline comparison. Each invocation loads one model in a new process."""
from pathlib import Path
import math, os, sys, statistics, time
import psutil

name, device = sys.argv[1:3]
if device == "cuda":
    for lib in ("cublas","cuda_runtime"):
        folder = Path(sys.prefix)/"Lib/site-packages/nvidia"/lib/"bin"
        os.environ["PATH"] = str(folder) + os.pathsep + os.environ["PATH"]
    import pynvml as nv
    nv.nvmlInit()
    gpu=nv.nvmlDeviceGetHandleByIndex(0)
    def used():
        return nv.nvmlDeviceGetMemoryInfo(gpu).used/2**20
    initial=used()

import ctranslate2 as ct
import sentencepiece as sp
files={"opus":"source.spm","m2m":"spm.128k.model","nllb":"sentencepiece.bpe.model","madlad":"spiece.model"}
root=Path("target")/name
cases=[line.partition("\t")[0] for group in ("rp","unseen") for line in Path(f"bench/{group}.tsv").read_text(encoding="utf8").splitlines()]
start=time.perf_counter()
src=sp.SentencePieceProcessor(model_file=str(root/files[name]))
dst=sp.SentencePieceProcessor(model_file=str(root/"target.spm")) if name=="opus" else src
model=ct.Translator(str(root),device=device,compute_type="int8_float16" if device=="cuda" else "int8",intra_threads=2)
def translate(text):
    prefix=[]
    pieces=src.encode(("<2en> " if name=="madlad" else "")+text,out_type=str)
    if name=="m2m":
        pieces=["__ru__"]+pieces # EOS supplied by this conversion
        prefix=["__en__"]
    elif name=="nllb":
        pieces=["rus_Cyrl"]+pieces+["</s>"]
        prefix=["eng_Latn"]
    else:
        pieces.append("</s>")
    out=model.translate_batch([pieces],target_prefix=[prefix],beam_size=1,max_decoding_length=64)[0].hypotheses[0]
    assert out[:len(prefix)]==prefix
    return dst.decode(out[len(prefix):])
print(name,model.compute_type,translate("Где можно арендовать машину?"),"cold ms",round(1000*(time.perf_counter()-start)),flush=True)
lat=[]
for rep in range(3):
    results=[]
    for source in cases:
        start=time.perf_counter()
        results.append(translate(source))
        lat.append(1000*(time.perf_counter()-start))
    Path(f"target/{name}-{device}.txt").write_text("\n".join(results),encoding="utf8")
print("p50/p95 ms, peak RAM MiB, GPU delta MiB, disk MiB",round(statistics.median(lat),2),round(sorted(lat)[math.ceil(.95*len(lat))-1],2),round(psutil.Process().memory_info().peak_wset/2**20),round(used()-initial) if device=="cuda" else "-",round(sum(p.stat().st_size for p in root.iterdir())/2**20))
