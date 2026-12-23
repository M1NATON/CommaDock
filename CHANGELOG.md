# Changelog

## 0.2.0

- Added keyboard navigation in the compact selection toolbar: Left/Right, Tab/Shift+Tab, Enter, Escape, and Ctrl+1/2/3.
- Improved capture of nested editable UI Automation controls, including Telegram's Qt input wrapper.
- Improved foreground activation and restoration; held activation keys and intervening user input cancel automatic replacement, preventing unintended submission.
- Russian punctuation uses marginalized model scores and conservative rules for ambiguous pauses/intention, including introductory modal words.
- Spelling suggestions are constrained to small, local single-word edits, with a word-preservation invariant for punctuation.
- Verified native synthetic keyboard replacement, Russian/English model operations, and regression tests.

## 0.1.0

- Initial Windows x64 release: local spelling, punctuation and bidirectional Russian-English translation, contextual toolbar, system tray and settings.
