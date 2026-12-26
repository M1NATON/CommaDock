# Changelog

## 0.4.3

- Add Ctrl+Shift+Q as a toolbar shortcut without triggering Quit when selected.
- Register the tray and hotkeys while the interface loads.
- Show settings after the initial layout to avoid flashing an empty window.

## 0.4.2

- Fix silent update installation and restart on Windows, including paths with spaces.
- If updating from 0.4.0 or 0.4.1 fails, exit CommaDock from the tray and run the new installer manually.

## 0.4.1

- Bundle Russian and English Hunspell dictionaries for offline spelling, including mixed-language text and missing spaces.
- Improve selection capture in Windows Edit and RichEdit fields and clarify toolbar errors.

## 0.4.0

- Preview changes before replacing a selection, recover the last result and undo a verified replacement.
- Added direct shortcuts, startup options, a personal dictionary and application exclusions.
- Added case conversion, keyboard layout correction, space cleanup and typography tools.
- Process mixed-language paragraphs and long sentences while preserving technical fragments, indentation and line endings.
- Reuse local models between operations and verify downloaded installers in the background.

## 0.3.0

- Added update checking against the public GitHub release feed (`api.github.com/repos/M1NATON/CommaDock/releases/latest`).
- The downloaded installer is verified by size and SHA-256 (release asset digest, cross-checked with the published `SHA256SUMS.txt`) before it is stored under `%LOCALAPPDATA%\CommaDock\updates` or launched; a mismatch removes the file.
- Settings → Обновления: current version, manual check, download, install and restart; automatic check on startup, switchable in Settings.
- Tray: «Проверить обновления…» and a balloon notice when a newer version is published.
- The installer refuses to downgrade a newer installed version.
- Uses the already locked `serde_json` and `sha2` crates plus the already linked `windows` WinHTTP bindings, so no new packages or notice inventory changes.
- Automatic in-place installation is offered only for an installed copy; portable builds open the release page.

## 0.2.0

- Added keyboard navigation in the compact selection toolbar: Left/Right, Tab/Shift+Tab, Enter, Escape, and Ctrl+1/2/3.
- Improved capture of nested editable UI Automation controls, including Telegram's Qt input wrapper.
- Improved foreground activation and restoration; held activation keys and intervening user input cancel automatic replacement, preventing unintended submission.
- Russian punctuation uses marginalized model scores and conservative rules for ambiguous pauses/intention, including introductory modal words.
- Spelling suggestions are constrained to small, local single-word edits, with a word-preservation invariant for punctuation.
- Verified native synthetic keyboard replacement, Russian/English model operations, and regression tests.

## 0.1.0

- Initial Windows x64 release: local spelling, punctuation and bidirectional Russian-English translation, contextual toolbar, system tray and settings.
