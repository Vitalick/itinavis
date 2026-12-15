# Use the same slot catalog as the native loader. Only source-controlled
# registrations are built. Never enumerate an installation to choose files.
function Get-ItinavisModuleNames([string]$Extension) {
    $root = Split-Path -Parent $PSScriptRoot
    $kinds = @{}
    foreach ($line in Get-Content -LiteralPath (Join-Path $root 'sdk/native/plugin.rs')) {
        if ($line -cmatch '^\s+\w+\s*=\s*\d+\s*=>\s*"([a-z0-9-]+)",\s*"([a-z]+)",$') {
            $kinds.Add($Matches[1], $Matches[2])
        }
    }
    $names = @{}
    foreach ($module in Get-ChildItem -LiteralPath (Join-Path $root 'plugins') -Directory -Filter '*-plugin') {
        $id = $module.Name -creplace '-plugin$', ''
        foreach ($part in 'Cargo.toml', 'register.rs') {
            if (!(Test-Path -LiteralPath (Join-Path $module.FullName $part) -PathType Leaf)) {
                throw "Missing $part for '$id'."
            }
        }
        if (!$kinds.ContainsKey($id)) { throw "Missing SDK type for '$id'." }
        if ($id -in 'pdf', 'compat' -and $Extension -ne 'dll') { continue }
        $names.Add($id, "$($kinds[$id])-$id.$Extension")
    }
    return $names
}
