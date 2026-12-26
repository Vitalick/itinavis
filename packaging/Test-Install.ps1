# Exercise the legacy migration scripts in staging, without shipping them to users.
[CmdletBinding()]
param([string]$Source, [switch]$CoreOnly)
$ErrorActionPreference = 'Stop'
if (!$Source) {
    & "$PSScriptRoot/Package.ps1" -TestInstall -CoreOnly:$CoreOnly
    return
}
$base = Split-Path -Parent $Source
$target = Join-Path $base 'installation'
$notices = Get-Content -LiteralPath (Join-Path $source 'ThirdPartyNotices.txt') -Raw
if (!$notices.Contains([IO.File]::ReadAllText((Join-Path $PSScriptRoot '../LICENSE')).Trim())) {
    throw 'Missing Itinavis license'
}
if ($notices -notmatch 'gpui-component 1\.1\.0\b') {
    throw 'Missing GPUI component notice'
}
if ($notices -notmatch 'russh-sftp 3\.0\.1') {
    throw 'Missing notice for the SFTP library.'
}
if ($notices -notmatch 'Syntax definitions in two-face' -or $notices -notmatch 'bat-developers') {
    throw 'Missing embedded syntax acknowledgements'
}
if ($IsWindows -and ($notices -notmatch 'gpui-fast-windows 0\.1\.24\b' -or $notices -notmatch 'Copyright 2026 Longbridge\.')) {
    throw 'Missing GPUI Windows release or attribution'
}
$setup = Join-Path $source 'Install-Itinavis.ps1'
& $setup -NoShortcut -Destination $target
foreach ($doc in 'README.md','README.ru.md','ROADMAP.md','ROADMAP.ru.md',
    'docs\images\itinavis.png',
    'docs\images\overview-en.png','docs\images\overview-ru.png',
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
    'docs\images\command-editor-en.png','docs\images\command-editor-ru.png',
    'docs\images\command-value-en.png','docs\images\command-value-ru.png',
    'docs\images\confirm-en.png','docs\images\confirm-ru.png',
    'docs\images\delete-en.png','docs\images\delete-ru.png',
    'docs\images\font-en.png','docs\images\font-ru.png',
    'docs\images\font-picker-en.png','docs\images\font-picker-ru.png',
    'docs\images\import-settings-en.png','docs\images\import-settings-ru.png',
    'docs\images\installer-en.png','docs\images\installer-ru.png',
    'docs\images\recipients-en.png','docs\images\recipients-ru.png',
    'docs\images\saved-commands-en.png','docs\images\saved-commands-ru.png',
    'docs\images\server-menu-en.png','docs\images\server-menu-ru.png',
    'docs\images\sidebar-selection-en.png','docs\images\sidebar-selection-ru.png',
    'docs\images\plugin-sidebar-en.png','docs\images\plugin-sidebar-ru.png',
    'docs\images\search-editor-en.png','docs\images\search-editor-ru.png',
    'docs\images\search-terminal-en.png','docs\images\search-terminal-ru.png',
    'docs\images\tab-drag-en.png','docs\images\tab-drag-ru.png',
    'docs\images\update-en.png','docs\images\update-ru.png',
    'docs\images\update-check-en.png','docs\images\update-check-ru.png',
    'docs\images\workspace-en.png','docs\images\workspace-ru.png',
    'docs\images\workspace-demo-en.png','docs\images\workspace-demo-ru.png',
    'docs\images\four-panes-en.png','docs\images\four-panes-ru.png',
    'docs\images\four-panes-demo-en.png','docs\images\four-panes-demo-ru.png',
    'docs\images\move-pane-en.png','docs\images\move-pane-ru.png',
    'docs\images\move-pane-demo-en.png','docs\images\move-pane-demo-ru.png',
    'docs\images\detach-en.png','docs\images\detach-ru.png',
    'docs\images\detach-demo-en.png','docs\images\detach-demo-ru.png',
    'docs\images\terminal-encodings-en.png','docs\images\terminal-encodings-ru.png',
    'docs\images\terminal-profiles-en.png','docs\images\terminal-profiles-ru.png',
    'docs\USER_GUIDE.md','docs\USER_GUIDE.ru.md','docs\BUILD.md','docs\BUILD.ru.md') {
    if (!(Test-Path -LiteralPath (Join-Path $target $doc) -PathType Leaf)) { throw "Missing installed document: $doc" }
}
$plugins = Join-Path $target 'plugins'
foreach ($directory in $source, $target) {
    if ((Get-FileHash -LiteralPath (Join-Path $directory 'LICENSE')).Hash -ne (Get-FileHash -LiteralPath (Join-Path $PSScriptRoot '../LICENSE')).Hash) {
        throw 'Missing or incorrect license next to the readme.'
    }
    $applications = @(Get-ChildItem -LiteralPath $directory -File -Filter '*.exe' -Recurse)
    if ($applications.Count -ne 2 -or (Compare-Object @('itinavis-ui.exe','itinavis-cli.exe') $applications.Name)) {
        throw 'A release must contain only the UI and CLI executables.'
    }
    $modules = Join-Path $directory 'plugins'
    if ($CoreOnly) {
        if (Test-Path -LiteralPath $modules) { throw 'Unexpected plugins in the core-only package or installation.' }
    } elseif (Get-ChildItem -LiteralPath $modules -Recurse -File | Where-Object Extension -NE '.dll') {
        throw 'The packaged plugin folder must contain only native modules.'
    }
}
# The core package has no native libraries for the migration fixtures below.
if ($CoreOnly) {
    & $setup -NoShortcut -Destination $target -CoreOnly
    foreach ($name in 'itinavis-ui.exe','itinavis-cli.exe') {
        if ((Get-FileHash -LiteralPath (Join-Path $target $name)).Hash -ne (Get-FileHash -LiteralPath (Join-Path $source $name)).Hash) {
            throw "Core-only executable mismatch: $name"
        }
    }
    if (Test-Path -LiteralPath $plugins) { throw 'Core-only update installed plugins.' }
    $answer = '{"method":"capabilities","id":"hello"}' | & (Join-Path $target 'itinavis-cli.exe') --portable api | ConvertFrom-Json
    if ($LASTEXITCODE -or $answer.id -ne 'hello' -or $answer.code -ne 0) { throw 'Core-only CLI smoke test failed.' }
    & $setup -NoShortcut -Destination $target -Uninstall
    foreach ($name in 'itinavis-ui.exe','itinavis-cli.exe') {
        if (Test-Path -LiteralPath (Join-Path $target $name)) { throw "Core-only uninstall left $name behind." }
    }
    Write-Output 'Core-only installation, update, CLI and uninstall checks passed.'
    return
}
# Simulate all previous locations. These are inert fixtures, never executed.
$manifest = Join-Path $target 'SHA256SUMS'
$legacyManifest = @(Get-Content -LiteralPath $manifest)
$oldHelpers = @(
    'itinavis-outline.exe','itinavis-table.exe','plugins/itinavis-outline.exe',
    'plugins/itinavis-outline/itinavis-outline.exe','plugins/itinavis-outline/plugin.json',
    'plugins/itinavis-table/itinavis-table.exe','plugins/itinavis-table/plugin.json'
)
foreach ($name in $oldHelpers) {
    $path = Join-Path $target $name
    [IO.Directory]::CreateDirectory((Split-Path -Parent $path)) | Out-Null
    Set-Content -LiteralPath $path -Value "legacy $name"
    $legacyManifest += "$((Get-FileHash -LiteralPath $path).Hash)  $name"
}
$customManifest = Join-Path $plugins 'itinavis-table/plugin.json'
Set-Content -LiteralPath $customManifest -Value '{"user":"custom table"}'
# Simulate the old native layout, including one standalone registration
# that is now built in and a locally replaced library that we must retain.
$oldSsh = Join-Path $plugins 'itinavis-ssh.dll'
$oldJson = Join-Path $plugins 'lister-json.dll'
Move-Item -LiteralPath (Join-Path $plugins 'viewer-json.dll') -Destination $oldJson
$legacyManifest = $legacyManifest -replace 'plugins/viewer-json.dll$', 'plugins/lister-json.dll'
$oldViewer = Join-Path $plugins 'itinavis-viewer.dll'
$oldCustom = Join-Path $plugins 'itinavis-telnet.dll'
Move-Item -LiteralPath (Join-Path $plugins 'terminal-ssh.dll') -Destination $oldSsh
Set-Content -LiteralPath $oldViewer -Value 'obsolete'
Set-Content -LiteralPath $oldCustom -Value 'manual replacement'
$legacyManifest = $legacyManifest -replace 'plugins/terminal-ssh.dll$', 'plugins/itinavis-ssh.dll'
$legacyManifest += "$((Get-FileHash -LiteralPath $oldViewer).Hash)  plugins/itinavis-viewer.dll"
$legacyManifest += "$((Get-FileHash -LiteralPath $oldViewer).Hash)  plugins/itinavis-telnet.dll"
Set-Content -LiteralPath $manifest -Value $legacyManifest -Encoding ascii
$oldOutline = Join-Path $target 'itinavis-outline.exe'
$originalOutline = (Get-FileHash -LiteralPath $oldOutline).Hash
$customTable = Join-Path $target 'itinavis-table.exe'
$customAnalyzer = Join-Path $plugins 'custom-analyzer.exe'
Set-Content -LiteralPath $customTable -Value 'custom table'
Set-Content -LiteralPath $customAnalyzer -Value 'custom analyzer'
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
    if ((Get-FileHash -LiteralPath $oldOutline).Hash -ne $originalOutline) { throw 'Legacy plugin rollback failed' }
    if (!(Test-Path -LiteralPath $oldSsh) -or !(Test-Path -LiteralPath $oldViewer)) { throw 'Native rollback failed' }
} finally {
    $lock.Dispose()
}
& $setup -NoShortcut -Destination $target
if ((Get-FileHash -LiteralPath $binary).Hash -ne $original) { throw 'Update did not replace the previous binary' }
if (Test-Path -LiteralPath $oldOutline) { throw 'Obsolete root helper left behind' }
if ((Test-Path -LiteralPath $oldSsh) -or (Test-Path -LiteralPath $oldViewer) -or (Test-Path -LiteralPath $oldJson)) { throw 'Obsolete native module left behind' }
if ((Get-Content -LiteralPath $oldCustom -Raw).Trim() -ne 'manual replacement') { throw 'Overwrote custom legacy module' }
foreach ($name in $oldHelpers | Where-Object { $_ -like '*outline*' }) {
    if (Test-Path -LiteralPath (Join-Path $target $name)) { throw "Managed helper left behind: $name" }
}
if ((Get-Content -LiteralPath $customManifest -Raw | ConvertFrom-Json).user -ne 'custom table') {
    throw 'Modified legacy plugin manifest lost'
}
& $setup -NoShortcut -Destination $target
# Read the first icon group directly. Shell association lookups can return
# the generic Windows executable icon even when no resources were embedded.
foreach ($name in 'itinavis-ui.exe','itinavis-cli.exe') {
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
$libraries = @{}
foreach ($file in Get-ChildItem -LiteralPath (Join-Path $source 'plugins') -File -Filter '*.dll') {
    if ($file.BaseName -cnotmatch '^(filesystem|terminal|viewer|interface|content|archive|service|multi)-([a-z0-9-]+)$') {
        throw "Unexpected plugin filename: $file"
    }
    $libraries.Add($Matches[2], $file.Name)
}
$nativeIds = @($libraries.Keys)
if ($nativeIds.Count -ne 20 -or $libraries['import'] -ne 'interface-import.dll' -or $libraries['network'] -ne 'service-network.dll' -or
    $libraries['json'] -ne 'viewer-json.dll' -or $libraries['analysis'] -ne 'multi-analysis.dll' -or
    $libraries['table'] -ne 'viewer-table.dll' -or $libraries['web'] -ne 'viewer-web.dll' -or
    $libraries['svg'] -ne 'viewer-svg.dll' -or $libraries['compat'] -ne 'multi-compat.dll') {
    throw 'Unexpected native module layout'
}
function Get-ItinavisTestModules([string]$Path) {
    $result = & (Join-Path $Path 'itinavis-cli.exe') --portable plugins | ConvertFrom-Json
    if ($LASTEXITCODE -or !$result.plugins) { throw 'Unexpected module inventory' }
    $index = @{}
    foreach ($module in $result.plugins) {
        if (!$module.id -or $index.ContainsKey($module.id)) { throw 'Unexpected module identity' }
        $index[$module.id] = $module
    }
    foreach ($id in 'files','terminal','local-terminal','raw','serial','telnet','viewer','editor','rclone','transfers','search') {
        $module = $index[$id]
        if (!$module.builtin -or !$module.enabled -or $module.status -ne 'ready') {
            throw "Unavailable built-in module: $id"
        }
    }
    return $index
}
$modules = Get-ItinavisTestModules $target
foreach ($id in $nativeIds) {
    $module = $modules[$id]
    if ($libraries[$id] -cne "$($module.kind)-$id.dll") { throw "Unexpected type for $id" }
    if ($module.builtin -or !$module.enabled -or $module.status -ne 'ready') { throw "Unavailable packaged module: $id" }
}
$minimal = Join-Path $base 'minimal'
& $setup -NoShortcut -Destination $minimal -CoreOnly
if (Test-Path -LiteralPath (Join-Path $minimal 'plugins')) { throw 'Core-only install copied plugins' }
$inventory = Get-ItinavisTestModules $minimal
foreach ($id in $nativeIds) {
    if ($inventory[$id].enabled -or $inventory[$id].status -ne 'missing') { throw "Unexpected core-only module: $id" }
}
& $setup -NoShortcut -Destination $minimal -Plugins sftp
& $setup -NoShortcut -Destination $minimal
$inventory = Get-ItinavisTestModules $minimal
foreach ($id in $nativeIds) {
    if ($inventory[$id].enabled -ne ($id -in 'ssh','sftp')) { throw "Unexpected selective installation: $id" }
}
& $setup -NoShortcut -Destination $minimal -Plugins http
$inventory = Get-ItinavisTestModules $minimal
foreach ($id in $nativeIds) {
    if ($inventory[$id].enabled -ne ($id -in 'ssh','sftp','http','webdav','network')) { throw "Unexpected HTTP dependencies: $id" }
}
$storage = Join-Path $base 'storage'
& $setup -NoShortcut -Destination $storage -Plugins ftp
$inventory = Get-ItinavisTestModules $storage
foreach ($id in $nativeIds) {
    if ($inventory[$id].enabled -ne ($id -eq 'ftp')) { throw "Unexpected FTP dependencies: $id" }
}
# A selective upgrade must also replace an older, managed library
# shipped under its previous name.
$ftp = Join-Path $storage 'plugins/filesystem-ftp.dll'
$oldFtp = Join-Path $storage 'plugins/itinavis-ftp.dll'
$ftpManifest = Join-Path $storage 'SHA256SUMS'
Move-Item -LiteralPath $ftp -Destination $oldFtp
Set-Content -LiteralPath $oldFtp -Value 'previous ftp'
$oldFtpHash = (Get-FileHash -LiteralPath $oldFtp).Hash
$ftpLines = (Get-Content -LiteralPath $ftpManifest) -replace '^\w+  plugins/filesystem-ftp.dll$', "$oldFtpHash  plugins/itinavis-ftp.dll"
Set-Content -LiteralPath $ftpManifest -Value $ftpLines -Encoding ascii
& $setup -NoShortcut -Destination $storage -Plugins s3
if ((Test-Path -LiteralPath $oldFtp) -or
    (Get-FileHash -LiteralPath $ftp).Hash -ne (Get-FileHash -LiteralPath (Join-Path $source 'plugins/filesystem-ftp.dll')).Hash) {
    throw 'Skipped an outdated plugin with its legacy name'
}
$inventory = Get-ItinavisTestModules $storage
foreach ($id in $nativeIds) {
    if ($inventory[$id].enabled -ne ($id -in 'ftp','s3','network')) { throw "Unexpected S3 dependencies: $id" }
}
& $setup -NoShortcut -Destination $storage -Uninstall
& $setup -NoShortcut -Destination $minimal -Plugins viewer,json
$inventory = Get-ItinavisTestModules $minimal
foreach ($id in 'json','toml','yaml','markdown','pdf','image','svg','table','web') {
    if ($inventory[$id].enabled -ne ($id -eq 'json')) { throw "Unexpected viewer state: $id" }
}
& $setup -NoShortcut -Destination $minimal -Plugins outline
$inventory = Get-ItinavisTestModules $minimal
if (!$inventory['markdown'].enabled -or $inventory['table'].enabled) { throw 'Unexpected outline migration' }
& $setup -NoShortcut -Destination $minimal -Plugins table,web,svg,compat
$inventory = Get-ItinavisTestModules $minimal
foreach ($id in 'table','web','svg','compat') {
    if (!$inventory[$id].enabled) { throw "Missing selected native plugin: $id" }
}
& $setup -NoShortcut -Destination $minimal -Uninstall
$ssh = Join-Path $plugins 'terminal-ssh.dll'
$detached = Join-Path $base 'detached-ssh.dll'
Move-Item -LiteralPath $ssh -Destination $detached
& $setup -NoShortcut -Destination $target
if (Test-Path -LiteralPath $ssh) { throw 'Update restored a deliberately removed module' }
$modules = Get-ItinavisTestModules $target
if ($modules.ssh.status -ne 'missing' -or $modules.ssh.enabled -or !$modules.s3.enabled) {
    throw 'Removing SSH did not leave S3 available'
}
if ($modules.sftp.enabled -or $modules.sftp.status -ne 'dependency' -or 'ssh' -notin $modules.sftp.blocked_by) {
    throw 'Unexpected SFTP dependency state'
}
Move-Item -LiteralPath $detached -Destination $ssh
$modules = Get-ItinavisTestModules $target
foreach ($id in 'ssh','sftp') {
    if (!$modules[$id].enabled -or $modules[$id].status -ne 'ready') { throw "Module did not recover: $id" }
}
# A targeted upgrade still refreshes every mismatching catalog DLL.
# An unrelated third-party file must survive update and uninstall.
$customModule = Join-Path $plugins 'interface-sql.dll'
$extraModule = Join-Path $plugins 'third-party.dll'
Set-Content -LiteralPath $customModule -Value 'custom SQL module'
Set-Content -LiteralPath $extraModule -Value 'additional plugin'
$originalTime = (Get-Item -LiteralPath $ssh).LastWriteTimeUtc
& $setup -NoShortcut -Destination $target -Plugins json
if ((Get-FileHash -LiteralPath $customModule).Hash -ne (Get-FileHash -LiteralPath (Join-Path $source 'plugins/interface-sql.dll')).Hash) {
    throw 'A mismatching installed plugin was not preselected'
}
if ((Get-Item -LiteralPath $ssh).LastWriteTimeUtc -ne $originalTime) { throw 'Rewrote a current plugin' }
& $setup -NoShortcut -Destination $target -Uninstall
if ((Get-Content -LiteralPath $settings -Raw).Trim() -ne 'preserve') {throw 'Settings lost'}
if (Test-Path -LiteralPath (Join-Path $target 'itinavis-ui.exe')) {throw 'Binary left behind'}
if (!(Test-Path -LiteralPath (Join-Path $plugins 'itinavis-table/itinavis-table.exe')) -or
    (Get-Content -LiteralPath $customManifest -Raw | ConvertFrom-Json).user -ne 'custom table') {
    throw 'Uninstall broke a customized legacy plugin'
}
if ((Get-Content -LiteralPath $customTable -Raw).Trim() -ne 'custom table') { throw 'Modified legacy helper lost' }
if ((Get-Content -LiteralPath $customAnalyzer -Raw).Trim() -ne 'custom analyzer') { throw 'Third-party plugin lost' }
if ((Get-Content -LiteralPath $extraModule -Raw).Trim() -ne 'additional plugin') { throw 'Third-party module lost' }
foreach ($id in $nativeIds) {
    if ((Test-Path -LiteralPath (Join-Path $plugins $libraries[$id]))) {
        throw "Installed module left behind: $id"
    }
}
Add-Content -LiteralPath (Join-Path $source 'README.md') -Value 'checksum test'
try {
    & $setup -NoShortcut -Destination (Join-Path $base 'broken')
    throw 'Modified package accepted'
} catch {
    if ($_.Exception.Message -notlike 'Checksum mismatch*') {throw}
}
Write-Output 'Installation, plugin migration, rollback, update, executable icon, uninstall and integrity checks passed.'
