<div align="center">

[English](README.md) · **Русский** · [简体中文](README.zh-CN.md)

# SAMP Translator 2.3

**Читай чат на своём языке. Проверяй перевод ответа прямо под строкой ввода.**

Выбирай готовый сервис, подключай свой API с поддержкой OpenAI Chat Completions<br>
или переводи офлайн на процессоре.

<a href="https://github.com/moreveal/samp-translator/releases/download/v2.3.0/SAMPTranslator.zip"><img src="https://img.shields.io/badge/%D0%A1%D0%BA%D0%B0%D1%87%D0%B0%D1%82%D1%8C%202.3-7448D8?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Скачать 2.3"></a>&nbsp; <a href="#как-начать"><img src="https://img.shields.io/badge/%D0%9A%D0%B0%D0%BA%20%D0%BD%D0%B0%D1%87%D0%B0%D1%82%D1%8C-34314B?style=for-the-badge&amp;logo=readthedocs&amp;logoColor=white" alt="Как начать"></a>&nbsp; <a href="https://godonate.ru/s/moreveal"><img src="https://img.shields.io/badge/%D0%9F%D0%BE%D0%B4%D0%B4%D0%B5%D1%80%D0%B6%D0%B0%D1%82%D1%8C-A63869?style=for-the-badge&amp;logo=githubsponsors&amp;logoColor=white" alt="Поддержать"></a>

