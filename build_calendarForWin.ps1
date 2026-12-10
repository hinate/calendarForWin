<#
.SYNOPSIS
calendarForWin 一键整合工程目录并打包生成 Windows 单文件 .exe 安装包
#>

$ErrorActionPreference = "Stop"
Write-Host "=== calendarForWin 工程整合与打包工具 ===" -ForegroundColor Cyan

$dirs = @("dist", "src-tauri/src", "src-tauri/capabilities", "src-tauri/icons")
foreach ($d in $dirs) {
    if (-not (Test-Path $d)) {
        New-Item -ItemType Directory -Path $d -Force | Out-Null
    }
}

if (Test-Path "macos_calendar.html") {
    Copy-Item "macos_calendar.html" "dist/index.html" -Force
    Write-Host "[OK] 已复制 macos_calendar.html -> dist/index.html" -ForegroundColor Green
} elseif (-not (Test-Path "dist/index.html")) {
    throw "未找到 macos_calendar.html 或 dist/index.html，请先将前端文件放入目录！"
}

if (Test-Path "src/main.rs") {
    Copy-Item "src/main.rs" "src-tauri/src/main.rs" -Force
    Write-Host "[OK] 已复制 src/main.rs -> src-tauri/src/main.rs" -ForegroundColor Green
}

if ((Test-Path "app-icon.png") -and (-not (Test-Path "src-tauri/icons/icon.ico"))) {
    Write-Host "[INFO] 检测到 app-icon.png，正在自动生成 Windows 图标集..." -ForegroundColor Yellow
    cargo tauri icon app-icon.png
}
if (-not (Test-Path "src-tauri/icons/icon.ico")) {
    Write-Host "[WARN] 尚未放置 src-tauri/icons/icon.ico（可将图标保存为 app-icon.png 后重跑本脚本）" -ForegroundColor Yellow
}

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    throw "未检测到 Rust/Cargo，请先前往 https://rustup.rs 安装 Rust 工具链。"
}

Write-Host "[INFO] 正在编译并打包 calendarForWin 单文件安装包 (.exe)..." -ForegroundColor Cyan
cargo tauri build

$nsisDir = "src-tauri/target/release/bundle/nsis"
if (Test-Path $nsisDir) {
    Write-Host "=== 打包成功！安装包位于: $nsisDir ===" -ForegroundColor Green
    Get-ChildItem $nsisDir -Filter "*.exe" | ForEach-Object { Write-Host " -> $($_.FullName)" -ForegroundColor Green }
}
