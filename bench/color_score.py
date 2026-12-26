"""Score the fixed worker replay against target ranges marked by hand."""
import argparse
import csv
from collections import Counter
from pathlib import Path
import re


# Each bracket marks an exact semantic target and the zero-based source run
# responsible for its color. A plus joins two runs sharing a single highlight.
# These references are authored from plain translations, without worker links.
GOLD = {
    "ru-en": {
        "Красную| машину купил |Алексей|.": "The [0:red] car was bought by [2:Alexei].",
        "Вам |запрещено| использовать эту команду.": "You are [1:not allowed] to use this team.",
        "Я |не| согласен.": "I [1:disagree].",
        "Выключи| его.": "[0:Turn] it [0:off].",
        "Открой |ворота|, потом |дверь|.": "Open the [1:gate], then the [3:door].",
        "Ключ |у меня| 🔑": "[1:I have] the key 🔑",
    },
    "en-ru": {
        "Turn| it |off|.": "[0+2:Выключите] его.",
        "I |disagree|.": "Я [1:не согласен].",
        "Do |not| wait at the station.": "[1:Не] ждите на вокзале.",
        "The |blue| car belongs to |Alex|.": "[1:Синий] автомобиль принадлежит [3:Алексу].",
        "Meet me at the |north gate|.": "Встретимся у [1:северных ворот].",
    },
    "ru-ko": {
        "Красную| машину купил |Алексей|.": "[0:빨간] 차는 [2:Alexei]에 의해 샀다.",
        "Выключи| его.": "그것을 [0:끄십시오].",
    },
    "ko-ru": {
        "지금 |문|을 닫아 주세요.": "Пожалуйста, закройте [1:дверь] сейчас же.",
        "저는 |동의하지 않습니다|.": "Я [1:не согласен].",
        "역에서 |기다리지| 마세요.": "Не [1:ждите] на вокзале.",
        "차는 |파란색|이에요.": "Машина [1:синяя].",
    },
    "en-ko": {
        "Turn| it |off|.": "그것을 [0+2:끄십시오].",
        "I |disagree|.": "나는 [1:동의하지 않는다].",
        "The |blue| car belongs to |Alex|.": "[1:파란] 차는 [3:알렉스]의 소유입니다.",
        "Meet me at the |north gate|.": "[1:북쪽 문]에서 만나요.",
    },
    "ko-en": {
        "지금 |문|을 닫아 주세요.": "Please close the [1:door] now.",
        "저는 |동의하지 않습니다|.": "I [1:don't agree].",
        "역에서 |기다리지| 마세요.": "Do not [1:wait] at the station.",
        "차는 |파란색|이에요.": "The car is [1:blue].",
    },
}


def reference(marked):
    labels = {}
    expected = set()
    plain = ""
    pos = 0
    for match in re.finditer(r"\[(\d+(?:\+\d+)*):([^\[\]]+)\]", marked):
        plain += marked[pos:match.start()]
        label, word = match.groups()
        for index in label.split("+"):
            if labels.setdefault(index, label) != label:
                raise ValueError("Inconsistent source role")
        expected.update((i, label) for i, c in enumerate(word, len(plain)) if not c.isspace())
        plain += word
        pos = match.end()
    plain += marked[pos:]
    if not expected or "[" in plain or "]" in plain:
        raise ValueError("Invalid reference")
    return plain, labels, expected


def score(row, totals, references=GOLD):
    marked = references[row["pair"]].get(row["input"])
    totals["rows"] += 1
    if row["status"] == "unsupported":
        totals["unsupported"] += 1
        return
    if not marked:
        totals["unmarked"] += 1
        return
    plain, labels, expected = reference(marked)
    if set(labels) != set(row["highlights"].split(",")):
        raise ValueError("Source highlights changed")
    if not row["links"]:
        totals["empty"] += 1
        return
    linked = ""
    actual = set()
    for part in row["links"].split("|"):
        index, text = part.split(":", 1)
        if not text or (index != "32" and not 0 <= int(index) <= row["input"].count("|")):
            raise ValueError("Invalid link")
        if index in labels:
            actual.update((i, labels[index]) for i, c in enumerate(text, len(linked)) if not c.isspace())
        linked += text
    if linked != row["plain"]:
        totals["different-final"] += 1
        return
    if plain != row["plain"]:
        totals["unmarked-wording"] += 1
        return
    totals["scored"] += 1
    totals["exact"] += actual == expected
    totals["correct"] += len(actual & expected)
    totals["extra"] += len(actual - expected)
    totals["missed"] += len(expected - actual)


def main(path):
    counts = {}
    seen = set()
    with path.open(encoding="utf-8-sig", newline="") as stream:
        for row in csv.DictReader(stream, delimiter="\t"):
            key = row["mode"], row["pair"], row["input"]
            if key in seen:
                raise ValueError("Duplicate matrix row")
            seen.add(key)
            score(row, counts.setdefault(row["mode"], Counter()))
    for mode, totals in counts.items():
        print(mode, dict(totals))
        if totals["scored"]:
            n = totals["correct"]
            predicted = n + totals["extra"]
            print(f"  exact {totals['exact']}/{totals['scored']} "
                  f"precision {n/predicted if predicted else 0:.1%} "
                  f"recall {n/(n+totals['missed']):.1%}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("path", nargs="?", type=Path,
                        default=Path(__file__).resolve().parents[1] / "target/color-links.tsv")
    main(parser.parse_args().path)
