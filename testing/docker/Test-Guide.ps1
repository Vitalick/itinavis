#Requires -Version 7.3
# Run after building the debug plugins. Capture both guides in isolated profiles.
[CmdletBinding()]
param([ValidateSet('en','ru')] [string[]] $Language = @('en','ru'))
$ErrorActionPreference = 'Stop'
$fixtureScript = Join-Path $PSScriptRoot 'Test-OpenSSH.ps1'
$manifest = (Resolve-Path (Join-Path $PSScriptRoot '../../Cargo.toml')).Path
& $fixtureScript -HostName web-01 -CallbackOnly -Callback {
    param($web)
    & $fixtureScript -HostName build-02 -CallbackOnly -Callback {
        param($build)
        Get-Content -LiteralPath $web.KnownHosts | Add-Content -LiteralPath $build.KnownHosts -Encoding ascii
        $prevPort = $env:ITINAVIS_GUIDE_PORT
        $prevPassword = $env:ITINAVIS_GUIDE_PASSWORD
        try {
            $env:ITINAVIS_GUIDE_PORT = $web.Port
            $env:ITINAVIS_GUIDE_PASSWORD = $web.Password
            foreach ($lang in $Language) {
                docker exec $web.Container sh -ec "mkdir -p /srv/$lang/releases/archive && cd /srv/$lang/releases && printf 'Release checklist\n\n1. Upload website.zip\n2. Verify file size\n3. Preview index.html\n' >release.txt && printf 'Build 1042\n\nWeb       ready\nAssets    ready\nTests     passed\n' >status.txt && chown -R itinavis /srv/$lang"
                if ($LASTEXITCODE) { throw 'Cannot prepare the sample folder.' }
                cargo test --offline --locked --manifest-path $manifest -p itinavis-ui --bin itinavis-ui "visual_check::guide::guide_$lang" -- --exact --ignored --nocapture
                if ($LASTEXITCODE) { throw "Guide check failed for $lang" }
            }
        } finally {
            $env:ITINAVIS_GUIDE_PORT = $prevPort
            $env:ITINAVIS_GUIDE_PASSWORD = $prevPassword
        }
    }
}
if ($Language -contains 'en' -and $Language -contains 'ru') {
    foreach ($lang in $Language) {
        cargo test --offline --locked --manifest-path $manifest -p itinavis-ui --bin itinavis-ui "visual_check::guide::files::files_$lang" -- --exact --ignored --nocapture
        if ($LASTEXITCODE) { throw "Local file capture failed for $lang" }
    }
    cargo test --offline --locked --manifest-path $manifest -p itinavis-ui --bin itinavis-ui visual_check::guide::media::guide_media -- --exact --ignored
    if ($LASTEXITCODE) { throw 'Cannot assemble guide images.' }
    $debug = Join-Path (Split-Path -Parent $manifest) 'target/debug'
    foreach ($lang in $Language) {
        cargo test --offline --locked --manifest-path $manifest -p itinavis-ui --bin itinavis-ui "visual_check::recipients::recipients_$lang" -- --exact --ignored --nocapture
        if ($LASTEXITCODE) { throw "Tab drag capture failed for $lang" }
        foreach ($scene in 'workspace_grid','tabs::arrange','windows::detach') {
            $capture = "visual_check::grid::$($scene)_$lang"
            cargo test --offline --locked --manifest-path $manifest -p itinavis-ui --bin itinavis-ui $capture -- --exact --ignored --nocapture
            if ($LASTEXITCODE) { throw "Workspace capture failed for $capture" }
        }
        foreach ($name in 'tab-drag','workspace','four-panes','move-pane','detach') {
            foreach ($variant in $name,"$name-demo") {
                Copy-Item -LiteralPath (Join-Path $debug "$variant-$lang.png") -Destination (Join-Path $debug 'guide/images')
            }
        }
    }
    Write-Output 'Review the generated images under target/debug/guide/images before copying them into docs/images.'
}
