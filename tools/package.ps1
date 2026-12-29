# Package the exact binary verified by the GUI test. No rebuild or network access.
param([Parameter(Mandatory=$true)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$ExpectedHash)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$dist = Join-Path $root 'dist'
$exe = Join-Path $dist 'QuietOffice.exe'
$stage = Join-Path $root ('target\package-' + [Guid]::NewGuid().ToString('N'))
$oldHome = $env:CARGO_HOME
Push-Location $root
try {
    $env:CARGO_HOME = Join-Path $root '.cargo-home'
    $version = [Diagnostics.FileVersionInfo]::GetVersionInfo($exe).ProductVersion
    if ($version -notmatch '^\d+\.\d+\.\d+$') { throw 'Invalid product version.' }
    $packageName = "QuietOffice-v$version-win-x64.zip"
    New-Item -ItemType Directory -Path (Join-Path $stage 'docs') -Force | Out-Null
    Copy-Item -LiteralPath $exe,'LICENSE','README.md','SECURITY.md' -Destination $stage
    Copy-Item -LiteralPath 'docs\DEVELOPMENT.md','docs\USAGE.ja.md' -Destination (Join-Path $stage 'docs')
    $hash = (Get-FileHash -LiteralPath (Join-Path $stage 'QuietOffice.exe') -Algorithm SHA256).Hash
    if ($hash -ne $ExpectedHash) { throw 'The executable changed after verification.' }
    & (Join-Path $PSScriptRoot 'package-licenses.ps1') -Destination $stage

    Add-Type -AssemblyName System.IO.Compression
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zipPath = Join-Path $dist $packageName
    $files = Get-ChildItem -LiteralPath $stage -File -Recurse | Sort-Object FullName
    $stream = [IO.File]::Create($zipPath)
    try {
        $archive = [IO.Compression.ZipArchive]::new($stream, [IO.Compression.ZipArchiveMode]::Create, $true)
        try {
            foreach ($file in $files) {
                $name = $file.FullName.Substring($stage.Length + 1).Replace('\','/')
                $entry = $archive.CreateEntry($name,[IO.Compression.CompressionLevel]::Optimal)
                $entry.LastWriteTime = [DateTimeOffset]::Parse('2000-01-01T00:00:00Z')
                $inputStream = $file.OpenRead()
                try {
                    $outputStream = $entry.Open()
                    try { $inputStream.CopyTo($outputStream) } finally { $outputStream.Dispose() }
                } finally { $inputStream.Dispose() }
            }
        } finally { $archive.Dispose() }
    } finally { $stream.Dispose() }
    $zipHash = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash
    $sums = @("$zipHash  $packageName","$hash  QuietOffice.exe")
    [IO.File]::WriteAllLines((Join-Path $dist 'SHA256SUMS.txt'),$sums,[Text.Encoding]::ASCII)
    Write-Output $sums
} finally {
    Pop-Location
    $env:CARGO_HOME = $oldHome
}
