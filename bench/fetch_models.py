"""Download pinned CT2 model data only into the local lab."""
import hashlib, json, subprocess, concurrent.futures
from pathlib import Path
models = {
"nllb": ("JustFrederik/nllb-200-distilled-600M-ct2-int8","302d78f00e6fdb50a1064059df7c392b735e9d05"),
"m2m": ("JustFrederik/m2m_100_418m_ct2_int8","1aeed44db4dd61a486bba44acf54c76507082a2c"),
"madlad": ("Nextcloud-AI/madlad400-3b-mt-ct2-int8","aa32bbdeba7880eff2096ec044cb155a340a9400"),
}
def fetch(name):
    repo, rev=models[name]
    folder=Path("target")/name
    folder.mkdir(exist_ok=True)
    curl=["curl.exe","-fsSL","--retry","3","--max-time","900"]
    files=json.loads(subprocess.check_output(curl+[f"https://huggingface.co/api/models/{repo}/revision/{rev}?blobs=true"]))["siblings"]
    for f in sorted(files,key=lambda x:x["size"]):
        file=f["rfilename"]
        if file not in ("config.json","model.bin","shared_vocabulary.txt","shared_vocabulary.json","spiece.model","spm.128k.model","sentencepiece.bpe.model"): continue
        path=folder/file
        if not path.exists() or path.stat().st_size!=f["size"]:
            subprocess.run(curl+["-o",str(path),f"https://huggingface.co/{repo}/resolve/{rev}/{file}"],check=True)
        if "lfs" in f:
            with path.open("rb") as stream:
                if hashlib.file_digest(stream,"sha256").hexdigest()!=f["lfs"]["sha256"]: raise ValueError(file)
        print(name,file,path.stat().st_size,flush=True)
if __name__=="__main__":
    with concurrent.futures.ThreadPoolExecutor(3) as pool:
        list(pool.map(fetch,models))
