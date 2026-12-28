"""Generate a read-only bilingual browser support fixture. Python 3.10+."""

import json
import sys
from collections import Counter
from datetime import datetime, timedelta, timezone
from pathlib import Path


# Three train reports, one validation report, two test reports per language.
# Both languages are authored separately. Every product appears for every class.
CASES = [
    ("Identity", "Sign-in loop",
     "Sign-in keeps restarting|Portal redirects to login after I approve|Stuck in an authentication loop|Correct password sends me back to sign-in|Infinite redirects after SSO|It asks who I am again after every login",
     "Вход на портал зациклился|После пароля снова вижу форму входа|Авторизация начинается заново|После входа возвращает к запросу логина|Код принят и опять просит войти|SSO гоняет по кругу"),
    ("Identity", "Password storage",
     "Saved password disappeared|Password manager cannot remember credentials|No prompt to save a new login|Autofill stopped suggesting my password|Stored logins show an empty vault|I must type my password every visit even after choosing remember",
     "Пропали сохранённые пароли|Менеджер паролей пуст|Пароль не запоминается|Автозаполнение не подставляет пароль|Хранилище учётных данных очистилось|Приходится каждый раз вводить пароль вручную"),
    ("Profile", "Bookmark sync",
     "Bookmark sync is stuck|Favourites missing on second device|New bookmarks stay on the desktop only|My laptop shows old favourites after syncing|Saved links never reach my tablet|Bookmark folders differ across devices",
     "Не работает синхронизация закладок|Избранное осталось на старом ноутбуке|Новые закладки не передаются|На телефоне нет папки закладок с ПК|Список избранного различается на устройствах|Сохранённые ссылки не доезжают до планшета"),
    ("Profile", "Session recovery",
     "Restore previous tabs is disabled|Lost open windows on restart|Session recovery brought back no tabs|Tabs vanish when I reopen the browser|How can I get yesterday's windows back|Only a blank page after restoring the session",
     "Не восстановились вкладки|После рестарта потерял открытые окна|Восстановление сессии недоступно|Вкладки исчезли при перезапуске|Как вернуть все вчерашние окна|При запуске вместо прошлой сессии пустая страница"),
    ("Media", "Microphone",
     "Microphone access denied|Call audio input is silent|Meeting cannot detect my mic|Blocked microphone in web conference|Nobody hears my voice in the call|Recording has no sound from my headset",
     "Нет доступа к микрофону|На звонке меня не слышно|Микрофон недоступен в конференции|Сайт не видит аудиовход|Собеседники не слышат мой голос|Запись с гарнитуры без звука"),
    ("Media", "Camera",
     "Camera permission is blocked|No webcam in meeting|Video input shows a black square|Camera unavailable during calls|People only see my avatar when video is on|Cannot share my face from the built-in webcam",
     "Не даёт разрешить камеру|Видеовход показывает чёрный экран|Веб-камера не определяется|На встрече камеру заблокировали|Участникам видна только аватарка вместо видео|Не могу показать лицо через встроенную камеру"),
    ("Connectivity", "Certificate trust",
     "Certificate authority unknown|Untrusted issuer warning|Certificate chain rejected by browser|Internal site shows invalid certificate|Secure connection fails with unknown CA|Portal presents an expired TLS identity",
     "Сертификат не прошёл проверку|Недоверенный центр сертификации|Браузер отвергает цепочку доверия|Сообщение о просроченном сертификате|TLS не признаёт издателя|Для портала не найден корневой сертификат"),
    ("Connectivity", "Proxy",
     "Proxy settings keep resetting|Cannot connect via office proxy|Automatic proxy configuration fails|Proxy server refuses connection|PAC script is ignored at startup|Direct access works but corporate gateway returns 407",
     "Сбросились настройки прокси|Через прокси нет соединения|Автонастройка прокси не срабатывает|Браузер требует пароль прокси|Не применяется конфигурация PAC|Напрямую работает а через шлюз ошибка 407"),
    ("Files", "Download",
     "Download freezes halfway|Downloaded file has zero bytes|Cannot save attachment to disk|Downloading a report never completes|The file transfer stops at 99 percent|Nothing lands in Downloads after I click save",
     "Загрузка файла зависла|Вложение скачалось пустым|Не удаётся скачать отчёт|Файл не сохраняется на диск|Скачивание замирает на последнем проценте|Нажимаю сохранить но в загрузках пусто"),
    ("Files", "Print",
     "Print preview is blank|Browser cannot find printer|Printed invoice is clipped|Web page prints with missing text|Ctrl P does not open a dialog|Only the first sheet reaches the printer",
     "Пустой предпросмотр печати|Браузер не видит принтер|Счёт печатается обрезанным|При печати теряется текст|Ctrl P перестал открывать диалог|На бумагу выводится только первая страница"),
    ("Workplace", "Extension policy",
     "Extension install blocked|Add-on disabled by administrator|Need approval for a browser extension|Company policy rejects my add-on|Please allow this plugin for my group|The extension store says managed devices cannot install it",
     "Установка расширения запрещена|Дополнение отключено администратором|Нужно согласовать расширение|Корпоративная политика блокирует плагин|Включите дополнение для нашей группы|Магазин расширений недоступен на управляемом устройстве"),
    ("Workplace", "Updates",
     "Update check fails|New browser version will not install|Updater reports a broken package|Still on the old version after updating|Restart to upgrade comes back every morning|Latest release unavailable on managed laptop",
     "Сбой проверки обновлений|Новая версия не ставится|Повреждён пакет обновления|После обновления осталась старая версия|Каждый день просит перезапустить для апгрейда|На рабочем ноутбуке нет свежего релиза"),
]

