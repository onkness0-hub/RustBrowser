# SPDX-License-Identifier: MIT
#
# Сборка и запуск RustBrowser.
#
# Примеры:
#   .\build.ps1              # отладочная сборка
#   .\build.ps1 -Release     # релизная сборка; готовый exe копируется в папку проекта
#   .\build.ps1 -Release -Run
#   .\build.ps1 -Test        # запустить тесты логики
#
# Готовый файл всегда появляется рядом со скриптом: RustBrowser\RustBrowser.exe
#
# Скрипт сам выбирает тулчейн Rust:
#   * если установлен компоновщик Visual Studio (MSVC) — обычный stable;
#   * иначе — GNU-тулчейн Rust + MinGW-w64 (WinLibs).
#
# С GNU-тулчейном каталог сборки выносится в %LOCALAPPDATA%\RustBrowser-target:
# компоновщик MinGW плохо переваривает кириллицу в пути к проекту.

param(
    [switch]$Run,
    [switch]$Release,
    [switch]$Test
)

$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

function Test-MsvcLinker {
    if (Get-Command link.exe -ErrorAction SilentlyContinue) {
        return $true
    }
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    if (Test-Path $vswhere) {
        $vs = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath 2>$null
        if ($LASTEXITCODE -eq 0 -and $vs) {
            return $true
        }
    }
    return $false
}

function Find-WinLibs {
    $packages = Join-Path $env:LOCALAPPDATA 'Microsoft\WinGet\Packages'
    if (-not (Test-Path $packages)) {
        return $null
    }
    $candidate = Get-ChildItem $packages -Directory -Filter 'BrechtSanders.WinLibs*' -ErrorAction SilentlyContinue |
        ForEach-Object { Join-Path $_.FullName 'mingw64\bin' } |
        Where-Object { Test-Path (Join-Path $_ 'gcc.exe') } |
        Select-Object -First 1
    return $candidate
}

$toolchain = @()
$used_gnu = $false
if (-not (Test-MsvcLinker)) {
    $winlibs = Find-WinLibs
    if (-not $winlibs) {
        throw 'Не найден компоновщик. Установите Visual Studio Build Tools либо WinLibs: winget install BrechtSanders.WinLibs.POSIX.UCRT'
    }
    $env:PATH = "$winlibs;$env:PATH"
    $toolchain = @('+stable-x86_64-pc-windows-gnu')
    $used_gnu = $true
}

if ($used_gnu -and -not $env:CARGO_TARGET_DIR) {
    $env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA 'RustBrowser-target'
}
$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $PSScriptRoot 'target' }

if ($Test) {
    & cargo @toolchain test
    exit $LASTEXITCODE
}

$cargoArgs = @('build')
if ($Release) {
    $cargoArgs += '--release'
}

& cargo @toolchain @cargoArgs
if ($LASTEXITCODE -ne 0) {
    exit $LASTEXITCODE
}

$profile = if ($Release) { 'release' } else { 'debug' }
$exe = Join-Path $targetDir "$profile\RustBrowser.exe"
$localExe = Join-Path $PSScriptRoot 'RustBrowser.exe'
Copy-Item -LiteralPath $exe -Destination $localExe -Force
Write-Host "Готово: $localExe"
Write-Host "Сборка: $exe"

if ($Run) {
    Start-Process -FilePath $localExe -WorkingDirectory $PSScriptRoot
}