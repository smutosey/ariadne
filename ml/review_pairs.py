"""Small synthetic contrast set for raw E5 similarity. Never used for training."""
import json
from pathlib import Path
import subprocess

# Each triple contains a request, a paraphrase and a request for a different action.
# Define the intended action before measuring similarity.
CASES = [
    ("How many days of leave are left?", "What is my remaining holiday allowance?", "How many days of leave have I used?"),
    ("Freeze my account now", "Please lock my account immediately", "Why is my account frozen?"),
    ("Pair this phone with my laptop", "Connect my mobile to the notebook", "Unpair this phone from my laptop"),
    ("Please create a meeting for tomorrow", "Book a call for tomorrow", "What meetings do I have tomorrow?"),
    ("Remove access to the shared folder", "Revoke permission to use this directory", "Grant access to the shared folder"),
    ("Reset my password", "I forgot my password and need a new one", "Reset my PIN"),
    ("Не могу распечатать счёт", "Счёт не выводится на принтер", "Не могу скачать счёт"),
    ("Какой у меня остаток отпуска?", "Сколько дней отпуска ещё доступно?", "Сколько дней отпуска уже потрачено?"),
    ("Удалите встречу из календаря", "Отмените запланированное совещание", "Добавьте встречу в календарь"),
    ("Заблокируйте мою карту", "Прошу остановить операции по карте", "Разблокируйте мою карту"),
    ("Отключите уведомления по почте", "Хочу отписаться от писем с оповещениями", "Включите уведомления по почте"),
    ("Дайте доступ к папке отчётов", "Мне нужны права на каталог с отчётами", "Отзовите доступ к папке отчётов"),
]


def main():
    directory = Path(__file__).resolve().parents[1] / ".local/e5"
    cmd = ["docker", "run", "--rm", "-i", "--network", "none", "--read-only", "--entrypoint",
           "/usr/local/bin/python", "--mount", f"type=bind,source={directory},target=/app/.local/e5,readonly",
           "ariadne:local-e5", "-I", "-u", "ml/encoder.py", ".local/e5"]
    payload = json.dumps([t + "\n" for triple in CASES for t in triple]) + "\n"
    vectors = json.loads(subprocess.check_output(cmd, input=payload.encode()))
    if len(vectors) != len(CASES) * 3 or any(len(v) != 384 for v in vectors):
        raise ValueError("Invalid encoder output")
    result = {}
    for threshold in (0.85, 0.90, 0.94, 0.97):
        def hits(offset):
            return sum(sum(x*y for x, y in zip(vectors[i], vectors[i+offset])) >= threshold
                       for i in range(0, len(vectors), 3))
        result[threshold] = dict(paraphrases=hits(1), other_actions=hits(2), pairs_per_group=len(CASES))
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
