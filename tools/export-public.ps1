param([string]$Destination = (Join-Path $PSScriptRoot '..\public-work\public-source'))
# Adapted from QuietPDF, copyright (c) 2026 QuietPDF contributors, MIT license.
$ErrorActionPreference = 'Stop'
$source = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$destinationRoot = [IO.Path]::GetFullPath($Destination)
if (Test-Path -LiteralPath $destinationRoot) { throw 'Choose a new empty export directory.' }
$files = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'public-files.txt') -Encoding UTF8
foreach ($relative in $files) {
    if ([string]::IsNullOrWhiteSpace($relative)) { continue }
    if ($relative -match '(^/|^\\|:|(^|[\\/])\.\.([\\/]|$)|(^|[\\/])\.git([\\/]|$))') { throw "Unsafe entry: $relative" }
    $inputPath = [IO.Path]::GetFullPath((Join-Path $source $relative))
    $outputPath = [IO.Path]::GetFullPath((Join-Path $destinationRoot $relative))
    if (-not $inputPath.StartsWith($source + '\', [StringComparison]::OrdinalIgnoreCase) -or
        -not $outputPath.StartsWith($destinationRoot + '\', [StringComparison]::OrdinalIgnoreCase)) {
        throw "Export path escapes its root: $relative"
    }
    if (-not (Test-Path -LiteralPath $inputPath -PathType Leaf)) { throw "Missing public file: $relative" }
    New-Item -ItemType Directory -Force -Path ([IO.Path]::GetDirectoryName($outputPath)) | Out-Null
    Copy-Item -LiteralPath $inputPath -Destination $outputPath
}
Write-Host "Exported public source to $destinationRoot. Review it before initializing a separate Git repository."
