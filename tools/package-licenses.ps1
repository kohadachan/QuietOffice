param([Parameter(Mandatory=$true)][string]$Destination)
$ErrorActionPreference = 'Stop'
$sysroot = & rustc --print sysroot
if ($LASTEXITCODE -ne 0 -or !$sysroot) { throw 'Cannot locate the Rust toolchain.' }
$version = & rustc --version
if ($LASTEXITCODE -ne 0 -or !$version) { throw 'Cannot determine the Rust version.' }
$library = Join-Path $sysroot 'share\doc\rust\COPYRIGHT-library.html'
if (!(Test-Path -LiteralPath $library -PathType Leaf) -or (Get-Item -LiteralPath $library).Length -eq 0) {
    throw 'Missing Rust standard library copyright notices.'
}
$notices = 'licenses/rust/COPYRIGHT-library.html'
New-Item -ItemType Directory -Path (Join-Path $Destination 'licenses/rust') -Force | Out-Null
Copy-Item -LiteralPath $library -Destination (Join-Path $Destination $notices)

$json = & cargo metadata --locked --offline --format-version 1 --filter-platform x86_64-pc-windows-msvc
if ($LASTEXITCODE -ne 0) { throw 'Cannot read the locked Windows dependencies.' }
$metadata = $json | ConvertFrom-Json
$lines = @('# Third-party software', '',
    "[Rust standard library copyright and license notices]($notices) for $version.", '',
    'Rust dependencies for Windows x64, including build dependencies. Versions come from Cargo.lock.', '',
    '| Crate | Version | License expression | License texts |', '| --- | --- | --- | --- |')
foreach ($pkg in ($metadata.packages | Sort-Object name,version)) {
    if ($pkg.name -eq 'quietoffice') { continue }
    $src = Split-Path $pkg.manifest_path
    $files = @(Get-ChildItem -LiteralPath $src -File | Where-Object Name -Match '^(LICENSE|LICENCE|COPYING|NOTICE|UNLICENSE)')
    if ($pkg.license_file) { $files += Get-Item -LiteralPath (Join-Path $src $pkg.license_file) }
    if (!$files.Count) { throw "Missing license for $($pkg.name) $($pkg.version)" }
    $relative = 'licenses/rust/' + $pkg.name + '-' + $pkg.version
    $folder = Join-Path $Destination $relative
    New-Item -ItemType Directory -Path $folder -Force | Out-Null
    foreach ($file in $files) { Copy-Item -LiteralPath $file.FullName -Destination $folder }
    $lines += "| $($pkg.name) | $($pkg.version) | $($pkg.license) | [$relative]($relative/) |"
}
[IO.File]::WriteAllLines((Join-Path $Destination 'THIRD_PARTY.md'),$lines,[Text.UTF8Encoding]::new($false))
