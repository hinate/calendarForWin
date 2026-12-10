<#
.SYNOPSIS
将 D:\calendarForWin\ 中的完整源码整理并推送至 https://github.com/hinate/calendarForWin.git
#>

$ErrorActionPreference = "Stop"
$ProjectDir = "D:\calendarForWin"
$RepoUrl = "https://github.com/hinate/calendarForWin.git"

Write-Host "=== calendarForWin 本地 Git 一键提交上传工具 ===" -ForegroundColor Cyan

if (-not (Test-Path $ProjectDir)) {
    New-Item -ItemType Directory -Path $ProjectDir -Force | Out-Null
    Write-Host "[INFO] 已自动创建目录: $ProjectDir" -ForegroundColor Yellow
}
Set-Location $ProjectDir

if (-not (Get-Command git -ErrorAction SilentlyContinue)) {
    throw "未检测到 Git，请先安装 Git for Windows: https://git-scm.com/download/win"
}

$gitUser = git config user.name
$gitEmail = git config user.email
if (-not $gitUser) {
    $inputUser = Read-Host "未检测到 Git 用户名，请输入（默认 hinate）"
    if ([string]::IsNullOrWhiteSpace($inputUser)) { $inputUser = "hinate" }
    git config user.name $inputUser
}
if (-not $gitEmail) {
    $inputEmail = Read-Host "未检测到 Git 邮箱，请输入你的 GitHub 邮箱"
    if ([string]::IsNullOrWhiteSpace($inputEmail)) { $inputEmail = "hinate@users.noreply.github.com" }
    git config user.email $inputEmail
}

if (Test-Path "macos_calendar.html") {
    New-Item -ItemType Directory -Path "dist" -Force | Out-Null
    Copy-Item "macos_calendar.html" "dist/index.html" -Force
}

if (-not (Test-Path ".git")) {
    git init
    git branch -M main
}

$remotes = git remote
if ($remotes -contains "origin") {
    git remote set-url origin $RepoUrl
} else {
    git remote add origin $RepoUrl
}

git add .
$status = git status --porcelain
if ($status) {
    $commitMsg = Read-Host "请输入本次提交说明（直接回车使用默认说明）"
    if ([string]::IsNullOrWhiteSpace($commitMsg)) {
        $commitMsg = "feat: initial open-source release of calendarForWin v1.0.0"
    }
    git commit -m $commitMsg
} else {
    Write-Host "[INFO] 工作区无新增改动，直接执行推送..." -ForegroundColor Yellow
}

Write-Host "[INFO] 正在推送到 $RepoUrl (分支: main)..." -ForegroundColor Cyan
git push -u origin main
if ($LASTEXITCODE -ne 0) {
    Write-Host "[WARN] 检测到远程仓库可能已有初始提交，尝试拉取并合并后再推送..." -ForegroundColor Yellow
    git pull origin main --rebase --allow-unrelated-histories
    git push -u origin main
}

Write-Host "=== 上传成功！仓库地址: https://github.com/hinate/calendarForWin ===" -ForegroundColor Green
