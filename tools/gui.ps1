param([string]$Executable = (Join-Path $PSScriptRoot '..\dist\QuietOffice.exe'))
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
$exe = (Resolve-Path -LiteralPath $Executable).Path
$session = Join-Path $root ('target\gui\run-' + [Guid]::NewGuid().ToString('N'))
$inputs = Join-Path $session 'inputs'
$driver = Join-Path $session 'GuiCheck.exe'
New-Item -ItemType Directory -Path $inputs -Force | Out-Null
$prior = $env:QUIETOFFICE_GUI_FIXTURES
$homeBefore = $env:CARGO_HOME
Push-Location $root
try {
    $env:QUIETOFFICE_GUI_FIXTURES = '1'
    $env:CARGO_HOME = Join-Path $root '.cargo-home'
    & cargo test --offline --locked --quiet
    if ($LASTEXITCODE -ne 0) { throw 'Could not generate GUI fixtures.' }
    & $compiler /nologo /target:exe /codepage:65001 "/out:$driver" /r:System.Drawing.dll tools\GuiCheck.cs
    if ($LASTEXITCODE -ne 0) { throw 'Could not build the GUI test driver.' }
    $names = 'book.xls','controls.xls','validation.xlsx','pictures.xlsx','changes.doc','table.docx','vertical2.docx','vertical3.docx',
        'slides.ppt','contrast.pptx','rotate.pptx','chart.pptx','org.pptx','fade.pptx'
    foreach ($name in $names) {
        Copy-Item -LiteralPath (Join-Path 'target\gui\fixtures' $name) -Destination $inputs
    }
    $unicodeName = [string][char]0x8868 + [char]0x793a + ' ' + [char]0x78ba + [char]0x8a8d + '.pptx'
    foreach ($name in $unicodeName,'reload.pptx') {
        Copy-Item -LiteralPath (Join-Path $inputs 'contrast.pptx') -Destination (Join-Path $inputs $name)
    }
    [IO.File]::WriteAllBytes((Join-Path $inputs 'broken.xlsx'), [byte[]](80,75,3,4))
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    Add-Type -AssemblyName System.IO.Compression
    Add-Type -AssemblyName System.Drawing
    function New-OfficeTestInput([string]$From, [string]$Name, [string]$Part, [string]$Xml) {
        $path = Join-Path $inputs $Name
        if ($From -ne $Name) { Copy-Item -LiteralPath (Join-Path $inputs $From) -Destination $path }
        $archive = [IO.Compression.ZipFile]::Open($path,[IO.Compression.ZipArchiveMode]::Update)
        try {
            $archive.GetEntry($Part).Delete()
            $writer = [IO.StreamWriter]::new($archive.CreateEntry($Part).Open(),[Text.UTF8Encoding]::new($false))
            try { $writer.Write($Xml) } finally { $writer.Dispose() }
        } finally { $archive.Dispose() }
    }
    $slide = 'ppt/slides/slide3.xml'
    New-OfficeTestInput 'contrast.pptx' 'cards.pptx' $slide @'
<sld showMasterSp="0"><cSld><bg><bgPr><solidFill><srgbClr val="111111"/></solidFill></bgPr></bg><spTree>
<sp><cNvPr id="7"/><spPr><xfrm><off x="952500" y="952500"/><ext cx="3810000" cy="2571750"/></xfrm>
<solidFill><srgbClr val="FFFFFF"/></solidFill></spPr></sp>
<sp><cNvPr id="8"/><spPr><xfrm><off x="952500" y="952500"/><ext cx="3810000" cy="1143000"/></xfrm>
<noFill/></spPr><txBody><bodyPr anchor="ctr"/><p><pPr algn="ctr"/>
<r><rPr sz="2400"/><t>Light card</t></r></p></txBody></sp>
<sp><cNvPr id="9"/><spPr><xfrm><off x="952500" y="2381250"/><ext cx="3810000" cy="1143000"/></xfrm>
<solidFill><srgbClr val="152840"/></solidFill></spPr></sp>
<sp><cNvPr id="10"/><spPr><xfrm><off x="952500" y="2381250"/><ext cx="3810000" cy="1143000"/></xfrm>
<noFill/></spPr><txBody><bodyPr anchor="ctr"/><p><pPr algn="ctr"/>
<r><rPr sz="2400"/><t>Dark card</t></r></p></txBody></sp>
</spTree></cSld></sld>
'@
    New-OfficeTestInput 'contrast.pptx' 'layers.pptx' $slide @'
<sld showMasterSp="0"><cSld><spTree>
<sp><cNvPr id="9"/><spPr><xfrm><off x="952500" y="952500"/><ext cx="3810000" cy="1143000"/></xfrm>
<solidFill><srgbClr val="142850"/></solidFill></spPr><txBody><bodyPr anchor="ctr"/><p><pPr algn="ctr"/>
<r><rPr sz="2400"><solidFill><srgbClr val="FFFFFF"/></solidFill></rPr><t>Covered label</t></r></p></txBody></sp>
<sp><cNvPr id="10"/><spPr><xfrm><off x="952500" y="952500"/><ext cx="3810000" cy="1143000"/></xfrm>
<solidFill><srgbClr val="FFFFFF"/></solidFill></spPr></sp>
</spTree></cSld></sld>
'@
    New-OfficeTestInput 'contrast.pptx' 'connector.pptx' $slide @'
<sld showMasterSp="0"><cSld><bg><bgPr><solidFill><srgbClr val="FFFFFF"/></solidFill></bgPr></bg><spTree><cxnSp><cNvPr id="12"/><spPr>
<xfrm flipV="1"><off x="952500" y="952500"/><ext cx="1905000" cy="952500"/></xfrm>
<prstGeom prst="bentConnector3"><avLst><gd name="adj1" fmla="val 25000"/></avLst></prstGeom>
<ln w="38100"><solidFill><srgbClr val="FF0000"/></solidFill><headEnd type="oval"/>
<tailEnd type="stealth" w="lg" len="lg"/></ln></spPr></cxnSp></spTree></cSld></sld>
'@
    New-OfficeTestInput 'chart.pptx' 'pie.pptx' 'ppt/charts/1.xml' @'
<chartSpace><chart><plotArea><pieChart><ser><tx><v>Count</v></tx>
<dPt><idx val="0"/><spPr><solidFill><srgbClr val="FF0000"/></solidFill>
<ln><solidFill><srgbClr val="FFFFFF"/></solidFill></ln></spPr></dPt>
<dPt><idx val="1"/><spPr><solidFill><srgbClr val="0033FF"/></solidFill>
<ln><solidFill><srgbClr val="FFFFFF"/></solidFill></ln></spPr></dPt>
<cat><strLit><pt idx="0"><v>West</v></pt><pt idx="1"><v>East</v></pt></strLit></cat>
<val><numLit><pt idx="0"><v>10</v></pt><pt idx="1"><v>10</v></pt></numLit></val>
</ser></pieChart></plotArea><legend/></chart></chartSpace>
'@
    New-OfficeTestInput 'chart.pptx' 'markers.pptx' 'ppt/charts/1.xml' @'
<chartSpace><chart><plotArea><lineChart><ser><tx><v>Observations</v></tx>
<spPr><ln><noFill/></ln></spPr>
<marker><symbol val="circle"/><spPr><solidFill><srgbClr val="FF0000"/></solidFill></spPr></marker>
<val><numLit><pt idx="0"><v>8</v></pt><pt idx="1"><v>5</v></pt></numLit></val>
</ser></lineChart></plotArea><legend/></chart></chartSpace>
'@
    New-OfficeTestInput 'validation.xlsx' 'precision.xlsx' 'xl/custom.xml' @'
<styleSheet>
<numFmts><numFmt numFmtId="165" formatCode="#,##0.0,,&quot; million&quot;"/></numFmts>
<cellXfs><xf/><xf numFmtId="22"/><xf numFmtId="165"/></cellXfs>
</styleSheet>
'@
    New-OfficeTestInput 'precision.xlsx' 'precision.xlsx' 'xl/sheets/one.xml' @'
<worksheet><sheetData><row><c s="1"><v>43538.999999999942</v></c><c s="2"><v>1234567890</v></c></row></sheetData></worksheet>
'@
    New-OfficeTestInput 'validation.xlsx' 'merged.xlsx' 'xl/sheets/one.xml' @'
<worksheet><sheetData><row r="5"><c r="A5"><v>12</v></c><c r="F5"><v>34</v></c></row></sheetData>
<mergeCells count="2"><mergeCell ref="A5:D11"/><mergeCell ref="F5:J11"/></mergeCells></worksheet>
'@
    New-OfficeTestInput 'validation.xlsx' 'valuebar.xlsx' 'xl/sheets/one.xml' @'
<worksheet><sheetData><row>
<c t="inlineStr"><is><t>&#x2611; First</t></is></c>
<c t="inlineStr"><is><t>&#x25CB; Second</t></is></c>
<c t="inlineStr"><is><t>-1,234</t></is></c>
</row></sheetData></worksheet>
'@
    New-OfficeTestInput 'validation.xlsx' 'negative.xlsx' 'xl/custom.xml' @'
<styleSheet>
<numFmts><numFmt numFmtId="165" formatCode="#,##0;[Red]#,##0"/></numFmts>
<cellXfs><xf/><xf numFmtId="165"/></cellXfs>
</styleSheet>
'@
    New-OfficeTestInput 'negative.xlsx' 'negative.xlsx' 'xl/sheets/one.xml' @'
<worksheet><sheetData><row><c s="1"><v>-1234</v></c><c s="1"><v>1234</v></c><c t="s"/><c t="s"><v/></c><c><v>42</v></c></row></sheetData></worksheet>
'@
    New-OfficeTestInput 'table.docx' 'hidden.docx' 'word/document.xml' @'
<document><body><p><r><t>Read</t></r><r><rPr><vanish/></rPr><t>Hidden</t></r>
<r><rPr><rStyle val="child"/></rPr><t>Invisible</t></r>
<r><rPr><rStyle val="child"/><vanish val="0"/></rPr><t>Me</t></r></p></body></document>
'@
    New-OfficeTestInput 'validation.xlsx' 'gradient.xlsx' 'xl/custom.xml' @'
<styleSheet>
<fonts><font><color rgb="FFFFFFFF"/></font></fonts>
<fills><fill><gradientFill><stop position="0"><color indexed="1"/></stop>
<stop position="1"><color rgb="FF304050"/></stop></gradientFill></fill></fills>
<cellXfs><xf fontId="0" fillId="0"/></cellXfs>
<colors><indexedColors><rgbColor rgb="000000"/><rgbColor rgb="FF102030"/></indexedColors></colors>
</styleSheet>
'@
    New-OfficeTestInput 'validation.xlsx' 'hatch.xlsx' 'xl/custom.xml' @'
<styleSheet>
<fonts><font><color rgb="FF000000"/></font></fonts>
<fills><fill><patternFill patternType="lightUp"><fgColor rgb="FF000000"/><bgColor indexed="64"/></patternFill></fill></fills>
<cellXfs><xf fontId="0" fillId="0"/></cellXfs>
</styleSheet>
'@
    $blue = Join-Path $inputs 'blue.docx'
    Copy-Item -LiteralPath (Join-Path $inputs 'table.docx') -Destination $blue
    $zip = [IO.Compression.ZipFile]::Open($blue,[IO.Compression.ZipArchiveMode]::Update)
    try {
        $entry = $zip.GetEntry('word/media/pic.png')
        $entry.Delete()
        $image = New-Object Drawing.Bitmap 56,56
        $g = [Drawing.Graphics]::FromImage($image)
        $stream = $zip.CreateEntry('word/media/pic.png').Open()
        try {
            $g.Clear([Drawing.Color]::Blue)
            $image.Save($stream,[Drawing.Imaging.ImageFormat]::Png)
        } finally { $stream.Dispose(); $g.Dispose(); $image.Dispose() }
    } finally { $zip.Dispose() }
    $originals = Get-ChildItem -LiteralPath $inputs -File | Where-Object Name -ne 'reload.pptx' | Get-FileHash -Algorithm SHA256
    $compiled = & cargo test --locked --offline --no-run --message-format=json --quiet
    if ($LASTEXITCODE -ne 0) { throw 'Could not locate the test viewer.' }
    $observer = @($compiled | ForEach-Object { $_ | ConvertFrom-Json } |
        Where-Object { $_.reason -eq 'compiler-artifact' -and $_.profile.test -and $_.executable -and $_.target.name -eq 'quietoffice' } |
        ForEach-Object { $_.executable })
    if ($observer.Count -ne 1) { throw 'Expected one test viewer.' }
    $hash = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
    Write-Host "Viewer SHA256 $hash"
    Write-Host "Logs and screenshots in $session"
    foreach ($pass in 'exe','render') {
        $log = Join-Path $session "$pass.log"
        $errors = Join-Path $session "$pass-errors.log"
        $file = $exe
        if ($pass -eq 'render') {
            $file = $observer[0]
            Copy-Item -LiteralPath (Join-Path $inputs 'contrast.pptx') -Destination (Join-Path $inputs 'reload.pptx') -Force
        }
        Write-Host "Running $pass checks"
        $argsForTest = '"{0}" "{1}" "{2}"' -f $file, $inputs, $session
        if ($pass -eq 'render') { $argsForTest += ' --render' }
        $test = Start-Process -FilePath $driver -ArgumentList $argsForTest -WindowStyle Hidden -PassThru -Wait -RedirectStandardOutput $log -RedirectStandardError $errors
        Get-Content -LiteralPath $log
        if ($test.ExitCode -ne 0) {
            Get-Content -LiteralPath $errors
            throw "GUI $pass tests failed with exit code $($test.ExitCode)"
        }
        foreach ($item in $originals) {
            if ((Get-FileHash -LiteralPath $item.Path).Hash -ne $item.Hash) { throw 'Input contents changed.' }
        }
        if ((Get-FileHash -LiteralPath (Join-Path $inputs 'reload.pptx')).Hash -ne
            (Get-FileHash -LiteralPath (Join-Path $inputs 'chart.pptx')).Hash) { throw 'Unexpected change to the F5 input.' }
        if ((Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash -ne $hash) { throw 'Viewer changed during the test.' }
        Write-Host "PASS $($originals.Count) input files unchanged, F5 replacement and viewer hashes verified"
    }
} finally {
    Pop-Location
    $env:QUIETOFFICE_GUI_FIXTURES = $prior
    $env:CARGO_HOME = $homeBefore
}
