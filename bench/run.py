"""Offline lab only. Run from repository root with path to Firefox model cache."""
from pathlib import Path
import os, math, subprocess, sys, time, statistics, psutil

split=os.getenv("SAMP_SPLIT","rp")
cases = [line.split("\t")[0] for line in Path(f"bench/{split}.tsv").read_text(encoding="utf8").splitlines()]
exe = "target/x86_64-pc-windows-msvc/release/samp-worker.exe"
def run(name, translate, pid=None):
    latencies = []
    translate("Проверка связи.")
    for _ in range(3):
        output = []
        for source in cases:
            start = time.perf_counter()
            output.append(translate(source))
            latencies.append((time.perf_counter()-start)*1000)
    Path(f"target/{split}-{name}.txt").write_text("\n".join(output),encoding="utf8")
    print(name, "median/p95 ms, peak process MiB", round(statistics.median(latencies),2),
          round(sorted(latencies)[math.ceil(.95*len(latencies))-1],2),round(psutil.Process(pid).memory_info().peak_wset/2**20,1))

for mode in sys.argv[2:] or ["fast","beam3"]:
    with subprocess.Popen([exe,sys.argv[1],"ru-en",mode],stdin=subprocess.PIPE,stdout=subprocess.PIPE,
                          text=True,encoding="utf8") as child:
        assert child.stdout.readline().strip()=="READY"
        def fx(source):
            print(source,file=child.stdin,flush=True)
            return child.stdout.readline().strip()
        run(mode,fx,child.pid)
        child.stdin.close()

if not sys.argv[2:] and Path("target/opus/model.bin").exists():
    import ctranslate2 as ct
    import sentencepiece as sp
    src=sp.SentencePieceProcessor(model_file="target/opus/source.spm")
    dst=sp.SentencePieceProcessor(model_file="target/opus/target.spm")
    model=ct.Translator("target/opus",device="cpu",compute_type="int8",intra_threads=2)
    for beam in [1,4]:
        def opus(source):
            ids=src.encode(source,out_type=str)+["</s>"]
            return dst.decode(model.translate_batch([ids],beam_size=beam,max_decoding_length=64)[0].hypotheses[0])
        run(f"opus{beam}",opus)
