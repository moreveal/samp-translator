"""Replay the three ambiguous README lines with installed offline Firefox packs."""
from pathlib import Path
import subprocess


ROOT = Path(__file__).resolve().parents[1]
WORKER = ROOT / "target/x86_64-pc-windows-msvc/release/samp-worker.exe"
MODELS = ROOT / "target/models"
CASES = (
    ("ru-en", "я в бане"),
    ("en-ru", "I'm down"),
    ("zh-en", "我卡了"),
)


def main():
    for pair, line in CASES:
        run = subprocess.run(
            [WORKER, MODELS, pair, "offline"],
            input=line + "\n",
            stdout=subprocess.PIPE,
            encoding="utf-8",
            check=True,
            timeout=30,
        )
        output = run.stdout.splitlines()
        if len(output) != 2 or output[0] != "READY" or not output[1].strip():
            raise RuntimeError(f"Unexpected worker output for {pair}")
        print(f"{pair} | {line} | {output[1]}")


if __name__ == "__main__":
    main()
