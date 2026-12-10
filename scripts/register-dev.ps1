#Requires -Version 7
<#
.SYNOPSIS
  NotifyVox (Rust + Tauri 2) をビルドし、MSIX loose layout として登録する (開発用)。

.DESCRIPTION
  UserNotificationListener はパッケージ ID を持つプロセスからしか使えない (SPEC §3.2)。
  開発者モード ON の環境では、署名なしで AppxManifest.xml を直接登録できる。
  登録後は「スタートメニューの NotifyVox (Dev)」または -Launch で起動すること。
  (target 内の NotifyVox.exe を直接ダブルクリックするとパッケージ ID が付かない)

.PARAMETER Configuration
  Debug / Release

.PARAMETER Launch
  登録後にパッケージ経由で起動する

.PARAMETER Unregister
  登録解除のみ行う
#>
param(
    [ValidateSet('Debug', 'Release')] [string] $Configuration = 'Debug',
    [switch] $Launch,
    [switch] $Unregister
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$packageName = 'NotifyVox.Dev'

function Remove-DevPackage([switch] $PreserveData) {
    $existing = Get-AppxPackage -Name $packageName
    if ($existing) {
        Write-Host "既存の登録を解除: $($existing.PackageFullName)"
        Get-Process -Name NotifyVox -ErrorAction SilentlyContinue | Stop-Process -Force
        if ($PreserveData) {
            Remove-AppxPackage -Package $existing.PackageFullName -PreserveApplicationData
        } else {
            Remove-AppxPackage -Package $existing.PackageFullName
        }
    }
}

$devMode = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock' -ErrorAction SilentlyContinue).AllowDevelopmentWithoutDevLicense
if ($devMode -ne 1) {
    throw '開発者モードが無効です。設定 > システム > 開発者向け で有効化してください。'
}

if ($Unregister) {
    Remove-DevPackage
    return
}

Remove-DevPackage -PreserveData

Push-Location $root
try {
    Write-Host '[1/3] フロントエンドをビルド中 (npm run build)...'
    npm run build
    if ($LASTEXITCODE -ne 0) { throw 'フロントエンドのビルドに失敗しました' }

    Write-Host "[2/3] Rust/Tauri 2 バックエンドをビルド中 ($Configuration)..."
    $cargoToml = Join-Path $root 'src-tauri/Cargo.toml'
    if ($Configuration -eq 'Release') {
        cargo build --manifest-path $cargoToml --release --features custom-protocol
    } else {
        cargo build --manifest-path $cargoToml --features custom-protocol
    }
    if ($LASTEXITCODE -ne 0) { throw 'Cargo ビルドに失敗しました' }
}
finally {
    Pop-Location
}

$profileDir = if ($Configuration -eq 'Release') { 'release' } else { 'debug' }
$exePath = Join-Path $root "src-tauri/target/$profileDir/NotifyVox.exe"
if (-not (Test-Path -LiteralPath $exePath)) {
    throw "ビルド済み実行ファイルが見つかりません: $exePath"
}

$stageDir = Join-Path $root 'src-tauri/target/msix-dev'
if (Test-Path -LiteralPath $stageDir) {
    Remove-Item -LiteralPath $stageDir -Recurse -Force
}
New-Item -ItemType Directory -Path $stageDir -Force | Out-Null

Copy-Item -LiteralPath $exePath -Destination (Join-Path $stageDir 'NotifyVox.exe') -Force
Copy-Item -LiteralPath (Join-Path $root 'packaging/AppxManifest.xml') -Destination (Join-Path $stageDir 'AppxManifest.xml') -Force
Copy-Item -LiteralPath (Join-Path $root 'packaging/Assets') -Destination (Join-Path $stageDir 'Assets') -Recurse -Force

$manifest = Join-Path $stageDir 'AppxManifest.xml'
Write-Host "[3/3] loose layout を登録: $stageDir"
Add-AppxPackage -Register $manifest -ForceApplicationShutdown

$pkg = Get-AppxPackage -Name $packageName
Write-Host "登録完了: $($pkg.PackageFamilyName)"
Write-Host "AUMID   : $($pkg.PackageFamilyName)!NotifyVox"

if ($Launch) {
    Start-Process "shell:AppsFolder\$($pkg.PackageFamilyName)!NotifyVox"
}