CHALLENGE = [
    ("en", None, "I cannot get this to work"),
    ("ru", None, "После перезагрузки всё сломалось"),
    ("en", None, "Camera and microphone both fail"),
    ("ru", None, "Не могу скачать документ и распечатать страницу"),
    ("en", None, "Need a replacement laptop charger"),
    ("ru", None, "Как поменять дату отпуска"),
    ("ru", "B01", "Пароль сохранился но вход на сайт зациклен"),
    ("en", "B06", "The mic works but my webcam stays black"),
    ("ru", "B10", "Файл скачивается но не печатается"),
    ("en", "B08", "TLS checks pass but the proxy rejects my connection"),
    ("ru", "B03", "Вкладки восстановились а синхронизация закладок нет"),
    ("en", "B11", "Updates work but add-ons are blocked by policy"),
]


def generate():
    products = list(json.loads(Path(__file__).with_name("browser-products.json")
                               .read_text(encoding="utf-8")).values())
    if [p["split"] for p in products] != ["train"] * 3 + ["validation"] + ["test"] * 2:
        raise ValueError("Unexpected product split order")
    seen = set()
    routes, issues, targets = {}, [], {}

    def add(lang, route, text, split, product):
        if not text.strip() or text.casefold() in seen:
            raise ValueError("Empty or repeated utterance")
        seen.add(text.casefold())
        key = f"WEB-{len(issues) + 1}"
        date = datetime(2025, 1, 1, tzinfo=timezone.utc) + timedelta(hours=len(issues))
        features = dict(summary=text, description=product[lang])
        issues.append(dict(id=key, created_at=date.isoformat(), language=lang, features=features))
        targets[key] = dict(route=route, split=split, action="suggest" if route else "review")

    for index, product in enumerate(products):
        for number, (team, intent, en, ru) in enumerate(CASES, 1):
            route = f"B{number:02}"
            routes[route] = dict(team=team, level1=team, level2=intent, system="Browser")
            for lang, texts in (("en", en), ("ru", ru)):
                variants = texts.split("|")
                if len(variants) != len(products):
                    raise ValueError("Missing or surplus utterance")
                add(lang, route, variants[index], product["split"], product)
    for index, (lang, route, text) in enumerate(CHALLENGE):
        add(lang, route, text, "challenge", products[4 + index // 2 % 2])

    profile = dict(project="WEB", features=["summary", "description"], route_catalog="routes.json",
                   automatic_routes=[], write_enabled=False,
                   search=dict(history_split="train", exclude_self=True))
    return dict(profile=profile, routes=routes, issues=issues, targets=targets, relevance={})


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("Usage: python ml/browser_study.py NEW_DIRECTORY")
    data = generate()
    output = Path(sys.argv[1])
    output.mkdir(parents=True, exist_ok=False)
    for name, value in data.items():
        (output / f"{name}.json").write_text(json.dumps(value, ensure_ascii=False, indent=2)
                                             + "\n", encoding="utf-8", newline="\n")
    print(dict(Counter(row["split"] for row in data["targets"].values())))
