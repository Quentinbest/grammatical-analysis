# Near-term non-goals

This document records scope boundaries for `grammatical-analysis`. Do not open PRs or architecture plans for these items until the revisit condition for that item is met.

## 1. Windows and Linux ports

Do not port the desktop shell, global text capture, or floating windows to Windows UIA or Linux Wayland and X11.

Native macOS AppKit and Accessibility behavior (`src-tauri/src/os/macos_native.m`, `src-tauri/src/os/clipboard/`, and `src-tauri/src/os/selection_monitor/`) delivers a large part of the product value. Splitting engineering time across three desktop toolkits before macOS distribution is signed, notarized, and stable lowers quality on every platform.

Revisit condition: macOS notarized Universal DMG releases, in-place auto-updates, and TCC Accessibility upgrades are verified in production and the core macOS backlog is quiet.

## 2. Full-text dictionary engines and extra dictionary formats

Do not integrate Xapian full-text search or add parsers for StarDict, DSL, or ZIM.

GoldenDict-ng already serves users who want an encyclopedic multi-format dictionary suite. This app targets Chinese EFL learners, and the existing stack of ECDICT (`src-tauri/src/dict/mod.rs`), Kaikki (`src-tauri/src/dict/kaikki.rs`), and MDict v1 and v2 with zlib and LZO1X (`src-tauri/src/dict/mdict/`) covers that audience. Keep dictionary work focused on correctness, morphology, and stability within those three sources.

Revisit condition: concrete learner demand shows a gap that ECDICT, Kaikki, and MDict v1 and v2 cannot cover.

## 3. Custom cloud sync backend and user accounts

Do not build user accounts, authentication, cloud storage servers, or a custom sync backend.

Running a cloud backend adds authentication, GDPR and PIPL compliance, server operations, and recurring hosting costs. Keep the app local-first with SQLite (`src-tauri/src/storage/`), local database or JSON backups (including user-managed iCloud Drive folders for snapshots), and AnkiConnect (`src-tauri/src/ankiconnect.rs`). Never point a live WAL-mode SQLite database directly at an iCloud Drive synced directory.

Revisit condition: the project deliberately changes business model from a local-first desktop app to a hosted service.

## 4. Removing `macOSPrivateApi` for Mac App Store submission

Do not remove `macOSPrivateApi: true` in `src-tauri/tauri.conf.json` or rewrite text capture to target the Mac App Store (MAS).

Global `CGEventTap` monitoring and cross-app `AXUIElement` reading are incompatible with the MAS App Sandbox regardless of `macOSPrivateApi`. Distribute directly as a Developer ID signed and notarized Universal DMG, following the model used by PopClip Direct Edition and Easydict.

Keep private API usage isolated behind a clean feature flag so a future macOS upgrade that breaks `WKWebView` transparency cannot block startup or an emergency release.

Revisit condition: none for MAS while cross-app selection capture remains a core feature.
