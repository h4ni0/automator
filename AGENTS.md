## Automator

A standalone native desktop app to automate and compare coding-agent model benchmarks.

## Tech Stack

- Rust (`rust-toolchain.toml`) + `anomalyco/rune` (`rune-kit` for Markdown).
- `crates/automator-core` stays UI-agnostic so a future MCP server can reuse it directly.
- `crates/automator-gui` is the Rune desktop app.

## Design & UX

- Arabic native, RTL only (`itf Qomra Arabic`, primary `#febc58`).
- Minimal dark UI, subtle column dividers, tight radii, solid icons, pointer cursor on clickable elements.
- Top-bar model selector filters queued/finished/attention runs; active running tests stay visible.

## Architecture Rules

- Direct in-app `tokio` child processes only — don't overengineer (no daemons, IPC, tmux, or herdr).
- Single SQLite DB (`~/.local/share/automator/automator.db`); keep logs/prompts outside `project_dir`.
- Model-first layout: `<root>/<model-slug>/<test-slug>[-vN]` — never suffix the model folder.
- Global concurrency cap (multiple tests for the same model may run concurrently).
- `models.dev` pricing sync is manual only (never automatic).
- Prefer Bun for JS/Next.js templates.

## Important

- Stability and robustness are essential.
- Don't write useless tests (only test important logic); keep live CLI/network tests `#[ignore]`.
- Verify UI changes visually with debug-build Rune snapshots (`cargo run -p automator-gui -- --scene <name> --snap <file>.png`).
