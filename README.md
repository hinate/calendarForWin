# calendarForWin

一款深度复刻 **macOS Liquid Glass（液态玻璃）** 视觉美学与交互体验的 Windows 桌面日历软件，基于 **Tauri v2 + Rust** 构建。

## 快速开始
1. 确保前端文件位于 `dist/index.html`（由 `macos_calendar.html` 复制而来）。
2. 安装 Rust 工具链与 Tauri CLI v2：`cargo install tauri-cli --version "^2.0.0"`。
3. 运行 `.\build_calendarForWin.ps1` 即可生成单文件安装包 `calendarForWin_1.0.0_x64-setup.exe`。
