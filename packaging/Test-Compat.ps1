#Requires -Version 7.2
# End-to-end test. Only locally compiled fixtures are installed in the disposable profile.
param([switch]$Release)
$ErrorActionPreference = 'Stop'
if (!$IsWindows) { return }
$previousProfile=$env:ITINAVIS_WORKER_PROFILE
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    $bin = if ($Release) { 'target/release' } else { 'target/debug' }
    $stage = Join-Path $PWD ("target/compat-tests/" + [guid]::NewGuid().ToString('N'))
    $plugins = Join-Path $stage 'plugins'
    $folder = Join-Path $plugins 'sample provider'
    [IO.Directory]::CreateDirectory($folder) | Out-Null
    foreach ($path in 'itinavis-cli.exe','itinavis-ui.exe','plugins/multi-compat.dll') {
        Copy-Item -LiteralPath (Join-Path $bin $path) -Destination (Join-Path $stage $path)
    }
    $src = 'plugins/compat/tests/fixtures'
    foreach ($pair in @(@('legacy_vfs','wfx64'),@('content','wdx64'),@('viewer','wlx64'))) {
        rustc --edition=2024 --crate-type=cdylib "$src/$($pair[0]).rs" -o "$folder/demo.$($pair[1])"
        if ($LASTEXITCODE) {throw "Could not compile $($pair[0])"}
    }
    Copy-Item -LiteralPath "$folder/demo.wfx64" -Destination "$plugins/demo.wcx64"
    [IO.File]::WriteAllText("$plugins/broken.wfx",'invalid PE')
    [IO.File]::WriteAllText("$folder/demo.wcx",'wrong CPU variant')
    [IO.File]::WriteAllText("$stage/猫.txt",'archive')
    [IO.File]::WriteAllText("$stage/猫.arc",'archive')
    $messages = cargo test --offline --locked --no-run -p itinavis-files --test plugin_process --message-format json
    if ($LASTEXITCODE) {throw 'Failed to build adapter test.'}
    $exe = $messages | ForEach-Object { $_ | ConvertFrom-Json } |
        Where-Object { $_.executable -and $_.target.name -eq 'plugin_process' } | Select-Object -Last 1 -ExpandProperty executable
    Copy-Item -LiteralPath $exe -Destination "$stage/adapter.exe"
    $env:ITINAVIS_WORKER_PROFILE = "$stage/data"
    [IO.Directory]::CreateDirectory($env:ITINAVIS_WORKER_PROFILE) | Out-Null
    & "$stage/adapter.exe" --check-compat
    if ($LASTEXITCODE) {throw 'Archive, filesystem or metadata round trip failed'}
    $proc = Start-Process -FilePath "$stage/itinavis-ui.exe" -ArgumentList @('--itinavis-wlx','wlx-demo',('"' + "$stage/猫.txt" + '"')) -WindowStyle Hidden -PassThru
    if (!$proc.WaitForExit(15000)) { $proc.Kill(); throw 'WLX helper timeout' }
    if ($proc.ExitCode -ne 0) {throw "WLX load failed $($proc.ExitCode)"}
    [IO.File]::WriteAllText("$stage/data/plugins-disabled.json",'["compat"]')
    $entries = (& "$stage/itinavis-cli.exe" --portable plugins | ConvertFrom-Json).plugins
    if ($LASTEXITCODE -or @($entries | Where-Object { $_.id -match '^w..-demo$' -and $_.status -eq 'dependency' }).Count -ne 4) {
        throw 'Disabled compatibility provider did not disable all four fixtures'
    }
    if (!($entries | Where-Object { $_.id -eq 'wfx-broken' -and $_.status -eq 'invalid' })) {throw 'Invalid module marked ready'}
    Write-Output 'All four Windows formats passed the registry, worker and disable checks.'
} finally {
    $env:ITINAVIS_WORKER_PROFILE = $previousProfile
    Pop-Location
}
