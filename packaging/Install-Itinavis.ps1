# Windows per-user install. Only managed files in the application folder are touched.
[CmdletBinding(SupportsShouldProcess, DefaultParameterSetName='Full')]
param(
    [Parameter(ParameterSetName='Remove')]
    [switch]$Uninstall,
    [Parameter(ParameterSetName='Core')]
    [switch]$CoreOnly,
    [Parameter(ParameterSetName='Selected')]
    [ValidateNotNullOrEmpty()]
    [string[]]$Plugins,
    [switch]$NoShortcut,
    [string]$Destination = (Join-Path $env:LOCALAPPDATA 'Programs\Itinavis')
)
$ErrorActionPreference = 'Stop'
$Destination = [System.IO.Path]::GetFullPath($Destination)
$legacyPlugins = 'itinavis-outline.exe', 'itinavis-table.exe'
$moduleIds = 'analysis','editor','ftp','http','import','raw','rclone','s3','search',
    'serial','sftp','sql','ssh','telnet','transfers','viewer','webdav'
$modules = @($moduleIds | ForEach-Object { "plugins\itinavis-$_.dll" })
$pluginFiles = @($legacyPlugins | ForEach-Object { "plugins\$_" }) + $modules
$requested = @($Plugins -split ',' | ForEach-Object { $_.Trim() -replace '^itinavis-(outline|table)$','$1' } | Where-Object { $_ })
if ($Plugins -and !$requested.Count) { throw 'Specify plugin identifiers or use -CoreOnly.' }
if ('sftp' -in $requested) { $requested += 'ssh' }
if ('http' -in $requested) { $requested += 'webdav' }
if ('outline' -in $requested -or 'table' -in $requested) { $requested += 'viewer' }
$selected = foreach ($id in $requested) {
    if ($id -in $moduleIds) { "plugins\itinavis-$id.dll" }
    elseif ($id -in 'outline','table') { "plugins\itinavis-$id.exe" }
    else { throw "Unknown plugin: $id" }
}
$files = @('itinavis-ui.exe', 'itinavis-cli.exe') + $pluginFiles + @(
    'README.md', 'README.ru.md', 'PLUGINS.md', 'PLUGINS.ru.md', 'crates\itinavis-cli\README.md', 'crates\itinavis-cli\README.ru.md',
    'ThirdPartyNotices.txt', 'Install-Itinavis.ps1', 'Portable.cmd', 'SHA256SUMS')
