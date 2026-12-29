$ErrorActionPreference = 'Stop'
$projectRoot = $PSScriptRoot
$oldHome = $env:CARGO_HOME
$oldFlags = $env:CARGO_ENCODED_RUSTFLAGS
$oldTarget = $env:CARGO_TARGET_DIR
Push-Location $projectRoot
try {
    $rustSysroot = (& rustc --print sysroot).Trim()
    $rustLinker = Join-Path $rustSysroot 'lib\rustlib\x86_64-pc-windows-msvc\bin\rust-lld.exe'
    if (-not (Test-Path -LiteralPath $rustLinker)) { throw "Rust linker not found at $rustLinker" }

    $env:CARGO_HOME = Join-Path $projectRoot '.cargo-home'
    $env:CARGO_TARGET_DIR = Join-Path $projectRoot 'target'
    # Preserve spaces in paths. Do not embed the local checkout or toolchain path.
    $env:CARGO_ENCODED_RUSTFLAGS = @(
        '-C', "linker=$rustLinker", '-C', 'target-feature=+crt-static',
        '-C', 'control-flow-guard=yes', '-C', 'link-arg=/Brepro',
        '--remap-path-prefix', "$projectRoot=/quietoffice",
        '--remap-path-prefix', "$($projectRoot.Replace('\', '/'))=/quietoffice",
        '--remap-path-prefix', "$rustSysroot=/toolchain"
    ) -join [char]31
    & cargo build --offline --release --locked
    if ($LASTEXITCODE -ne 0) { throw 'Release build failed. Run cargo fetch --locked in the project cache first.' }
    $exe = Join-Path $projectRoot 'target\release\quietoffice.exe'
    & (Join-Path $projectRoot 'tools\check-pe.ps1') -Paths $exe
    $dist = Join-Path $projectRoot 'dist'
    New-Item -ItemType Directory -Force -Path $dist | Out-Null
    Copy-Item -Force -LiteralPath $exe -Destination (Join-Path $dist 'QuietOffice.exe')
    Write-Host "Built $dist\QuietOffice.exe"
} finally {
    Pop-Location
    $env:CARGO_HOME = $oldHome
    $env:CARGO_ENCODED_RUSTFLAGS = $oldFlags
    $env:CARGO_TARGET_DIR = $oldTarget
}
