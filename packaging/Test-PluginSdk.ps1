#Requires -Version 7.2
# Build example providers outside the application workspace, then load them
# into an isolated copy of the real filesystem adapter. No user plugins change.
$ErrorActionPreference = 'Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    $bin = Join-Path $PWD 'target'
    $stage = Join-Path $bin 'debug/sdk-examples' ([guid]::NewGuid().ToString('N'))
    $suffix = if ($IsWindows) { '.exe' } else { '' }
    foreach ($example in 'zip','virtual-files') {
        $manifest = "sdk/examples/$example/Cargo.toml"
        cargo test --locked --offline --manifest-path $manifest --target-dir $bin
        if ($LASTEXITCODE) {throw "Example tests failed for $example"}
        cargo build --locked --offline --manifest-path $manifest --target-dir $bin
        if ($LASTEXITCODE) {throw "Example build failed for $example"}
        $destination = Join-Path $stage "plugins/example-$example"
        [IO.Directory]::CreateDirectory($destination) | Out-Null
        Copy-Item -LiteralPath "sdk/examples/$example/plugin.json" -Destination $destination
        Copy-Item -LiteralPath (Join-Path $bin "debug/example-$example$suffix") -Destination $destination
    }
    $messages = cargo test --offline --locked --no-run -p itinavis-files --test plugin_process --message-format json
    if ($LASTEXITCODE) {throw 'Failed to build adapter test.'}
    $exe = $messages | ForEach-Object { $_ | ConvertFrom-Json } |
        Where-Object { $_.executable -and $_.target.name -eq 'plugin_process' } | Select-Object -Last 1 -ExpandProperty executable
    $runner = Join-Path $stage "adapter$suffix"
    Copy-Item -LiteralPath $exe -Destination $runner
    $text = Join-Path $stage 'test.txt'
    [IO.File]::WriteAllText($text,'zip example')
    Compress-Archive -LiteralPath $text -DestinationPath (Join-Path $stage 'test.zip')
    & $runner --check-examples
    if ($LASTEXITCODE) {throw 'Installed example failed.'}
    Write-Output 'Installed ZIP and filesystem providers returned the expected bytes.'
} finally {
    Pop-Location
}
