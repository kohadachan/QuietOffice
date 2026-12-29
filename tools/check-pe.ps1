param([string[]]$Paths = @("$PSScriptRoot\..\dist\QuietOffice.exe"))
# Adapted from QuietPDF, copyright (c) 2026 QuietPDF contributors, MIT license.
$ErrorActionPreference = 'Stop'
# Read the PE32+ headers directly; no SDK inspection utility is required.
foreach ($path in $Paths) {
    $bytes = [IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $path).Path)
    $pe = [BitConverter]::ToInt32($bytes, 0x3c)
    if ([BitConverter]::ToUInt16($bytes, $pe + 4) -ne 0x8664) { throw "Expected Windows AMD64 binary $path" }
    $optional = $pe + 24
    if ([BitConverter]::ToUInt32($bytes, $pe) -ne 0x4550 -or
        [BitConverter]::ToUInt16($bytes, $optional) -ne 0x20b) { throw "Not PE32+: $path" }
    $flags = [BitConverter]::ToUInt16($bytes, $optional + 70)
    # HIGH_ENTROPY_VA, DYNAMIC_BASE, NX_COMPAT, GUARD_CF.
    if (($flags -band 0x4160) -ne 0x4160) { throw "Missing ASLR / DEP / CFG flags: $path" }
    $loadRva = [BitConverter]::ToUInt32($bytes, $optional + 112 + 10 * 8)
    $sections = [BitConverter]::ToUInt16($bytes, $pe + 6)
    $table = $optional + [BitConverter]::ToUInt16($bytes, $pe + 20)
    function Resolve-PeFileOffset([long]$Address, [long]$Length) {
        for ($i = 0; $i -lt $sections; $i++) {
            $section = $table + 40 * $i
            $rva = [BitConverter]::ToUInt32($bytes, $section + 12)
            $rawSize = [BitConverter]::ToUInt32($bytes, $section + 16)
            if ($Address -ge $rva -and $Address + $Length -le [long]$rva + $rawSize) {
                $offset = [BitConverter]::ToUInt32($bytes, $section + 20) + ($Address - $rva)
                if ($offset + $Length -le $bytes.Length) { return [int]$offset }
            }
        }
        throw "Invalid PE address in $path"
    }
    # Keep the standalone executable independent of the VC++ redistributable.
    $importRva = [BitConverter]::ToUInt32($bytes, $optional + 120)
    $importSize = [BitConverter]::ToUInt32($bytes, $optional + 124)
    $imports = Resolve-PeFileOffset $importRva $importSize
    $names = @()
    for ($entry = $imports; $entry + 20 -le $imports + $importSize; $entry += 20) {
        $nameRva = [BitConverter]::ToUInt32($bytes, $entry + 12)
        if ($nameRva -eq 0) { break }
        $start = Resolve-PeFileOffset $nameRva 1
        $end = [Array]::IndexOf($bytes, [byte]0, $start)
        if ($end -le $start) { throw "Invalid import name in $path" }
        $name = [Text.Encoding]::ASCII.GetString($bytes, $start, $end - $start)
        if ($name -match '^(VCRUNTIME|MSVCP|CONCRT|MSVCR\d|VCOMP\d|api-ms-win-crt-|ucrtbase)') {
            throw "Dynamic C/C++ runtime dependency $name in $path"
        }
        $names += $name
    }
    if (!$names.Count -or $entry + 20 -gt $imports + $importSize) { throw "Invalid import table in $path" }
    if ([BitConverter]::ToUInt32($bytes, $optional + 112 + 13 * 8)) {
        throw "Unexpected delay imports in $path. Review these dependencies before packaging."
    }
    Write-Host ("PE imports: " + ($names -join ', '))
    $loadOffset = Resolve-PeFileOffset $loadRva 148
    if ([BitConverter]::ToUInt32($bytes, $loadOffset) -lt 148) {
        throw "Missing CFG load configuration: $path"
    }
    $guard = [BitConverter]::ToUInt32($bytes, $loadOffset + 144)
    $functions = [BitConverter]::ToUInt64($bytes, $loadOffset + 136)
    $functionTable = [BitConverter]::ToUInt64($bytes, $loadOffset + 128)
    if (($guard -band 0x500) -ne 0x500 -or $functions -eq 0 -or $functionTable -eq 0) {
        throw "Missing CFG instrumentation / function table: $path"
    }
    Write-Host ("{0}: ASLR + high entropy / DEP / CFG; GuardFlags=0x{1:X}, functions={2}" -f
        [IO.Path]::GetFileName($path), $guard, $functions)
}