$marker = Join-Path $Destination '.itinavis-install'
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'Itinavis.lnk'
function Assert-ItinavisManagedPath([string]$Path) {
    if (Test-Path -LiteralPath $Path) {
        $attributes = [IO.File]::GetAttributes($Path)
        if ($attributes -band [IO.FileAttributes]::ReparsePoint) {
            throw "Refusing to modify a linked location: $Path"
        }
    }
}
foreach ($dir in @($Destination, (Join-Path $Destination 'plugins'), (Join-Path $Destination 'crates'), (Join-Path $Destination 'crates\itinavis-cli'))) {
    Assert-ItinavisManagedPath $dir
}
Assert-ItinavisManagedPath $marker
foreach ($name in $files) {
    $target = Join-Path $Destination $name
    Assert-ItinavisManagedPath $target
    if (Test-Path -LiteralPath $target -PathType Container) { throw "Expected a file: $target" }
}
$installed = (Test-Path -LiteralPath $marker -PathType Leaf) -and ((Get-Content -LiteralPath $marker -Raw).Trim() -eq 'Itinavis v1')
# The plugin directory can also contain third-party programs. Only manage
# known helpers whose contents still match the previous installation.
$previousHashes = @{}
$manifest = Join-Path $Destination 'SHA256SUMS'
if ($installed -and (Test-Path -LiteralPath $manifest -PathType Leaf)) {
    foreach ($line in (Get-Content -LiteralPath $manifest)) {
        if ($line -match '^([a-fA-F0-9]{64})  (.+)$') {
            $previousHashes[$Matches[2].Replace('/','\')] = $Matches[1]
        }
    }
}
$preserve = @{}
$managedPlugins = foreach ($name in ($pluginFiles + $legacyPlugins)) {
    if ($name -in $legacyPlugins -and !$previousHashes.ContainsKey($name)) { continue }
    $target = Join-Path $Destination $name
    Assert-ItinavisManagedPath $target
    if (!(Test-Path -LiteralPath $target -PathType Leaf)) {
        # A missing module known to the previous release was removed by
        # the user. An older installation without native modules gets them.
        if ($name -in $pluginFiles -and $previousHashes.ContainsKey($name) -and $name -notin $selected) {
            $preserve[$name] = $true
        }
        continue
    }
    if ($previousHashes[$name] -eq (Get-FileHash -LiteralPath $target -Algorithm SHA256).Hash) {
        $name
    } elseif ($name -in $modules) {
        # Independently installed or updated DLL. It has its own lifecycle.
        $preserve[$name] = $true
    } elseif (!$Uninstall -and $name -in $pluginFiles -and !$CoreOnly -and (!$Plugins -or $name -in $selected)) {
        throw "Move the existing custom plugin aside before updating: $target"
    }
}
if ($Uninstall) {
    if (!$installed) { throw 'No managed installation at the selected destination.' }
    if (!$PSCmdlet.ShouldProcess($Destination, 'Remove installed Itinavis files')) { return }
    if (!$NoShortcut -and (Test-Path -LiteralPath $shortcut)) {
        $link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
        if ($link.TargetPath -eq (Join-Path $Destination 'itinavis-ui.exe')) {
            Remove-Item -LiteralPath $shortcut
        }
    }
    foreach ($name in ($files + $legacyPlugins)) {
        if (($name -in $pluginFiles -or $name -in $legacyPlugins) -and $name -notin $managedPlugins) { continue }
        $target = Join-Path $Destination $name
        if (Test-Path -LiteralPath $target -PathType Leaf) { Remove-Item -LiteralPath $target }
    }
    Remove-Item -LiteralPath $marker
    return
}
if ($Destination -eq $PSScriptRoot) { throw 'Extract the package in a separate directory.' }
if (!$installed -and (Test-Path -LiteralPath $Destination) -and (Get-ChildItem -LiteralPath $Destination -Force)) {
    throw 'Destination is not empty and has no Itinavis installation marker.'
}
$hashes = @{}
foreach ($line in (Get-Content -LiteralPath (Join-Path $PSScriptRoot 'SHA256SUMS'))) {
    if ($line -notmatch '^([a-fA-F0-9]{64})  (.+)$') { throw 'Invalid checksum manifest.' }
    $name = $Matches[2].Replace('/','\')
    if ($name -eq 'SHA256SUMS' -or $name -notin $files -or $hashes.ContainsKey($name)) {
        throw 'Invalid checksum entry.'
    }
    $hashes[$name] = $Matches[1]
}
foreach ($name in $files) {
    if ($name -eq 'SHA256SUMS') { continue }
    $source = Join-Path $PSScriptRoot $name
    if ($name -in $pluginFiles) {
        # A partial archive may have omitted optional payloads. An explicit
        # request for one still requires a verified copy in the package.
        if ($name -notin $selected -and ($CoreOnly -or $Plugins -or !(Test-Path -LiteralPath $source -PathType Leaf))) {
            $preserve[$name] = $true
            continue
        }
    }
    $actual = (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash
    if ($actual -ne $hashes[$name]) { throw "Checksum mismatch for $name" }
}
# Selective updates may keep binaries from another release. Carry their
# actual ownership forward instead of claiming files we did not install.
$installedHashes = $hashes.Clone()
foreach ($name in $preserve.Keys) {
    if ($name -in $managedPlugins) {
        $installedHashes[$name] = $previousHashes[$name]
    } elseif (Test-Path -LiteralPath (Join-Path $Destination $name) -PathType Leaf) {
        $installedHashes.Remove($name)
    }
}
foreach ($name in $legacyPlugins) {
    if ($name -in $managedPlugins -and $preserve.ContainsKey("plugins\$name")) {
        $installedHashes[$name] = $previousHashes[$name]
    }
}
if (!$PSCmdlet.ShouldProcess($Destination, 'Install or update Itinavis')) { return }
[System.IO.Directory]::CreateDirectory($Destination) | Out-Null
$changes = [Collections.Generic.Stack[object]]::new()
$temporary = [Collections.Generic.List[string]]::new()
try {
    # Stage obsolete root helpers for removal in the same rollback journal
    # as replacements. A locked executable must leave the old layout usable.
    foreach ($name in $legacyPlugins) {
        if ($name -notin $managedPlugins) { continue }
        if ($preserve.ContainsKey("plugins\$name")) { continue }
        $target = Join-Path $Destination $name
        $backup = Join-Path $Destination ([guid]::NewGuid().ToString('N') + '.bak')
        [IO.File]::Move($target, $backup)
        $changes.Push(@{ Path = $target; Previous = $backup; Retired = $true })
    }
    foreach ($name in $files) {
        if ($preserve.ContainsKey($name)) { continue }
        $target = Join-Path $Destination $name
        $parent = Split-Path -Parent $target
        [IO.Directory]::CreateDirectory($parent) | Out-Null
        $candidate = Join-Path $parent ([guid]::NewGuid().ToString('N') + '.new')
        if ($name -eq 'SHA256SUMS') {
            $sums = foreach ($key in $installedHashes.Keys | Sort-Object) {
                "$($installedHashes[$key])  $($key.Replace('\','/'))"
            }
            Set-Content -LiteralPath $candidate -Value $sums -Encoding ascii
        } else {
            [IO.File]::Copy((Join-Path $PSScriptRoot $name), $candidate)
        }
        $temporary.Add($candidate)
        if ($name -ne 'SHA256SUMS' -and (Get-FileHash -LiteralPath $candidate -Algorithm SHA256).Hash -ne $hashes[$name]) {
            throw "Checksum mismatch for $name"
        }
        $backup = $null
        if ([IO.File]::Exists($target)) {
            $backup = Join-Path $parent ([guid]::NewGuid().ToString('N') + '.bak')
            [IO.File]::Replace($candidate, $target, $backup)
        } else {
            [IO.File]::Move($candidate, $target)
        }
        $changes.Push(@{ Path = $target; Previous = $backup })
    }
    if (!$installed) { Set-Content -LiteralPath $marker -Value 'Itinavis v1' -Encoding ASCII }
} catch {
    $failure = $_
    while ($changes.Count) {
        $change = $changes.Pop()
        try {
            if ($change.Retired) {
                [IO.File]::Move($change.Previous, $change.Path)
            } elseif ($change.Previous) {
                [IO.File]::Replace($change.Previous, $change.Path, [System.Management.Automation.Language.NullString]::Value)
            } else {
                Remove-Item -LiteralPath $change.Path
            }
        } catch {
            Write-Warning "Unable to restore $($change.Path). Previous copy: $($change.Previous)"
        }
    }
    throw $failure
} finally {
    foreach ($path in $temporary) {
        if ([IO.File]::Exists($path)) { Remove-Item -LiteralPath $path }
    }
}
foreach ($change in $changes) {
    if ($change.Previous) { Remove-Item -LiteralPath $change.Previous }
}
if (!$NoShortcut) {
    $link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
    $link.TargetPath = Join-Path $Destination 'itinavis-ui.exe'
    $link.WorkingDirectory = $Destination
    $link.Save()
}
Write-Output $Destination
