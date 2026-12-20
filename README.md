# Automator

A standalone native Arabic RTL desktop application for automating and comparing coding-agent model benchmarks, built in Rust with [`anomalyco/rune`](https://github.com/anomalyco/rune).

## Features

- **Native Arabic RTL Dashboard:** 3-column layout (`الاختبارات` | `جارٍ العمل عليها` + `التالي` | `انتهت` + `تحتاج متابعة`) with `itf Qomra Arabic` typography, `#febc58` primary accent, and native GPU zoom (`Ctrl + +` / `Ctrl + -` / `Ctrl + 0`).
- **5 Coding-Agent Adapters:** `opencode`, `claude`, `codex`, `pi`, and `agy` (Antigravity CLI), using each tool's existing local authentication.
- **Controlled Concurrency & Queueing:** Global max concurrency cap + max 1 concurrent test per model, immediate run (`▶`), FIFO queueing (`↑`), clean stop (`||`), session resume (`متابعة`), and crash recovery (`انقطع`).
- **Model-First Benchmark Layout:** Each model gets one unsuffixed folder (`<root>/<model-slug>/<test-slug>[-v2, -v3...]`) with an automatic `git` baseline commit before agent execution.
- **Templates & Environment Variables:** Reusable setup environments (`البيئات`) with shell steps and custom `KEY=VALUE` environment variables injected across setup, agent execution, and post-steps.
- **Rich Run Inspection (`معلومات الاختبار`):** Token breakdown, duration, USD cost (manual override → locally cached `models.dev` rates → tool-reported cost), ANSI-cleaned & `stream-json` decoded Markdown logs, and one-click `kitty` / native session launchers.
- **MCP-Ready Core:** Single WAL-mode SQLite database (`~/.local/share/automator/automator.db`) managed by the UI-agnostic `automator-core` crate.

## Requirements

- Rust toolchain (`rust-toolchain.toml` pins `1.99.1`)
- `git` and `kitty` (configurable in Settings)
- One or more supported agent CLIs on `PATH`: `opencode`, `claude`, `codex`, `pi`, `agy`

## Build & Run

```bash
# Development
cargo run -p automator-gui

# Release binary
cargo build --release -p automator-gui
./target/release/automator-gui
```

### Tests

```bash
# Unit & headless Rune UI tests
cargo test --workspace

# Live CLI & models.dev integration tests (ignored by default)
cargo test -p automator-core --test live_e2e -- --ignored --nocapture
```

## Keyboard Shortcuts

| Shortcut | Action |
|---|---|
| `؟` / `?` | Open shortcuts help |
| `Esc` | Close active modal / popover |
| `Ctrl + +` / `Ctrl + -` / `Ctrl + 0` | Zoom in / zoom out / reset |
| `↑` / `↓` or `j` / `k` | Navigate tests |
| `Enter` | Customize selected test |
| `n` | New test |
| `m` | Toggle model / preset picker |
| `,` | Open settings |

## License

[MIT](LICENSE)
