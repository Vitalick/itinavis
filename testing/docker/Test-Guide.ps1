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
                docker exec $web.Container sh -ec "mkdir -p /srv/$lang/releases/archive && touch /srv/$lang/releases/notes.md && chown -R itinavis /srv/$lang"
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
    cargo test --offline --locked --manifest-path $manifest -p itinavis-ui --bin itinavis-ui visual_check::guide::media::guide_media -- --exact --ignored
    if ($LASTEXITCODE) { throw 'Cannot assemble guide images.' }
    Write-Output 'Review the generated images under target/debug/guide/images before copying them into docs/images.'
}