[Онлайн и API](#онлайн-и-api) · [Режимы перевода](#режимы-перевода) · [Управление](#управление) · [Совместимость](#совместимость)

<img src="docs/chat.webp" alt="Перевод во время набора и оригинал сообщения при наведении" width="960">

</div>

## Онлайн и API

**Для разговоров и ролевой игры советуем языковую модель (LLM) с контекстом.** Если у тебя уже есть ключ OpenAI API, выбери **OpenAI**, вставь ключ и выбери модель. Для другого совместимого сервера есть **OpenAI Compatible**. Свою модель можно запустить на компьютере через **Ollama** или **LM Studio**.

**Firefox Translations на CPU** — встроенный машинный перевод. После загрузки языкового пакета работает офлайн, без ключа и платы за запросы. Каждую реплику переводит без истории чата.

<div align="center">
<table>
  <tr>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/openai.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/openai.png" width="34" height="34" alt=""></picture><br><strong>OpenAI</strong></td>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/deepseek-color.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/deepseek-color.png" width="34" height="34" alt=""></picture><br><strong>DeepSeek</strong></td>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/gemini-color.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/gemini-color.png" width="34" height="34" alt=""></picture><br><strong>Gemini</strong></td>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/openrouter-color.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/openrouter-color.png" width="34" height="34" alt=""></picture><br><strong>OpenRouter</strong></td>
  </tr>
  <tr>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/groq.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/groq.png" width="34" height="34" alt=""></picture><br><strong>Groq</strong></td>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/qwen-color.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/qwen-color.png" width="34" height="34" alt=""></picture><br><strong>Qwen</strong></td>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/ollama.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/ollama.png" width="34" height="34" alt=""></picture><br><strong>Ollama</strong></td>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/lmstudio.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/lmstudio.png" width="34" height="34" alt=""></picture><br><strong>LM Studio</strong></td>
  </tr>
  <tr>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/deepl-color.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/deepl-color.png" width="34" height="34" alt=""></picture><br><strong>DeepL</strong></td>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/google-color.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/google-color.png" width="34" height="34" alt=""></picture><br><strong>Google Translate</strong></td>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/yandex.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/yandex.png" width="34" height="34" alt=""></picture><br><strong>Yandex</strong></td>
    <td align="center" width="25%"><img src="https://raw.githubusercontent.com/LibreTranslate/LibreTranslate/main/libretranslate/static/icon.svg" width="34" height="34" alt=""><br><strong>LibreTranslate</strong></td>
  </tr>
</table>
</div>

**Хочешь начать без ключа?** Выбери **YandexFree**. Для него не нужны ни API-ключ, ни название модели. Доступность зависит от сети. Напрямую можно подключить и **Yandex Cloud**, **DeepL Free / Pro**, **Google Translate** или свой **LibreTranslate**.

### Как подключить свой API

1. Нажми **Ctrl + Alt + T** и открой **Подключения → + Добавить сервис**. Если планируешь переводить только онлайн, настрой сервис до включения перевода.
2. Выбери готовый сервис или **OpenAI Compatible**. Для своего сервера укажи базовый URL, например `https://api.example.com/v1`. Плагин сам добавит `/chat/completions`.
3. Введи ключ, если он нужен. Выбери модель из списка или впиши её ID. Нажми **Проверить перевод**, затем **Добавить подключение**.
4. Вернись в главное меню, нажми на шестерёнку рядом с нужным пунктом и выбери подключение. Настройки применяются сразу.

<p align="center"><img src="docs/connections.png" width="600" alt="Список подключений с кнопками копирования и удаления"></p>

<details>
<summary><strong>Форма подключения, адреса локальных серверов и проверка модели</strong></summary>

<p align="center"><img src="docs/connection.png" width="600" alt="Настройка OpenAI Compatible в меню перевода"></p>

| Сервер | Базовый URL |
| --- | --- |
| OpenAI | `https://api.openai.com/v1` |
| Ollama на твоём ПК | `http://127.0.0.1:11434/v1` |
| LM Studio на твоём ПК | `http://127.0.0.1:1234/v1` |

Для удалённого сервера нужен HTTPS. Значок обновления проверяет доступность сервера. Чтобы проверить ключ и выбранную модель, запусти тестовый перевод. Для второй модели нажми значок двух квадратов рядом с подключением, выбери другую модель и нажми **Добавить подключение**. Настройки первого подключения сохранятся.

[Форматы ответов, лимиты и диагностика (EN)](docs/ONLINE.md)

</details>

> [!IMPORTANT]
> Пока ты печатаешь, текст остаётся на компьютере. Черновик переводит установленная модель. Если выбран онлайн-сервис, **Enter** запрашивает у него итоговый перевод и отправляет сообщение, а **↑** загружает перевод в строку для правки. Итоговый текст может отличаться от черновика. Сервис может брать плату за переводы и проверку подключения.

## Режимы перевода

**Можно читать чат через один переводчик, а отвечать через другой.** Например, оставь входящий чат на CPU, подключи онлайн-модель для своих ответов в чате и отключи перевод ответов в диалогах. Шестерёнка рядом с каждым переключателем позволяет выбрать переводчик и включить локальный резерв отдельно для этого пункта.

| Режим | Когда выбрать | Что понадобится |
| --- | --- | --- |
| **LLM · Chat Completions** | Важны сленг и смысл предыдущих реплик | Ключ API или собственный сервер модели |
| **Сервис машинного перевода** | Уже пользуешься, например, DeepL | Подключение к сервису. История чата не передаётся |
| **CPU · Firefox Translations** | Хочешь переводить офлайн без истории чата | Около 31 МиБ для RU → EN. Для ответов может понадобиться обратный языковой пакет |

### Что меняет контекст

В [тесте на CPU](bench/chat_context.py) Firefox перевёл «я в бане» как **I'm in the bath**. Вот два варианта для проверки своей модели. Переводы справа показывают нужный смысл, результат зависит от модели.

| Предыдущая реплика | Твой ответ | Подходящий перевод |
| --- | --- | --- |
| Админ заблокировал твой аккаунт? | я в бане | I'm banned. |
| Ты ещё в парилке или уже дома? | я в бане | I'm at the sauna. |

<details>
<summary><strong>Почему мы не выбрали одну GPU-модель для всех</strong></summary>

На [60 одинаковых игровых фразах с русского на английский](bench/GPU.md) Firefox передал смысл в 46 случаях, MADLAD-400 3B — в 51. MADLAD справился ещё с пятью фразами, но его веса занимают 2 823 МиБ против 31 МиБ у Firefox. На RTX 5070 расход видеопамяти вырос примерно на 2,85 ГиБ. Остальные три GPU-модели справились хуже Firefox.

Например, во фразе «Не существует такой команды» Firefox выбрал **team**, а MADLAD верно выбрал **command**. Зато фразу «Двигатель заглох» точнее перевёл Firefox. Поэтому мы оставили лёгкий встроенный переводчик и возможность выбрать свою модель. В этом тесте не сравнивали онлайн-API. [Результаты CPU](bench/RESULTS.md) · [Эксперимент с контекстом на CPU](bench/context-test.md)

</details>

Плагин может отправить сервису Chat Completions весь диалог одним запросом, включая заголовок, кнопки и строки списка за пределами видимой области. Переводы появляются по мере готовности. Новые сообщения получают приоритет и могут уйти отдельным запросом, пока переводится история чата.

При переводе входящих и исходящих сообщений чата и ответов в диалоги модели Chat Completions могут получить до шести последних реплик в оригинале вместе с префиксами, если они есть. Переводимая строка в истории не повторяется. Модель для исходящих сообщений может получить эту историю, даже если входящие переводятся локально, через другой сервис или не переводятся вовсе. При переводе диалогов модель может получить название окна и заголовки столбцов. Контекст может увеличить расходы на входные токены.

При работе через Chat Completions плагин сохраняет готовые переводы и повторно запрашивает только пропущенные или отклонённые фрагменты. Если сервис ограничил частоту запросов, сообщения дождутся конца паузы в очереди. Сервис может брать плату за повторные запросы.

Если сервис недоступен, локальный резерв попробует перевести текст установленной моделью. Если перевод получить не удалось, ты увидишь оригинал, а черновик останется неотправленным.

## Как начать

1. [Скачай SAMPTranslator.zip](https://github.com/moreveal/samp-translator/releases/latest/download/SAMPTranslator.zip), закрой GTA и убери старые копии переводчика.
2. Положи `SAMPTranslator.asi` рядом с `gta_sa.exe`.
3. Запусти игру и нажми **Ctrl + Alt + T**. Укажи **Язык сервера** и **Ваш язык**. Когда данных достаточно, плагин запоминает кодировку для каждого сервера. Если вместо текста появляется набор непонятных символов, он снова подбирает кодировку. В разделе **Подключения** можно добавить сервисы перевода. Включи перевод переключателем вверху меню.

В архив не входят игра, ASI-загрузчик и модели. Для локального перевода не нужны API-ключ, Python, MoonLoader или SAMPFUNCS. [Инструкция по установке](INSTALL.ru.md)

## Управление

| Действие | Как это сделать |
| --- | --- |
| Открыть или закрыть настройки | **Ctrl + Alt + T** открывает меню. Отпусти **Esc**, чтобы закрыть его |
| Посмотреть оригинал | Наведи курсор на строку чата. Показ оригинала переключается значком глаза |
| Отправить перевод | Нажми **Enter**. Если перевод ещё готовится, плагин дождётся окончательного варианта |
| Исправить перевод | Нажми **↑** рядом с готовым черновиком, отредактируй текст и нажми **Enter** |
| Отправить текст как есть | Нажми **Alt + Enter** |

Чат, диалоги, текст над игроками и 3D-метки переводятся прямо в игре. Пока перевод готовится, на экране остаётся оригинал. **Ответы в диалоги** включаются отдельно. Поля пароля исключены из перевода.

Если включён перевод исходящего чата, в черновике видна **вся команда**. Первое слово со слешем остаётся как введено, остальной текст переводится как обычно. Проверь черновик перед отправкой, особенно если сервер ждёт конкретные параметры. Нажми стрелку, чтобы отредактировать строку, или **Alt + Enter**, чтобы отправить оригинал. Перед вводом конфиденциальных данных в чат выключи перевод исходящих сообщений.

Если общий переключатель выключен, весь перевод на паузе. Отдельные переключатели сохраняют свои настройки. Чтобы изменить их, нажми на название функции или переключатель. Наведи курсор на тусклую строку, чтобы узнать, почему функция недоступна.

В совместимом чате переключатель **Текст на экране** также управляет переводом настроек чата, пунктов списков и заданий. Если чат ограничивает набор букв, переводчик подключит дополнительные символы из выбранного шрифта. Только для встроенного шрифта недостающие буквы могут браться из шрифта Windows. Проверка в игре ещё предстоит.

Включи **На объектах**, чтобы переводить надписи, которые сервер выводит на вывесках и табличках. Это экспериментальная функция, по умолчанию она выключена. Текст на картинках останется без изменений. Если перевод не помещается или нужные символы недоступны в шрифте или кодировке Windows, останется оригинал.

В течение четырёх секунд после отправки плагин показывает твой исходный текст везде, где встречается отправленная фраза, в том числе в чате и над игроками. Это работает, даже если сервер убрал команду вроде `/ask` или числовой ID. Текст вокруг по-прежнему переводится. Если ты исправил перевод или разбил сообщение на части, плагин сохраняет отправленную часть. Такое же сообщение другого игрока тоже может совпасть за эти четыре секунды.

[Руководство игрока (EN)](docs/USAGE.md) · [Модели перевода (EN)](docs/MODELS.md)

## Совместимость

Целевые версии: **SA-MP 0.3.7 R1, R2, R3-1, R4, R5-1 и 0.3.DL-1**. Для всех шести есть стендовые проверки; полноценная проверка в игре ещё не закончена. Поддержка нативного текста зависит от элементов интерфейса и сервера. Перевод CEF экспериментальный. Адаптер CEF внутри игры проверен на стендах с CEF 140 и 150. Для отдельных процессов браузера требуется совместимый адаптер. Поддержка зависит от реализации в конкретном лаунчере, полноценная проверка в игре ещё предстоит. Подробности — в [документе о совместимости CEF](docs/cef.md).

[Статус проверки](docs/VALIDATION.md) · [Сообщить о проблеме](https://github.com/moreveal/samp-translator/issues)

<sub>[Сборка и тестирование](docs/BUILD.md) · [Сторонние лицензии](THIRD-PARTY.txt)</sub>

<sub>[Lobe Icons](https://github.com/lobehub/lobe-icons) · [LibreTranslate](https://github.com/LibreTranslate/LibreTranslate)</sub>
