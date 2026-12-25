"""Replay distinct source IDs without combining sentences or splitting results."""
from math import ceil
from pathlib import Path
from statistics import median
from subprocess import PIPE, Popen
from time import perf_counter_ns


ROOT = Path(__file__).resolve().parents[1] / "target"
WORKER = ROOT / "x86_64-pc-windows-msvc/release/samp-worker.exe"
# The author, channel and window associations are fixture metadata.
# Each tuple contains separately addressable fields, never model delimiters.
GROUPS = {
    "network": ("Подключение к серверу", "Подключение прервано.", "Проверьте подключение."),
    "account": ("Откройте банковский счёт.", "Счёт заблокирован.", "Закрыть счёт"),
    "rental": ("Аренда автомобиля", "Продлить аренду", "Аренда закончилась."),
    "storage": ("Откройте склад.", "Склад заполнен.", "Вернуться на склад"),
    "transfer": ("Перевод денег", "Подтвердите перевод.", "Перевод отклонён."),
    "bill": ("Мы поужинали в кафе.", "Принесите счёт."),
    "score": ("Матч закончен.", "Какой счёт?"),
    "language": ("Как перевести это слово?", "Проверьте перевод."),
    "keys": ("Потерял ключ от дома.", "В лесу бьёт ключ."),
    "window": (
        "Банковский счёт", "Выберите счёт.", "Открыть", "Назад",
        "Счёт", "Остаток", "Основной счёт", "Запасной счёт",
    ),
}


def run():
    with Popen([WORKER, ROOT / "models", "ru-en", "offline"], stdin=PIPE, stdout=PIPE) as worker:
        if worker.stdout.readline().strip() != b"READY":
            raise RuntimeError("Missing worker readiness")

        def exchange(keys, single_write):
            payload = [(GROUPS[name][i] + "\n").encode() for name, i in keys]
            started = perf_counter_ns()
            if single_write:
                worker.stdin.write(b"".join(payload))
                worker.stdin.flush()
            for key, line in zip(keys, payload, strict=True):
                if not single_write:
                    worker.stdin.write(line)
                    worker.stdin.flush()
                reply = worker.stdout.readline().decode().rstrip("\r\n")
                if not reply or reply.startswith(("\t", "ERROR ")):
                    raise ValueError(f"Bad reply for {key}")
                yield key, reply, (perf_counter_ns() - started) / 1e6

        keys = {g: [(g, i) for i in range(len(rows))] for g, rows in GROUPS.items()}
        # Alternate scenes by row index, then finish the longer window.
        order = sorted(sum(keys.values(), []), key=lambda k: k[1])
        reference = {}
        for key, reply, _ in exchange(order, False):
            reference[key] = reply
            print(*key, reply, flush=True)
        measurements = {False: [], True: []}
        for trial in range(5):
            for group in keys.values():
                for bulk in (bool(trial % 2), not bool(trial % 2)):
                    rows = list(exchange(group, bulk))
                    if any(reference[k] != reply for k, reply, _ in rows):
                        raise ValueError("ID order or translation changed")
                    measurements[bulk].append((rows[0][2], rows[-1][2]))
        for bulk, samples in measurements.items():
            print("single_write", bulk, "groups", len(samples))
            for name, durations in zip(("first", "complete"), zip(*samples), strict=True):
                print(name, "median", round(median(durations), 2),
                      "p95", round(sorted(durations)[ceil(.95 * len(samples)) - 1], 2))
        worker.stdin.close()
        if worker.wait(timeout=10):
            raise RuntimeError("Worker failed during shutdown")


if __name__ == "__main__":
    run()
