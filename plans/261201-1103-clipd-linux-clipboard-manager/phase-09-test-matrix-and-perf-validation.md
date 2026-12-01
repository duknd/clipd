---
phase: 9
title: "Test matrix and perf validation"
status: in-review
priority: P1
effort: "3d"
dependencies: [8]
---

# Phase 9: Test matrix and perf validation
<!-- Updated: Validation Session 1 - license/app id/GNOME 42+/KDE paste -->
<!-- Updated: Red Team Session 1 - chỉ còn hiệu năng + regression (test từng môi trường đã chuyển vào phase 3/6/7/8); thêm kịch bản 50k item, ảnh 4K, latency khi đang ingest -->

## Overview
Chạy lại toàn bộ ma trận (regression, các hàng đã pass ở phase 3/6/7/8) và đo hiệu năng theo tiêu chí MVP; phát hành v0.1.0.

## Requirements
- Ma trận (regression): GNOME 42 Wayland, GNOME 42 X11, GNOME 46+ Wayland, GNOME 51, KDE Plasma 6 Wayland, Hyprland, Sway, KDE X11 (smoke), .deb trên Kubuntu.
- Hiệu năng:
  - Idle RSS < 40MB với 1k item **và** 50k item (TTL off); idle CPU ≈ 0% (`pidstat` 5 phút).
  - 20 ảnh 4K trong lịch sử: mở popup + cuộn, RSS vẫn < 40MB sau khi đóng popup.
  - Từ lúc nhấn phím tới frame đầu < 100ms: khi rảnh **và** khi đang ingest 1 ảnh 4K.
  - Search 10k < 20ms, 50k < 50ms; chọn → dán < 150ms.

## Architecture
- Môi trường: máy dev (GNOME 42), VM (GNOME 46/51, KDE 6, Kubuntu), nested compositor (Sway/Hyprland).
- `scripts/seed.sh` (10k/50k item text + 20 ảnh 4K qua `wl-copy`/`xclip`), `scripts/measure.sh` (RSS, CPU, latency từ log `RUST_LOG=clipd=debug`).

## Related Code Files
- Create: `scripts/seed.sh`, `scripts/measure.sh`
- Modify: `docs/test-matrix.md` (kết quả cuối), `README.md` (Supported environments theo kết quả thật)

## Implementation Steps
1. Seed + measure scripts.
2. Regression toàn ma trận; lỗi → sửa ở phase liên quan, chạy lại hàng lỗi.
3. Đo hiệu năng các kịch bản trên.
4. Chốt README, tag `v0.1.0`, release package.

## Success Criteria
- [ ] Toàn bộ ma trận pass hoặc có workaround ghi rõ
- [ ] Mọi chỉ số hiệu năng đạt
- [ ] Tag `v0.1.0` + release package

## Risk Assessment
- GTK4 RSS có thể ~35–50MB (GL renderer) → thử `GSK_RENDERER=cairo`/`ngl`, huỷ popup khi ẩn lâu; nếu vẫn vượt → báo user để quyết định (không tự hạ mục tiêu).
