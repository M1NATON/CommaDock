# Building the Windows installer

Use Windows 10/11 x64, Rust MSVC, Visual Studio 2022 C++ tools and Windows SDK. The application uses release Cargo settings and runs without Rust or Python installed on the target machine.

1. Download the pinned assets with `python scripts/setup_assets.py` after installing its one-time Python requirements; verify with `--check`.
2. Install or extract official Inno Setup 7 (the compiler can be portable; see https://jrsoftware.org/inno-setup/downloads). Keep this build tool outside the application.
3. Locate the x64 `Microsoft.VC143.CRT` directory in the licensed Visual Studio installation's Redist tree. Use only its redistributable, Microsoft-signed binaries.
4. Prepare the separate `docs/binary-release` notice inventory. It must include the resolved Windows x64 Cargo graph from `cargo metadata --locked --filter-platform x86_64-pc-windows-msvc --manifest-path app/Cargo.toml`, complete third-party license/notice texts, exact MPL-covered source archives, original model license/provenance files, and the official ONNX notices. See `docs/THIRD_PARTY.md` for sources and `installer/REDISTRIBUTABLES.md` for Microsoft and Inno terms. See [the reproducibility recipe](../docs/BINARY-NOTICES.md). The generated notice inventory is ignored by Git; the installer must not be built for public distribution until it is complete and verified. Do not equate metadata with legal clearance.
5. Commit the reviewed source locally, then run:

```powershell
.\scripts\build-installer.ps1 -InnoCompiler 'path\to\ISCC.exe' -VCRedistDir 'path\to\Microsoft.VC143.CRT'
```

The standalone local x64 installer, exact source archive inside the payload, and SHA-256 checksum are generated under `dist`. Pass `-Public` to generate the public setup under `dist/public`, excluding the three RUPunct files from redistribution and fetching them from the pinned original-source revision at installation, with size and SHA-256 verification. The default installation is per-user, with a choice of directory, start-menu shortcut, optional desktop shortcut, and standard Windows uninstaller. It contains the locked offline model and runtime payload; no Python, Rust or API key is required on the recipient's machine. No auto-start or global runtime installation is performed.

## Smoke test

Close every CommaDock instance, ensure no previous installation exists, then run:

```powershell
.\scripts\smoke-installer.ps1 -InstallerPath '.\dist\CommaDock-Setup-0.2.0-x64.exe'
```

This installs into a unique test directory, validates the installation registration and every payload hash, runs the installed executable's actual model self-test without environment overrides, then uninstalls. Logs remain under `dist/smoke-*`. It refuses to modify an existing installation. This test is not a clean-VM compatibility guarantee or proof of arbitrary app UIA coverage.

The installer is currently unsigned. Windows can display a SmartScreen warning. Do not ask users to disable system protections. Public builds use the direct RUPunct download. The notice bundle preserves the original exact SeaHash MIT crate source, metadata and permission terms; no separate copyright line was recoverable from that release. Review all third-party notices and do not invent attribution.
