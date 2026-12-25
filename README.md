<p align="center"><img src="app/assets/brand.png" alt="Логотип CommaDock" width="112" height="112"></p>

# CommaDock

Небольшая локальная панель для работы с текстом в Windows. Выделите текст в поддерживаемом
приложении, нажмите **Alt+Q** и выберите действие: исправить орфографию и пунктуацию, расставить
знаки препинания или перевести между русским и английским. Панель появляется рядом с выделением
и заменяет редактируемый текст напрямую, если проверки безопасности прошли. Аккаунт, внешний
API-ключ и облачные модели не нужны.

<p align="center"><img src="docs/images/toolbar.png" alt="Компактная панель действий"></p>

<details><summary>Скриншот настроек</summary>

![Настройки](docs/images/settings.png)

</details>

## Возможности

- Native Rust and GPUI interface.
- Russian and English spelling via installed Windows spell-check dictionaries.
- Local punctuation/capitalization models and bidirectional Russian-English translation.
- No separate text editor or document history.
- Conservative punctuation and local single-word spelling corrections; ambiguous boundaries are not forced into questions or exclamations.
- A system tray icon, with settings and clean exit.
- Configurable shortcut, appearance, translation target, and replace/copy mode.
- Guarded direct replacement; if the selection or focus changed, the app refuses to paste.

Это ранний проект для Windows x64. Не все приложения отдают редактируемый текст через
Windows UI Automation. Поля с паролями исключены. Результаты могут содержать ошибки — проверяйте
их перед использованием. Приложение не обязано исправлять всю грамматику или сохранять
форматирование rich-text. Автоматическая отправка сообщений не выполняется.

## Использование

Запустите CommaDock — он живёт в области уведомлений Windows. Правый клик по значку в трее —
«Настройки» или «Выход». Выделите текст, нажмите настроенную горячую клавишу (по умолчанию Alt+Q)
и выберите «Исправить», «Знаки» или «Перевести». Перемещение — стрелками влево/вправо или
Tab/Shift+Tab, применение — Enter; Escape закрывает панель. В настройках можно выбрать оформление
«Система», «Светлая» или «Тёмная», автоматический или фиксированный язык перевода и режим прямой
замены или только копирования в буфер. Новая горячая клавиша применяется после перезапуска
приложения. Повторный запуск открывает существующие настройки, а не создаёт второй экземпляр.

## Download for Windows

**[Скачать CommaDock 0.3.0 — установщик для Windows x64](https://github.com/M1NATON/CommaDock/releases/tag/v0.3.0)**

Выберите `CommaDock-Setup-0.3.0-x64.exe`. Установщику для одного пользователя один раз нужен
интернет, чтобы скачать около 32 МБ файлов русской модели пунктуации напрямую из закреплённой
ревизии Hugging Face с проверкой SHA-256. После установки орфография, пунктуация и перевод работают
офлайн. Для запуска не нужны права администратора, аккаунт, API-ключ, Python или Rust. Неподписанный
установщик может показать предупреждение Windows SmartScreen; в релизе есть контрольная сумма
SHA-256. Не отключайте защиту устройства.

Windows 10 версии 2004 (сборка 19041) или новее либо Windows 11, только x64. Перед установкой
обновления закройте CommaDock через меню в трее. Настройки сохраняются при удалении.

**Коротко:** скачайте установщик из Releases, выберите папку и дождитесь загрузки русской модели.
После установки интернет не требуется. Для исправления орфографии нужны словари RU/EN в Windows.
Выделите текст, нажмите Alt+Q.

## Сборка из исходников

Требования: Windows 10 (сборка 19041 или новее) или Windows 11 x64, Rust MSVC (проверенный
инструментарий: 1.100.1), Visual Studio C++ Build Tools и Windows SDK. Python 3 с zstandard нужен
только для разовой подготовки ассетов и не является runtime-зависимостью. Используйте диск с
достаточным свободным местом для сборки Cargo/GPUI.

В терминале PowerShell в корне проекта:

```powershell
python -m venv .venv
.\.venv\Scripts\python.exe -m pip install -r scripts\requirements-setup.txt
.\.venv\Scripts\python.exe scripts\setup_assets.py
.\.venv\Scripts\python.exe scripts\setup_assets.py --check
$env:CARGO_TARGET_DIR = Join-Path (Get-Location) 'target'
$env:CARGO_INCREMENTAL = '0'
$env:CARGO_PROFILE_DEV_DEBUG = '0'
$env:PROOFLET_MODELS = Join-Path (Get-Location) 'models'
$env:ORT_DYLIB_PATH = Join-Path (Get-Location) 'runtime\onnxruntime.dll'
cargo build --manifest-path app\Cargo.toml --locked -j 3
& "$env:CARGO_TARGET_DIR\debug\prooflet.exe"
```

Внутреннее имя крейта и файла сборки по-прежнему prooflet. Брендированный portable-исполняемый
файл может называться CommaDock.exe. Установщик скачивает около 160 МБ из указанных источников и
проверяет размер и SHA-256 файлов перед установкой. В него включён закреплённый манифест
моделей/runtime; дальнейшая работа идёт офлайн. Совпадающие существующие файлы переиспользуются,
несовпадающие отклоняются. В дереве исходников скачанные ассеты и сборки не хранятся.

## Тесты

Те же проверки доступны через `scripts/verify.ps1`; добавьте `-Integration` для реальных моделей и
`-Offline` для кешированных зависимостей Cargo.

```powershell
cargo fmt --manifest-path app\Cargo.toml --check
cargo fmt --manifest-path core\Cargo.toml --check
cargo test --manifest-path core\Cargo.toml --locked -j 3
cargo test --manifest-path app\Cargo.toml --locked -j 3
& "$env:CARGO_TARGET_DIR\debug\prooflet.exe" --self-test
```

Самопроверка движка использует реальные локальные модели; нужны установленные словари RU/EN
Windows. Необязательный тест пунктуации в core использует PROOFLET_PUNCT_MODEL с указанием на
models/rupunct. Юнит-тесты сами по себе не доказывают совместимость нативной горячей клавиши и
вставки.

## Конфиденциальность и лицензии

Исходный код CommaDock распространяется под лицензией [MIT](LICENSE). Стороннее ПО, значки и веса
моделей сохраняют свои лицензии.

No selected text is sent to model providers during processing. Direct replacement uses
Windows UI Automation and temporarily places the result in the clipboard; applications
with clipboard monitoring may observe it. One-time setup contacts model and runtime
download hosts. See [Third-party notices](docs/THIRD_PARTY.md) and
[release checklist](docs/RELEASE.md). The binary installer includes third-party notices and corresponding source archives;
third-party assets retain their upstream licenses.
