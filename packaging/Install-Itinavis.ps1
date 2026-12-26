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
    [Parameter(ParameterSetName='Choose')]
    [switch]$ChoosePlugins,
    [switch]$NoShortcut,
    [string]$Destination = (Join-Path $env:LOCALAPPDATA 'Programs\Itinavis')
)
$ErrorActionPreference = 'Stop'
$Destination = [System.IO.Path]::GetFullPath($Destination)
$native = @{}
foreach ($base in 'multi-analysis','filesystem-ftp','filesystem-http','filesystem-s3','filesystem-sftp',
        'filesystem-webdav','interface-import','interface-sql','service-network','terminal-ssh','viewer-image','viewer-json',
        'viewer-markdown','viewer-pdf','viewer-toml','viewer-yaml','viewer-table','viewer-web','viewer-svg','multi-compat') {
    $native.Add(($base -split '-', 2)[1], "plugins\$base.dll")
}
$builtins = 'editor','raw','rclone','search','serial','telnet','transfers','viewer'
$legacy = @{}
foreach ($id in $builtins + @('analysis','ftp','http','import','s3','sftp','sql','ssh','webdav')) {
    $legacy.Add("plugins\itinavis-$id.dll", $native[$id])
}
foreach ($id in 'image','json','markdown','pdf','toml','yaml') {
    $legacy.Add("plugins\lister-$id.dll", $native[$id])
}
# Retire only old helpers actually installed by a previous release. Never
# rename an executable into a DLL, even for an incomplete upgrade archive.
$helperIds = 'itinavis-outline', 'itinavis-table'
foreach ($id in $helperIds) {
    foreach ($old in "$id.exe", "plugins\$id.exe", "plugins\$id\$id.exe", "plugins\$id\plugin.json") {
        $legacy[$old] = $null
    }
}
$legacyPlugins = @($legacy.Keys)
$pluginFiles = @($native.Values | Sort-Object)
$requested = @($Plugins -split ',' | ForEach-Object {
    $_.Trim() -replace '^itinavis-(outline|table)$','$1' -replace '^outline$','markdown'
} | Where-Object { $_ })
if ($Plugins -and !$requested.Count) { throw 'Specify plugin identifiers or use -CoreOnly.' }
function Resolve-ItinavisSelection([string[]]$Ids) {
    if ('sftp' -in $Ids) { $Ids += 'ssh' }
    if ('http' -in $Ids) { $Ids += 'webdav' }
    if ('webdav' -in $Ids -or 's3' -in $Ids) { $Ids += 'network' }
    foreach ($id in $Ids) {
        if ($native.ContainsKey($id)) { $native[$id] }
        elseif ($id -notin $builtins) { throw "Unknown plugin: $id" }
    }
}
$selected = @(Resolve-ItinavisSelection $requested)
$files = @('itinavis-ui.exe', 'itinavis-cli.exe') + $pluginFiles + @(
    'LICENSE', 'README.md', 'README.ru.md', 'ROADMAP.md', 'ROADMAP.ru.md', 'PLUGINS.md', 'PLUGINS.ru.md',
    'docs\USER_GUIDE.md', 'docs\USER_GUIDE.ru.md', 'docs\BUILD.md', 'docs\BUILD.ru.md',
    'docs\images\itinavis.png',
    'docs\images\overview-en.png', 'docs\images\overview-ru.png',
    'docs\images\sftp-copy-en.png', 'docs\images\sftp-copy-ru.png',
    'docs\images\sftp-copy-demo-en.png', 'docs\images\sftp-copy-demo-ru.png',
    'docs\images\hostname-en.png', 'docs\images\hostname-ru.png',
    'docs\images\hostname-demo-en.png', 'docs\images\hostname-demo-ru.png',
    'docs\images\direct-en.png', 'docs\images\direct-ru.png',
    'docs\images\direct-demo-en.png', 'docs\images\direct-demo-ru.png',
    'docs\images\parameter-en.png', 'docs\images\parameter-ru.png',
    'docs\images\parameter-demo-en.png', 'docs\images\parameter-demo-ru.png',
    'docs\images\queue-en.png', 'docs\images\queue-ru.png',
    'docs\images\queue-demo-en.png', 'docs\images\queue-demo-ru.png',
    'docs\images\batch-en.png', 'docs\images\batch-ru.png',
    'docs\images\batch-demo-en.png', 'docs\images\batch-demo-ru.png',
    'docs\images\space-en.png', 'docs\images\space-ru.png',
    'docs\images\space-demo-en.png', 'docs\images\space-demo-ru.png',
    'docs\images\paused-en.png', 'docs\images\paused-ru.png',
    'docs\images\active-en.png', 'docs\images\active-ru.png',
    'docs\images\linked-en.png', 'docs\images\linked-ru.png',
    'docs\images\linked-demo-en.png', 'docs\images\linked-demo-ru.png',
    'docs\images\preview-en.png', 'docs\images\preview-ru.png',
    'docs\images\preview-demo-en.png', 'docs\images\preview-demo-ru.png',
    'docs\images\tab-drag-demo-en.png', 'docs\images\tab-drag-demo-ru.png',
    'docs\images\command-editor-en.png', 'docs\images\command-editor-ru.png',
    'docs\images\command-value-en.png', 'docs\images\command-value-ru.png',
    'docs\images\confirm-en.png', 'docs\images\confirm-ru.png',
    'docs\images\delete-en.png', 'docs\images\delete-ru.png',
    'docs\images\font-en.png', 'docs\images\font-ru.png',
    'docs\images\font-picker-en.png', 'docs\images\font-picker-ru.png',
    'docs\images\import-settings-en.png', 'docs\images\import-settings-ru.png',
    'docs\images\installer-en.png', 'docs\images\installer-ru.png',
    'docs\images\recipients-en.png', 'docs\images\recipients-ru.png',
    'docs\images\saved-commands-en.png', 'docs\images\saved-commands-ru.png',
    'docs\images\server-menu-en.png', 'docs\images\server-menu-ru.png',
    'docs\images\sidebar-selection-en.png', 'docs\images\sidebar-selection-ru.png',
    'docs\images\plugin-sidebar-en.png', 'docs\images\plugin-sidebar-ru.png',
    'docs\images\search-editor-en.png', 'docs\images\search-editor-ru.png',
    'docs\images\search-terminal-en.png', 'docs\images\search-terminal-ru.png',
    'docs\images\tab-drag-en.png', 'docs\images\tab-drag-ru.png',
    'docs\images\update-en.png', 'docs\images\update-ru.png',
    'docs\images\update-check-en.png', 'docs\images\update-check-ru.png',
    'docs\images\workspace-en.png', 'docs\images\workspace-ru.png',
    'docs\images\workspace-demo-en.png', 'docs\images\workspace-demo-ru.png',
    'docs\images\four-panes-en.png', 'docs\images\four-panes-ru.png',
    'docs\images\four-panes-demo-en.png', 'docs\images\four-panes-demo-ru.png',
    'docs\images\move-pane-en.png', 'docs\images\move-pane-ru.png',
    'docs\images\move-pane-demo-en.png', 'docs\images\move-pane-demo-ru.png',
    'docs\images\detach-en.png', 'docs\images\detach-ru.png',
    'docs\images\detach-demo-en.png', 'docs\images\detach-demo-ru.png',
    'docs\images\terminal-encodings-en.png', 'docs\images\terminal-encodings-ru.png',
    'docs\images\terminal-profiles-en.png', 'docs\images\terminal-profiles-ru.png',
    'crates\itinavis-cli\README.md', 'crates\itinavis-cli\README.ru.md',
    'sdk\itinavis-viewer-sdk\README.md','sdk\itinavis-viewer-sdk\README.ru.md','sdk\itinavis-viewer-sdk\src\languages.rs',
    'sdk\itinavis-viewer-sdk\examples\flow-syntax.rs','sdk\itinavis-viewer-sdk\examples\plugin.json',
    'ThirdPartyNotices.txt', 'Install-Itinavis.ps1', 'Portable.cmd', 'Install.cmd', 'SHA256SUMS')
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
Assert-ItinavisManagedPath $Destination
foreach ($dir in 'plugins','docs','docs\images','crates','crates\itinavis-cli','sdk','sdk\itinavis-viewer-sdk','sdk\itinavis-viewer-sdk\src','sdk\itinavis-viewer-sdk\examples') {
    Assert-ItinavisManagedPath (Join-Path $Destination $dir)
}
foreach ($id in $helperIds) {
    Assert-ItinavisManagedPath (Join-Path $Destination "plugins\$id")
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
# Carry forward deliberate removals when migrating an existing module to
# its type-prefixed name. Never infer ownership of third-party libraries.
foreach ($old in $legacyPlugins) {
    $new = $legacy[$old]
    if ($new -and $previousHashes.ContainsKey($old) -and !$previousHashes.ContainsKey($new) -and
        !(Test-Path -LiteralPath (Join-Path $Destination $old)) -and
        !(Test-Path -LiteralPath (Join-Path $Destination $new)) -and $new -notin $selected) {
        $preserve[$new] = $true
    }
}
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
    } elseif ($name -in $pluginFiles) {
        # Leave it alone unless the incoming catalog selects a replacement.
        $preserve[$name] = $true
    }
}
# If the user replaced a legacy executable or edited its manifest, leave the
# pair intact. Neither part belongs to the new native installation.
foreach ($id in $helperIds) {
    $pair = @("plugins\$id\$id.exe", "plugins\$id\plugin.json")
    $custom = @($pair | Where-Object {
        $_ -notin $managedPlugins -and (Test-Path -LiteralPath (Join-Path $Destination $_) -PathType Leaf)
    })
    if ($custom.Count) {
        $managedPlugins = @($managedPlugins | Where-Object { $_ -notin $pair })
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
# Only compare registered payloads. Extra plugins and locally customized
# legacy paths never enter the replacement set.
$available = @()
$updates = @()
$identical = @()
$upgrades = @($legacy.Keys | Where-Object { $_ -in $managedPlugins } | ForEach-Object { $legacy[$_] })
foreach ($id in ($native.Keys | Sort-Object)) {
    $name = $native[$id]
    if (!$hashes.ContainsKey($name) -or !(Test-Path -LiteralPath (Join-Path $PSScriptRoot $name) -PathType Leaf)) { continue }
    $available += $id
    $path = Join-Path $Destination $name
    if (Test-Path -LiteralPath $path -PathType Leaf) {
        if ((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -eq $hashes[$name]) {
            $identical += $id
        } else {
            $updates += $id
        }
    } elseif ($name -in $upgrades) {
        # Previously managed libraries can also have the old filename.
        $updates += $id
    }
}
if ($ChoosePlugins -and $available.Count) {
    Add-Type -AssemblyName System.Windows.Forms
    Add-Type -AssemblyName System.Drawing
    [System.Windows.Forms.Application]::EnableVisualStyles()
    $form = New-Object System.Windows.Forms.Form
    try {
        $ru = [Globalization.CultureInfo]::CurrentUICulture.TwoLetterISOLanguageName -eq 'ru'
        $form.Text = 'Itinavis'
        $form.StartPosition = 'CenterScreen'
        $form.ClientSize = New-Object System.Drawing.Size(490,535)
        $form.FormBorderStyle = 'FixedDialog'
        $form.MaximizeBox = $false
        $form.Font = New-Object System.Drawing.Font('Segoe UI',10)
        $help = New-Object System.Windows.Forms.Label
        $help.SetBounds(14,12,465,52)
        $help.Text = if ($ru) {
            'Выберите плагины. Зависимости добавятся автоматически. Остальные плагины останутся без изменений.'
        } else {
            'Select plugins to install or update. Required plugins are included automatically. Unchecked plugins stay as they are.'
        }
        $list = New-Object System.Windows.Forms.CheckedListBox
        $list.SetBounds(14,66,462,406)
        $list.CheckOnClick = $true
        foreach ($id in $available) {
            $caption = $id
            if ($id -in $updates) { $caption += if ($ru) { '   (обновить)' } else { '   (update)' } }
            elseif ($id -in $identical) { $caption += if ($ru) { '   (установлен)' } else { '   (installed)' } }
            $checked = !$installed -or $id -in $updates -or $id -in $identical
            [void]$list.Items.Add($caption, $checked)
        }
        $all = New-Object System.Windows.Forms.Button
        $all.Text = if ($ru) { 'Все' } else { 'All' }
        $all.SetBounds(14,480,66,36)
        $all.Add_Click({ for ($i=0; $i -lt $list.Items.Count; $i++) { $list.SetItemChecked($i, $true) } })
        $none = New-Object System.Windows.Forms.Button
        $none.Text = if ($ru) { 'Снять' } else { 'None' }
        $none.SetBounds(86,480,74,36)
        $none.Add_Click({ for ($i=0; $i -lt $list.Items.Count; $i++) { $list.SetItemChecked($i, $false) } })
        $ok = New-Object System.Windows.Forms.Button
        $ok.Text = if ($ru) { 'Установить' } else { 'Install' }
        $ok.SetBounds(258,480,105,36)
        $ok.DialogResult = 'OK'
        $cancel = New-Object System.Windows.Forms.Button
        $cancel.Text = if ($ru) { 'Отмена' } else { 'Cancel' }
        $cancel.SetBounds(371,480,105,36)
        $cancel.DialogResult = 'Cancel'
        $form.AcceptButton = $ok
        $form.CancelButton = $cancel
        $form.Controls.AddRange(@($help,$list,$all,$none,$ok,$cancel))
        if ($form.ShowDialog() -ne 'OK') { return }
        $requested = @($list.CheckedIndices | ForEach-Object { $available[$_] })
    } finally { $form.Dispose() }
} elseif (!$CoreOnly) {
    $requested = @($requested) + $updates
}
$selected = @(Resolve-ItinavisSelection $requested)
foreach ($name in $selected) { $preserve.Remove($name) }
foreach ($name in $files) {
    if ($name -eq 'SHA256SUMS') { continue }
    $source = Join-Path $PSScriptRoot $name
    if ($name -in $pluginFiles) {
        # A partial archive may have omitted optional payloads. An explicit
        # request for one still requires a verified copy in the package.
        if ($name -notin $selected -and ($CoreOnly -or $ChoosePlugins -or $Plugins -or !(Test-Path -LiteralPath $source -PathType Leaf))) {
            $preserve[$name] = $true
            continue
        }
    }
    $actual = (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash
    if ($actual -ne $hashes[$name]) { throw "Checksum mismatch for $name" }
}
# Selective updates may keep binaries from another release. Carry their
# actual ownership forward instead of claiming files we did not install.
$unchanged = @($identical | ForEach-Object { $native[$_] })
$installedHashes = $hashes.Clone()
foreach ($name in $preserve.Keys) {
    if ($name -in $managedPlugins) {
        $installedHashes[$name] = $previousHashes[$name]
    } elseif (Test-Path -LiteralPath (Join-Path $Destination $name) -PathType Leaf) {
        $installedHashes.Remove($name)
    }
}
$migrate = @{}
foreach ($name in $legacyPlugins) {
    if ($name -notin $managedPlugins) { continue }
    # For a partial update without a replacement in the archive, rename the
    # previously verified library inside the same rollback journal.
    $new = $legacy[$name]
    if ($new -and $preserve.ContainsKey($new) -and !(Test-Path -LiteralPath (Join-Path $Destination $new))) {
        $migrate[$name] = $new
        $installedHashes[$new] = $previousHashes[$name]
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
        $target = Join-Path $Destination $name
        $backup = Join-Path $Destination ([guid]::NewGuid().ToString('N') + '.bak')
        [IO.File]::Move($target, $backup)
        $changes.Push(@{ Path = $target; Previous = $backup; Retired = $true })
        if ($migrate.ContainsKey($name)) {
            $new = Join-Path $Destination $migrate[$name]
            [IO.File]::Copy($backup, $new)
            $changes.Push(@{ Path = $new; Previous = $null; Retired = $false })
        }
    }
    foreach ($name in $files) {
        if ($preserve.ContainsKey($name) -or ($name -in $pluginFiles -and $name -in $unchanged)) { continue }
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
