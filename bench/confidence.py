"""SAMP-18 abstention audit. No player-facing predictions or model dependencies."""
import argparse
from collections import Counter, defaultdict
import hashlib
import json
from pathlib import Path
import subprocess

HERE = Path(__file__).resolve().parent
REPLAYED_WORKERS = {
    "a36688d97a8f8f834a9d21b41df953f2841ce16ce264d5da84c09f427dba47ad",
    "5c8864a8c1191d5feb3c68794c1a211a79e69bc3216d2ca7cbd328aab5a21e1b",
}
DIGESTS = {
    "frozen-holdout.jsonl": "c011f41a756983ccfeb38e40f206f00f40943afb5123cd05a230d925735077c5",
    "frozen-pairs.jsonl": "ea6d82ff42767da99085c02438ddb18b4f787ea44f3c5aa4dae502b45915bae3",
    "confidence-challenge.jsonl": "547fc15dc574ac9f2bbfe5058af0e4147c72def8c6b9834aa84b6a3caea2dd02",
}
# One-based rows of the fixed holdout. Other rows have no identified serious error.
HOLDOUT = {
    1: ('ambiguous', 'Giving the keys to the guard may be equivalent to leaving them there.'),
    8: ('serious', 'The waiting location behind the hospital is lost.'),
    9: ('ambiguous', 'Opening might imply unlocking. The action depends on gate state.'),
    10: ('serious', 'The bus is described as having flown out instead of leaving.'),
    20: ('ambiguous', 'The instruction to open the bag reads as a description.'),
    23: ('serious', 'The denial of having any weapon is narrowed to possession of a gun.'),
}


def read(name):
    data = (HERE / name).read_bytes().replace(b"\r\n", b"\n")
    if hashlib.sha256(data).hexdigest() != DIGESTS[name]:
        raise ValueError(f"{name} changed. Review the annotations again.")
    return [json.loads(line) for line in data.splitlines()]


def capture_check(challenge):
    root = HERE.parent / "target"
    worker = root / "x86_64-pc-windows-msvc/release/samp-worker.exe"
    for route in sorted({row["route"] for row in challenge}):
        rows = [row for row in challenge if row["route"] == route]
        if hashlib.sha256(worker.read_bytes()).hexdigest() not in REPLAYED_WORKERS:
            raise ValueError("Worker revision changed. Capture and review a new series.")
        result = subprocess.run(
            [worker, root / "models", route, "offline"], capture_output=True,
            text=True, encoding="utf-8", check=True, timeout=30,
            input="".join(row["source"] + "\n" for row in rows))
        if result.stdout.splitlines() != ["READY"] + [row["target"] for row in rows]:
            raise ValueError(f"Different translation output for {route}. Re-review required.")


def report():
    parser = argparse.ArgumentParser()
    parser.add_argument("--check-worker", action="store_true")
    args = parser.parse_args()
    challenge = read("confidence-challenge.jsonl")
    if args.check_worker:
        capture_check(challenge)
    groups = defaultdict(Counter)
    for index, row in enumerate(read("frozen-pairs.jsonl"), 1):
        for model in ("firefox", "madlad"):
            # Firefox translates the prohibited command as a team.
            severity = "serious" if model == "firefox" and index == 2 else "other"
            groups[model + "-probe", row["route"]][severity] += 1
    for index, row in enumerate(read("frozen-holdout.jsonl"), 1):
        severity, _ = HOLDOUT.get(index, ("other", ""))
        groups["firefox-holdout", row["route"]][severity] += 1
    for row in challenge:
        groups["firefox-challenge", row["route"]][row["severity"]] += 1
    print("series route abstentions ambiguous missed/serious false_alerts/other precision")
    for (model, route), counts in sorted(groups.items()):
        if set(counts) - {"serious", "other", "ambiguous"}:
            raise ValueError("Unexpected severity")
        # No worker response exposes validated semantic confidence. Never map
        # a missing signal to a numeric score or treat silence as correctness.
        serious = counts["serious"]
        print(model, route, sum(counts.values()), counts["ambiguous"],
              f"{serious}/{serious}" if serious else "n/a",
              f"0/{counts['other']}" if counts["other"] else "n/a", "n/a")


if __name__ == "__main__":
    report()
