#Requires -Version 7.2
# Cross-platform fixture. Never run the placeholder executable files.
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'MacBundle.ps1')
$root = Split-Path -Parent $PSScriptRoot
$work = Join-Path $root 'target/mac-bundle-test' ([guid]::NewGuid().ToString('N'))
$release = Join-Path $work 'release'
$stage = Join-Path $work 'stage'
[IO.Directory]::CreateDirectory($release) | Out-Null
[IO.Directory]::CreateDirectory($stage) | Out-Null
$binaries = 'itinavis-ui','itinavis-cli','itinavis-outline','itinavis-table'
foreach ($name in $binaries) {
    [IO.File]::WriteAllText((Join-Path $release $name), "fixture $name")
}
$modules = 'terminal-ssh.dylib','filesystem-sftp.dylib','filesystem-s3.dylib'
[IO.Directory]::CreateDirectory((Join-Path $release 'plugins')) | Out-Null
foreach ($name in $modules) {
    [IO.File]::WriteAllText((Join-Path $release "plugins/$name"), "module $name")
}
[IO.File]::WriteAllText((Join-Path $stage 'ThirdPartyNotices.txt'), 'fixture notices')
$version = '0.2.0'
$files = New-ItinavisMacBundle -Stage $stage -Release $release -Version $version -Binaries $binaries -Modules $modules
$plugins = @(
    [pscustomobject]@{ id = 'sftp'; builtin = $false; enabled = $true; status = 'ready' }
    [pscustomobject]@{ id = 'ssh'; builtin = $false; enabled = $true; status = 'ready' }
    [pscustomobject]@{ id = 's3'; builtin = $false; enabled = $true; status = 'ready' }
    [pscustomobject]@{ id = 'files'; builtin = $true; enabled = $true; status = 'ready' }
    [pscustomobject]@{ id = 'itinavis-outline'; builtin = $false; enabled = $true; status = 'ready' }
    [pscustomobject]@{ id = 'itinavis-table'; builtin = $false; enabled = $true; status = 'ready' }
)
Assert-ItinavisMacPlugins -Modules $modules -Plugins $plugins -Binaries $binaries
foreach ($index in 0,4) {
    $plugin = $plugins[$index]
    $plugin.status = 'dependency'
    $rejected = $false
    try {
        Assert-ItinavisMacPlugins -Modules $modules -Plugins $plugins -Binaries $binaries
    } catch {
        if ($_.Exception.Message -notlike "*$($plugin.id)*dependency*") { throw }
        $rejected = $true
    }
    $plugin.status = 'ready'
    if (!$rejected) { throw "A broken plugin was accepted ($($plugin.id))." }
}
$missingRejected = $false
try {
    Assert-ItinavisMacPlugins -Modules $modules -Plugins $plugins[0..4] -Binaries $binaries
} catch {
    if ($_.Exception.Message -notlike '*differs*') { throw }
    $missingRejected = $true
}
if (!$missingRejected) { throw 'A missing viewer was accepted.' }
$contents = Join-Path $stage 'Itinavis.app/Contents'
foreach ($name in ($binaries + $modules)) {
    $plugin = ($name -in 'itinavis-outline','itinavis-table') -or ($name -in $modules)
    $path = if ($name -in $modules) { "Itinavis.app/Contents/MacOS/plugins/$name" }
        elseif ($plugin) {
            $manifest = "Itinavis.app/Contents/MacOS/plugins/$name/plugin.json"
            if ($manifest -cnotin $files -or (Get-Content -Raw -LiteralPath (Join-Path $stage $manifest) | ConvertFrom-Json).id -cne $name) {
                throw "Missing or incorrect manifest for $name."
            }
            "Itinavis.app/Contents/MacOS/plugins/$name/$name"
        } else { "Itinavis.app/Contents/MacOS/$name" }
    if ($plugin) {
        foreach ($legacy in $name,"Itinavis.app/Contents/MacOS/$name") {
            if ($legacy -in $files -or (Test-Path -LiteralPath (Join-Path $stage $legacy))) {
                throw "Unexpected plugin entry point $legacy."
            }
        }
    } elseif ($IsMacOS -and ($name -notin $files -or (Get-Item -LiteralPath (Join-Path $stage $name)).LinkTarget -cne $path)) {
        throw "Missing or incorrect launch alias for $name."
    }
    $source = if ($name -in $modules) { "plugins/$name" } else { $name }
    $expected = (Get-FileHash -LiteralPath (Join-Path $release $source)).Hash
    $actual = (Get-FileHash -LiteralPath (Join-Path $stage $path)).Hash
    if ($expected -ne $actual -or $path -cnotin $files) {
        throw "Missing or modified $name in test bundle."
    }
}
foreach ($resource in 'Info.plist','Resources/Itinavis.icns','Resources/ThirdPartyNotices.txt') {
    if ("Itinavis.app/Contents/$resource" -notin $files -or !(Test-Path -LiteralPath (Join-Path $contents $resource))) {
        throw "$resource is missing from the archive or checksum list."
    }
}
[xml]$info = Get-Content -Raw -LiteralPath (Join-Path $contents 'Info.plist')
$expected = @{
    CFBundleExecutable = 'itinavis-ui'
    CFBundleIconFile = 'Itinavis.icns'
    CFBundleVersion = $version
    CFBundleShortVersionString = $version
    CFBundlePackageType = 'APPL'
}
foreach ($key in $expected.Keys) {
    $node = $info.SelectSingleNode("/plist/dict/key[.='$key']/following-sibling::*[1]")
    if (!$node -or $node.InnerText -cne $expected[$key]) { throw "Invalid $key in Info.plist." }
}

