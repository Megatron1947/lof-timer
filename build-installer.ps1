# lof-timer 安装包构建脚本 (P5)
# 用法:
#   .\build-installer.ps1              # 构建 NSIS + MSI 两种安装包
#   .\build-installer.ps1 -Nsis        # 仅 NSIS
#   .\build-installer.ps1 -Msi         # 仅 MSI
#
# 依赖:
#   NSIS 3.x  (makensis.exe, 含 SimpChinese.nlf) —— 默认探测 C:\Users\Public\nsis
#   WiX 3.14  (candle/light)                    —— 默认探测 C:\Users\Public\wix314
#   可通过环境变量 NSISDIR / WIX 覆盖, 或用 -NsisDir/-WixDir 参数指定

param(
    [switch]$Nsis,
    [switch]$Msi,
    [string]$NsisDir = $env:NSISDIR,
    [string]$WixDir  = $env:WIX,
    # 安装包版本号 (写入 NSIS DisplayVersion); 缺省取 Cargo.toml version.
    [string]$AppVersion
)

$ErrorActionPreference = "Stop"
$Root = $PSScriptRoot
if (-not $Nsis -and -not $Msi) { $Nsis = $true; $Msi = $true }

# ---- 1. cargo build (release) ----
Write-Host "== cargo build --release ==" -ForegroundColor Cyan
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
$Exe = Join-Path $Root "target\release\lof-timer.exe"

# ---- 1.5 版本号: 缺省从 Cargo.toml 读取 (CI 传 tag 版本覆盖) ----
if (-not $AppVersion) {
    $CargoToml = Get-Content (Join-Path $Root "Cargo.toml") -Raw
    if ($CargoToml -match '(?m)^version\s*=\s*"([^"]+)"') { $AppVersion = $Matches[1] }
    else { throw "cannot read version from Cargo.toml" }
}
Write-Host "== App version: $AppVersion ==" -ForegroundColor Cyan

# ---- 2. NSIS ----
if ($Nsis) {
    Write-Host "== NSIS installer ==" -ForegroundColor Cyan
    if (-not $NsisDir) {
        foreach ($c in @("C:\Users\Public\nsis", "C:\Program Files (x86)\NSIS")) {
            if (Test-Path (Join-Path $c "Bin\makensis.exe")) { $NsisDir = $c; break }
        }
    }
    if (-not $NsisDir) { throw "makensis not found; set -NsisDir or NSISDIR" }
    & (Join-Path $NsisDir "Bin\makensis.exe") "/DAPP_VERSION=$AppVersion" (Join-Path $Root "installer\lof-timer.nsi")
    if ($LASTEXITCODE -ne 0) { throw "makensis failed" }
}

# ---- 3. MSI (WiX) ----
if ($Msi) {
    Write-Host "== MSI installer (WiX) ==" -ForegroundColor Cyan
    if (-not $WixDir) {
        foreach ($c in @("C:\Users\Public\wix314")) {
            if (Test-Path (Join-Path $c "light.exe")) { $WixDir = $c; break }
        }
    }
    if (-not $WixDir) { throw "WiX not found; set -WixDir or WIX" }

    # cargo-wix 生成/更新 wix\main.wxs + 编译 wixobj (跳过重复 cargo build)
    # --version 覆盖 MSI ProductVersion (缺省取 Cargo.toml, CI 传 tag 版本)
    cargo wix --bin-path $WixDir --no-build --version $AppVersion
    if ($LASTEXITCODE -ne 0) { throw "cargo wix failed" }

    # light.exe 手动链接: WixUIExtension + MSZIP high 压缩
    # (cargo-wix 默认不带扩展且 cab 无压缩, MSI 会大 ~30%)
    $WixObj = Join-Path $Root "target\wix\main.wixobj"
    $OutMsi = Join-Path $Root "target\wix\lof-timer.msi"
    & (Join-Path $WixDir "light.exe") `
        -ext (Join-Path $WixDir "WixUIExtension.dll") `
        -dcl:high `
        -out $OutMsi $WixObj
    if ($LASTEXITCODE -ne 0) { throw "light.exe failed" }
}

# ---- 4. 汇总 ----
Write-Host "`n== Artifacts ==" -ForegroundColor Green
Get-ChildItem (Join-Path $Root "target\release\lof-timer-installer.exe"), `
              (Join-Path $Root "target\wix\lof-timer.msi") -ErrorAction SilentlyContinue |
    ForEach-Object { "{0,10:N2} MB  {1}" -f ($_.Length / 1MB), $_.FullName }