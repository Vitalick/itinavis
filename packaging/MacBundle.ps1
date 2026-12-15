#Requires -Version 7.2
# The icon in the repository already contains individually drawn PNG sizes.
# Both ICO and ICNS can store those PNGs without decoding or resampling them.
function New-ItinavisMacIcon([string]$Destination) {
    $ico = [IO.File]::ReadAllBytes((Join-Path $PSScriptRoot 'itinavis.ico'))
    if ($ico.Length -lt 6 -or [BitConverter]::ToUInt32($ico, 0) -ne 0x10000) {
        throw 'Invalid Itinavis icon directory.'
    }
    $count = [BitConverter]::ToUInt16($ico, 4)
    $png = @{}
    for ($i = 0; $i -lt $count; $i++) {
        $entry = 6 + 16 * $i
        $edge = [int]$ico[$entry]
        if (!$edge) { $edge = 256 }
        $length = [BitConverter]::ToUInt32($ico, $entry + 8)
        $offset = [BitConverter]::ToUInt32($ico, $entry + 12)
        if ($length -lt 24 -or $offset + $length -gt $ico.Length -or
            [BitConverter]::ToString($ico, $offset, 8) -ne '89-50-4E-47-0D-0A-1A-0A' -or
            [Net.IPAddress]::NetworkToHostOrder([BitConverter]::ToInt32($ico, $offset + 16)) -ne $edge -or
            [Net.IPAddress]::NetworkToHostOrder([BitConverter]::ToInt32($ico, $offset + 20)) -ne $edge) {
            throw "Expected a square $edge pixel PNG in itinavis.ico."
        }
        $png[$edge] = [byte[]]$ico[$offset..($offset + $length - 1)]
    }

    # The last three chunks are the 16, 32 and 128 point Retina representations.
    $sizes = [ordered]@{ icp4 = 16; icp5 = 32; ic07 = 128; ic08 = 256; ic11 = 32; ic12 = 64; ic13 = 256 }
    $writer = [IO.BinaryWriter]::new([IO.File]::Create($Destination))
    try {
        $writer.Write([Text.Encoding]::ASCII.GetBytes('icns'))
        $writer.Write([int]0)
        foreach ($type in $sizes.Keys) {
            $bytes = $png[$sizes[$type]]
            if (!$bytes) { throw "Missing $($sizes[$type]) pixel icon in itinavis.ico." }
            $writer.Write([Text.Encoding]::ASCII.GetBytes($type))
            $writer.Write([Net.IPAddress]::HostToNetworkOrder([int]($bytes.Length + 8)))
            $writer.Write($bytes)
        }
        $writer.BaseStream.Position = 4
        $writer.Write([Net.IPAddress]::HostToNetworkOrder([int]$writer.BaseStream.Length))
    } finally {
        $writer.Dispose()
    }
}

function Get-ItinavisMacExecutablePath([string]$Name) {
    if ($Name -in 'itinavis-ui','itinavis-cli') { return $Name }
    if ($Name -in 'itinavis-outline','itinavis-table') { return "plugins/$Name/$Name" }
    return "plugins/$Name"
}

function New-ItinavisMacBundle([string]$Stage, [string]$Release, [string]$Version, [string[]]$Binaries, [string[]]$Modules = @()) {
    # Channel and prerelease information belongs in the archive name. Apple
    # requires the two version fields to contain only digits and periods.
    $number = ($Version -split '[-+]', 2)[0]
    if ($number -notmatch '^[0-9]+\.[0-9]+\.[0-9]+$') { throw "Invalid Cargo version $Version." }
    $app = 'Itinavis.app/Contents'
    $resources = Join-Path $Stage "$app/Resources"
    $executables = Join-Path $Stage "$app/MacOS"
    [IO.Directory]::CreateDirectory($resources) | Out-Null
    [IO.Directory]::CreateDirectory((Join-Path $executables 'plugins')) | Out-Null
    foreach ($name in ($Binaries + $Modules)) {
        $relative = Get-ItinavisMacExecutablePath $name
        $file = Join-Path $executables $relative
        if ($name -in 'itinavis-outline','itinavis-table') {
            $id = $name -creplace '^itinavis-', ''
            [IO.Directory]::CreateDirectory((Split-Path -Parent $file)) | Out-Null
            $manifest = "$app/MacOS/plugins/$name/plugin.json"
            Copy-Item -LiteralPath (Join-Path (Split-Path -Parent $PSScriptRoot) "plugins/$id/plugin.json") -Destination (Join-Path $Stage $manifest)
            $manifest
        }
        $source = if ($name -in $Modules) { "plugins/$name" } else { $name }
        Copy-Item -LiteralPath (Join-Path $Release $source) -Destination $file
        "$app/MacOS/$relative"
        if ($IsMacOS) {
            & /bin/chmod 755 $file
            if ($LASTEXITCODE) { throw "Cannot set executable mode for $name." }
            # Only the desktop application and CLI have top-level launchers.
            if ($relative -ne $name) { continue }
            [IO.File]::CreateSymbolicLink((Join-Path $Stage $name), "$app/MacOS/$name") | Out-Null
            $name
        }
    }
    Copy-Item -LiteralPath (Join-Path $Stage 'ThirdPartyNotices.txt') -Destination $resources
    "$app/Resources/ThirdPartyNotices.txt"
    New-ItinavisMacIcon (Join-Path $resources 'Itinavis.icns')
    "$app/Resources/Itinavis.icns"
    $plist = @"
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key><string>en</string>
    <key>CFBundleDisplayName</key><string>Itinavis</string>
    <key>CFBundleName</key><string>Itinavis</string>
    <key>CFBundleIdentifier</key><string>io.github.Vitalick.itinavis</string>
    <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
    <key>CFBundleVersion</key><string>$number</string>
    <key>CFBundleShortVersionString</key><string>$number</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleExecutable</key><string>itinavis-ui</string>
    <key>CFBundleIconFile</key><string>Itinavis.icns</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
"@
    [IO.File]::WriteAllText((Join-Path $Stage "$app/Info.plist"), $plist)
    "$app/Info.plist"
}