$icon = [IO.File]::ReadAllBytes((Join-Path $contents 'Resources/Itinavis.icns'))
function Read-ItinavisIconNumber([int]$Offset) {
    [Net.IPAddress]::NetworkToHostOrder([BitConverter]::ToInt32($icon, $Offset))
}
if ([Text.Encoding]::ASCII.GetString($icon,0,4) -cne 'icns' -or (Read-ItinavisIconNumber 4) -ne $icon.Length) {
    throw 'Invalid ICNS file header.'
}
$required = @{ icp4 = 16; icp5 = 32; ic07 = 128; ic08 = 256; ic11 = 32; ic12 = 64; ic13 = 256 }
for ($offset = 8; $offset -lt $icon.Length; $offset += $length) {
    $type = [Text.Encoding]::ASCII.GetString($icon, $offset, 4)
    $length = Read-ItinavisIconNumber ($offset + 4)
    if (!$required.ContainsKey($type) -or $length -lt 32 -or $offset + $length -gt $icon.Length -or
        [BitConverter]::ToString($icon, $offset + 8, 8) -ne '89-50-4E-47-0D-0A-1A-0A' -or
        (Read-ItinavisIconNumber ($offset + 24)) -ne $required[$type] -or
        (Read-ItinavisIconNumber ($offset + 28)) -ne $required[$type]) {
        throw "Invalid $type chunk in the macOS icon."
    }
    if ($IsWindows) {
        $stream = [IO.MemoryStream]::new($icon, ($offset + 8), ($length - 8), $false)
        try {
            $png = [Drawing.Image]::FromStream($stream)
            try {
                if ($png.Width -ne $required[$type] -or $png.Height -ne $required[$type]) {
                    throw "Unexpected dimensions for $type."
                }
            } finally { $png.Dispose() }
        } finally { $stream.Dispose() }
    }
    $required.Remove($type)
}
if ($required.Count) { throw "ICNS is missing images for $($required.Keys -join ', ')." }
'Checked the macOS bundle layout, plugins, manifest, launchers, notices and seven ICNS representations.'
