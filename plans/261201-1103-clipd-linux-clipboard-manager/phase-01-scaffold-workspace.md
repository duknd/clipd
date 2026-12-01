---
phase: 1
title: "Scaffold workspace"
status: done
priority: P1
effort: "1d"
dependencies: []
---

# Phase 1: Scaffold workspace
<!-- Updated: Validation Session 1 - license/app id/GNOME 42+/KDE paste -->
<!-- Updated: Red Team Session 1 - CI pin ubuntu-22.04; layer-shell quyết định ở phase 8 -->

## Overview
Tạo repo `~/my_project/clipd`: Cargo workspace 2 crate, tooling, CI tối thiểu. Chưa có logic.

## Requirements
- Functional: `cargo run -p clipd -- --version` in version; `cargo test -p clipd-core` chạy được.
- Non-functional: rustfmt + clippy sạch; mọi file < 400 dòng; Rust stable (edition 2021).

## Architecture
```
clipd/
├── Cargo.toml                # [workspace] members = crates/*
├── crates/
│   ├── clipd-core/           # KHÔNG phụ thuộc GTK/Wayland/X11 → test nhanh
│   └── clipd/                # binary: app + backends + ui
├── extension/                # GNOME Shell extension, 2 UUID (phase 6)
├── packaging/                # deb/rpm/aur/tarball (phase 8)
├── data/                     # .desktop, D-Bus service, icon, autostart
└── docs/                     # README, hotkeys per DE, test-matrix
```
- 2 crate: core thuần Rust test không cần display server; backend + UI gộp 1 crate (YAGNI tách thêm).

## Related Code Files
- Create: `Cargo.toml`, `crates/clipd-core/{Cargo.toml,src/lib.rs}`, `crates/clipd/{Cargo.toml,src/main.rs}`, `rustfmt.toml`, `.gitignore`, `README.md`, `LICENSE`, `.github/workflows/ci.yml`, `docs/test-matrix.md` (khung bảng, các phase backend điền dần)

## Implementation Steps
1. `git init`, `cargo new --lib crates/clipd-core`, `cargo new crates/clipd`.
2. Deps nền: core → `rusqlite{bundled}`, `serde`, `toml`, `sha2`, `thiserror`, `log`, `unicode-normalization`; app → `gtk4{v4_6}`, `glib`, `gio`, `env_logger`, `async-channel`, `libc`, `clipd-core`. Backend deps thêm ở phase sau.
3. System deps dev: `libgtk-4-dev`. gtk4-layer-shell: feature `layer-shell` (mặc định tắt ở phase này; cách ship quyết định ở phase 8).
4. CI GitHub Actions **runs-on: ubuntu-22.04** (bắt API GTK > 4.6 sớm): `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test -p clipd-core`.
5. License **GPL-3.0-or-later** (`LICENSE` + SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`). App ID **`io.github.duknd.Clipd`** (GitHub `duknd`).

## Success Criteria
- [ ] `cargo build` OK trên Ubuntu 22.04 (GTK 4.6) *(chưa chạy local do host thiếu `libgtk-4-dev`)*
- [ ] CI xanh trên runner ubuntu-22.04 *(chưa push GitHub)*
- [x] README nêu mục tiêu, DE hỗ trợ, trạng thái pre-alpha
- [x] `cargo fmt --all -- --check`, `cargo clippy -p clipd-core --all-targets -- -D warnings`, `cargo test -p clipd-core` pass

## Risk Assessment
- GTK 4.6 cũ → pin feature `v4_6`, không dùng API mới hơn.
- gtk4-layer-shell không có trong apt Ubuntu 22.04/24.04 (chỉ từ 24.10) → xử lý ở phase 8.