function Assert-ItinavisMacPlugins([string[]]$Modules, [object[]]$Plugins, [string[]]$Binaries = @()) {
    $external = @($Plugins | Where-Object { !$_.builtin })
    $expected = @($Modules | ForEach-Object { $_ -creplace '^[a-z]+-|\.dylib$', '' })
    $expected += @($Binaries | Where-Object { $_ -notin 'itinavis-ui','itinavis-cli' })
    if (!$expected.Count -and $Binaries.Count -eq 2) {
        if (@($external | Where-Object { $_.enabled -or $_.status -cne 'missing' }).Count -or
            @($Plugins | Where-Object { $_.builtin -and $_.enabled }).Count -ne 11) {
            throw 'Unexpected plugin state for a core installation.'
        }
        return
    }
    if (!$expected.Count -or !$external.Count -or (Compare-Object $expected $external.id -CaseSensitive)) {
        throw 'The packaged macOS module list differs from the CLI registry.'
    }
    foreach ($plugin in $Plugins) {
        if (!$plugin.enabled -or $plugin.status -cne 'ready') {
            throw "Module $($plugin.id) did not load ($($plugin.status))."
        }
    }
}

# Check the actual archive after extraction. This also verifies that tar kept
# the executable bits, relative links and original paths in SHA256SUMS.
function Test-ItinavisMacArchive([string]$Archive, [string]$Scratch, [string[]]$Binaries, [string[]]$Modules) {
    [IO.Directory]::CreateDirectory($Scratch) | Out-Null
    tar -xzf $Archive -C $Scratch
    if ($LASTEXITCODE) { throw 'Unable to unpack the macOS archive.' }
    Push-Location $Scratch
    try {
        $contents = 'Itinavis.app/Contents'
        & /usr/bin/plutil -lint "$contents/Info.plist" | Out-Null
        if ($LASTEXITCODE) { throw 'Invalid Info.plist.' }
        & /usr/bin/iconutil -c iconset -o check.iconset "$contents/Resources/Itinavis.icns"
        if ($LASTEXITCODE -or !(Test-Path -LiteralPath 'check.iconset/icon_256x256.png')) {
            throw 'The packaged macOS application icon cannot be decoded.'
        }
        foreach ($name in ($Binaries + $Modules)) {
            $relative = Get-ItinavisMacExecutablePath $name
            $path = "$contents/MacOS/$relative"
            & /bin/test -x $path
            if ($LASTEXITCODE) { throw "Invalid executable $path." }
            if ($relative -eq $name) {
                if ((Get-Item -LiteralPath $name).LinkTarget -cne $path) {
                    throw "Invalid symbolic link for $name."
                }
            } elseif ((Test-Path -LiteralPath $name) -or (Test-Path -LiteralPath "$contents/MacOS/$name")) {
                throw "Unexpected plugin entry point for $name."
            }
        }
        & /usr/bin/shasum -a 256 -c SHA256SUMS | Out-Null
        if ($LASTEXITCODE) { throw 'The macOS package checksum check failed.' }
        & ./itinavis-cli --help | Out-Null
        if ($LASTEXITCODE) { throw 'The packaged CLI failed to start.' }
        # Invoke through the archive's relative alias, exercising native
        # discovery next to the executable inside the app bundle.
        $disabled = $env:ITINAVIS_DISABLE_PLUGINS
        try {
            $env:ITINAVIS_DISABLE_PLUGINS = $null
            $registry = & ./itinavis-cli --workspace (Join-Path $PWD.Path 'profile') plugins | ConvertFrom-Json
            if ($LASTEXITCODE) { throw 'The packaged CLI failed to list its modules.' }
            Assert-ItinavisMacPlugins -Modules $Modules -Plugins $registry.plugins -Binaries $Binaries
        } finally {
            $env:ITINAVIS_DISABLE_PLUGINS = $disabled
        }
    } finally {
        Pop-Location
    }
}
