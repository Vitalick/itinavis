# Exercise the packaged scripts without touching the actual profile or Start menu.
[CmdletBinding()]
param([string]$Archive)
$ErrorActionPreference = 'Stop'
if (!$Archive) {
    $packages = Join-Path (Split-Path -Parent $PSScriptRoot) 'target/packages'
    $Archive = (Get-ChildItem -LiteralPath $packages -Filter '*.zip' | Sort-Object LastWriteTime -Descending | Select-Object -First 1).FullName
}
$base = Join-Path (Split-Path -Parent $PSScriptRoot) 'target/release/install-test' ([guid]::NewGuid().ToString('N'))
$source = Join-Path $base 'extracted'
$target = Join-Path $base 'installation'
Expand-Archive -LiteralPath $Archive -DestinationPath $source
$notices = Get-Content -LiteralPath (Join-Path $source 'ThirdPartyNotices.txt') -Raw
if ($notices -notmatch 'Syntax definitions in two-face' -or $notices -notmatch 'bat-developers') {
    throw 'Missing embedded syntax acknowledgements'
}
if ($IsWindows -and ($notices -notmatch 'Itinavis Windows frame scheduling patch' -or $notices -notmatch 'Copyright 2026 Longbridge\.')) {
    throw 'Missing patched GPUI Windows notices'
}
$setup = Join-Path $source 'Install-Itinavis.ps1'
& $setup -NoShortcut -Destination $target
$testData = Join-Path $target 'data'
[System.IO.Directory]::CreateDirectory($testData) | Out-Null
$settings = Join-Path $testData 'appearance'
Set-Content -LiteralPath $settings -Value 'preserve'
$binary = Join-Path $target 'itinavis-ui.exe'
$original = (Get-FileHash -LiteralPath $binary).Hash
Set-Content -LiteralPath $binary -Value 'previous install'
$previous = (Get-FileHash -LiteralPath $binary).Hash
$lock = [IO.File]::Open((Join-Path $target 'itinavis-cli.exe'), 'Open', 'Read', 'None')
try {
    $failed = $false
    try { & $setup -NoShortcut -Destination $target } catch { $failed = $true }
    if (!$failed) { throw 'Update should fail with a locked executable' }
    if ((Get-FileHash -LiteralPath $binary).Hash -ne $previous) { throw 'Update rollback failed' }
} finally {
    $lock.Dispose()
}
& $setup -NoShortcut -Destination $target
if ((Get-FileHash -LiteralPath $binary).Hash -ne $original) { throw 'Update did not replace the previous binary' }
# Read the first icon group directly. Shell association lookups can return
# the generic Windows executable icon even when no resources were embedded.
foreach ($name in 'itinavis-ui.exe','itinavis-cli.exe','itinavis-outline.exe','itinavis-table.exe') {
    foreach ($edge in 16,20,24,32,40,48,64,96,128,256) {
        $icon = [System.Drawing.Icon]::ExtractIcon((Join-Path $target $name), 0, [int]$edge)
        if ($null -eq $icon) { throw "Missing embedded icon in $name" }
        try {
            if ($icon.Width -ne $edge -or $icon.Height -ne $edge) {
                throw "Cannot extract $edge pixel icon from $name"
            }
            $bitmap = $icon.ToBitmap()
            try {
                $visible = $false
                $colored = $false
                for ($y = 0; $y -lt $edge; $y++) {
                    for ($x = 0; $x -lt $edge; $x++) {
                        $pixel = $bitmap.GetPixel($x, $y)
                        if (!$pixel.A) { continue }
                        $visible = $true
                        if ($pixel.R -ne $pixel.G -or $pixel.G -ne $pixel.B) { $colored = $true }
                    }
                }
                if (!$visible -or $colored -ne ($name -eq 'itinavis-ui.exe')) {
                    throw "Expected a color icon only for itinavis-ui.exe. Check the $edge pixel icon in $name."
                }
            } finally {
                $bitmap.Dispose()
            }
        } finally {
            $icon.Dispose()
        }
    }
}
if (Get-ChildItem -LiteralPath $target -Recurse -File | Where-Object Extension -In '.bak','.new') {
    throw 'Update scratch files left behind'
}
& (Join-Path $target 'itinavis-cli.exe') --portable list $testData
if ($LASTEXITCODE) {throw 'CLI smoke test failed'}
$answer = '{"method":"capabilities","id":"hello"}' | & (Join-Path $target 'itinavis-cli.exe') --portable api | ConvertFrom-Json
if ($LASTEXITCODE -or $answer.id -ne 'hello' -or $answer.code -ne 0) {throw 'Portable API smoke test failed'}
foreach ($test in @(
    @{ name = 'itinavis-outline.exe'; file = 'outline.md'; body = '# SectionTitle'; text = 'SectionTitle' }
    @{ name = 'itinavis-table.exe'; file = 'sample.csv'; body = "heading,value`n1,ExampleData"; text = 'ExampleData' }
)) {
    $sample = Join-Path $testData $test.file
    Set-Content -LiteralPath $sample -Value $test.body -Encoding utf8NoBOM
    $reply = & (Join-Path $target $test.name) itinavis-viewer-v1 $sample complete
    if ($LASTEXITCODE -or $reply[0] -ne 'itinavis-viewer-v1' -or !($reply -match $test.text)) {
        throw "Preview failed for $($test.file)"
    }
}
& $setup -NoShortcut -Destination $target -Uninstall
if ((Get-Content -LiteralPath $settings -Raw).Trim() -ne 'preserve') {throw 'Settings lost'}
if (Test-Path -LiteralPath (Join-Path $target 'itinavis-ui.exe')) {throw 'Binary left behind'}
Add-Content -LiteralPath (Join-Path $source 'README.md') -Value 'checksum test'
try {
    & $setup -NoShortcut -Destination (Join-Path $base 'broken')
    throw 'Modified package accepted'
} catch {
    if ($_.Exception.Message -notlike 'Checksum mismatch*') {throw}
}
Write-Output 'Installation, update, executable icon, uninstall and integrity checks passed.'
