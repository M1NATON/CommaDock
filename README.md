<p align="center"><img src="app/assets/brand.png" alt="CommaDock logo" width="112" height="112"></p>

# CommaDock

A small, local-first writing toolbar for Windows. Select text in a supported application,
press **Alt+Q**, and choose an action: correct spelling and punctuation, restore punctuation,
or translate between Russian and English. The toolbar sits beside the selection and replaces
editable text directly when the safety checks pass. No account, external API key, or cloud
inference is needed.

<p align="center"><img src="docs/images/toolbar.png" alt="Compact selection toolbar"></p>

<details><summary>Settings preview</summary>

![Settings](docs/images/settings.png)

</details>

## Features

- Native Rust and GPUI interface.
- Russian and English spelling via installed Windows spell-check dictionaries.
- Local punctuation/capitalization models and bidirectional Russian-English translation.
- No separate text editor or document history.
- Conservative punctuation and local single-word spelling corrections; ambiguous boundaries are not forced into questions or exclamations.
- A system tray icon, with settings and clean exit.
- Configurable shortcut, appearance, translation target, and replace/copy mode.
- Guarded direct replacement; if the selection or focus changed, the app refuses to paste.

This is an early Windows x64 project. Not all applications expose editable text through
Windows UI Automation. Password fields are excluded. Results may contain errors and should
be checked before use. The application cannot be expected to correct all grammar or preserve
rich-text markup. No automatic message submission is performed.

## Usage

Start CommaDock; it lives in the Windows notification area. Right-click the tray icon for Settings or Exit. Select text, press the configured shortcut (Alt+Q by default), and select Correct, Punctuation or Translate. Navigate with Left/Right or Tab/Shift+Tab and apply with Enter; Escape closes the toolbar. In Settings you can choose System, Light or Dark appearance, automatic or fixed translation target, and direct replacement or clipboard-only mode. Shortcut changes apply after restarting the app. A second launch opens the existing settings instead of starting another instance.

## Download for Windows

**[Get CommaDock 0.2.0 — Windows x64 setup](https://github.com/M1NATON/CommaDock/releases/tag/v0.2.0)**

Choose `CommaDock-Setup-0.2.0-x64.exe`. The per-user installer needs internet once to download about 32 MB of Russian punctuation model files directly from a pinned Hugging Face revision, with SHA-256 verification. After installation, spelling, punctuation and translation work offline. No administrator rights, account, API key, Python or Rust are needed to run it. An unsigned installer may display a Windows SmartScreen prompt; the release includes a SHA-256 checksum. Do not disable your device's protections.

Windows 10 version 2004 (build 19041) or later, or Windows 11, x64 only. Exit CommaDock from its tray menu before installing an update. Settings are retained on uninstall.

**Русский:** скачайте установщик из Releases, выберите папку и дождитесь загрузки русской модели. После установки интернет не требуется. Для исправления орфографии нужны словари RU/EN в Windows. Выделите текст, нажмите Alt+Q.

## Build from source

Requirements: Windows 10 (build 19041 or newer) or Windows 11 x64, Rust MSVC
(toolchain tested: 1.100.1), Visual Studio C++ Build Tools and Windows SDK.
Python 3 with zstandard is used only for the one-time asset setup. It is not a runtime dependency.
Use a drive with enough free space for Cargo/GPUI builds.

In a PowerShell terminal at the project root:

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

The internal crate and build filename are still prooflet. The branded portable executable
may be named CommaDock.exe. The setup downloads about 160 MB from named upstream sources
and verifies file size and SHA-256 before installation. It includes a locked model/runtime
manifest; subsequent use is offline. Existing matching files are reused, while mismatches
are refused. Source tree does not bundle downloaded assets or builds.

## Tests

The same checks are available via `scripts/verify.ps1`; add `-Integration` for actual models and `-Offline` for cached Cargo dependencies.

```powershell
cargo fmt --manifest-path app\Cargo.toml --check
cargo fmt --manifest-path core\Cargo.toml --check
cargo test --manifest-path core\Cargo.toml --locked -j 3
cargo test --manifest-path app\Cargo.toml --locked -j 3
& "$env:CARGO_TARGET_DIR\debug\prooflet.exe" --self-test
```

The engine self-test exercises actual local models; the installed RU/EN Windows spelling
dictionaries are required. The optional core punctuation test uses PROOFLET_PUNCT_MODEL
pointing to models/rupunct. Unit tests alone do not prove native hotkey and paste compatibility.

## Privacy and licenses

Original CommaDock source code is licensed under [MIT](LICENSE). Third-party software, icons and model weights retain their upstream licenses.

No selected text is sent to model providers during processing. Direct replacement uses
Windows UI Automation and temporarily places the result in the clipboard; applications
with clipboard monitoring may observe it. One-time setup contacts model and runtime
download hosts. See [Third-party notices](docs/THIRD_PARTY.md) and
[release checklist](docs/RELEASE.md). The binary installer includes third-party notices and corresponding source archives;
third-party assets retain their upstream licenses.

---

**Для русскоязычных пользователей:** выделите текст, нажмите Alt+Q, выберите коррекцию,
пунктуацию или перевод. Программа работает локально после установки моделей. Если исходное
поле изменилось либо не поддерживает UI Automation, автоматическая вставка не выполняется.
Английские и русские словари Windows должны быть установлены. Сборка и установка
моделей описаны выше; Python нужен только на этапе загрузки.
