# Windows per-user install. Only managed files in the application folder are touched.
[CmdletBinding(SupportsShouldProcess)]
param(
    [switch]$Uninstall,
    [switch]$NoShortcut,
    [string]$Destination = (Join-Path $env:LOCALAPPDATA 'Programs\Itinavis')
)
$ErrorActionPreference = 'Stop'
$Destination = [System.IO.Path]::GetFullPath($Destination)
$files = @('itinavis-ui.exe', 'itinavis-cli.exe', 'itinavis-outline.exe', 'itinavis-table.exe',
    'README.md', 'README.ru.md', 'crates\itinavis-cli\README.md', 'crates\itinavis-cli\README.ru.md',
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
foreach ($dir in @($Destination, (Join-Path $Destination 'crates'), (Join-Path $Destination 'crates\itinavis-cli'))) {
    Assert-ItinavisManagedPath $dir
}
Assert-ItinavisManagedPath $marker
foreach ($name in $files) {
    $target = Join-Path $Destination $name
    Assert-ItinavisManagedPath $target
    if (Test-Path -LiteralPath $target -PathType Container) { throw "Expected a file: $target" }
}
$installed = (Test-Path -LiteralPath $marker -PathType Leaf) -and ((Get-Content -LiteralPath $marker -Raw).Trim() -eq 'Itinavis v1')
if ($Uninstall) {
    if (!$installed) { throw 'No managed installation at the selected destination.' }
    if (!$PSCmdlet.ShouldProcess($Destination, 'Remove installed Itinavis files')) { return }
    if (!$NoShortcut -and (Test-Path -LiteralPath $shortcut)) {
        $link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
        if ($link.TargetPath -eq (Join-Path $Destination 'itinavis-ui.exe')) {
            Remove-Item -LiteralPath $shortcut
        }
    }
    foreach ($name in $files) {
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
    $actual = (Get-FileHash -LiteralPath (Join-Path $PSScriptRoot $name) -Algorithm SHA256).Hash
    if ($actual -ne $hashes[$name]) { throw "Checksum mismatch for $name" }
}
if (!$PSCmdlet.ShouldProcess($Destination, 'Install or update Itinavis')) { return }
[System.IO.Directory]::CreateDirectory($Destination) | Out-Null
$changes = [Collections.Generic.Stack[object]]::new()
$temporary = [Collections.Generic.List[string]]::new()
try {
    foreach ($name in $files) {
        $target = Join-Path $Destination $name
        $parent = Split-Path -Parent $target
        [IO.Directory]::CreateDirectory($parent) | Out-Null
        $candidate = Join-Path $parent ([guid]::NewGuid().ToString('N') + '.new')
        [IO.File]::Copy((Join-Path $PSScriptRoot $name), $candidate)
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
            if ($change.Previous) {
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
