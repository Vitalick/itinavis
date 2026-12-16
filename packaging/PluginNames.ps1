# Use the same slot catalog as the native loader. Only source-controlled
# registrations are built. Never enumerate an installation to choose files.
function Get-ItinavisModuleNames([string]$Extension, [string[]]$Name) {
    $root = Split-Path -Parent $PSScriptRoot
    $kinds = @{}
    $slots = @{}
    foreach ($line in Get-Content -LiteralPath (Join-Path $root 'sdk/native/plugin.rs')) {
        if ($line -cmatch '^\s+(\w+)\s*=\s*\d+\s*=>\s*"([a-z0-9-]+)",\s*"([a-z]+)",$') {
            $slots.Add($Matches[1], $Matches[2])
            $kinds.Add($Matches[2], $Matches[3])
        }
    }
    $names = @{}
    $registrations = @{}
    foreach ($module in Get-ChildItem -LiteralPath (Join-Path $root 'plugins') -Directory -Filter '*-plugin') {
        $id = $module.Name -creplace '-plugin$', ''
        foreach ($part in 'Cargo.toml', 'register.rs') {
            if (!(Test-Path -LiteralPath (Join-Path $module.FullName $part) -PathType Leaf)) {
                throw "Missing $part for '$id'."
            }
        }
        if (!$kinds.ContainsKey($id)) { throw "Missing SDK type for '$id'." }
        $registrations.Add($id, (Join-Path $module.FullName 'register.rs'))
        if ($id -in 'pdf', 'compat' -and $Extension -ne 'dll') { continue }
        $names.Add($id, "$($kinds[$id])-$id.$Extension")
    }
    if (!$Name) { $Name = @($names.Keys | Sort-Object) }

    # Resolve only required native modules. Built-ins are already in the host.
    # Read the same registrations as the offline catalog in itinavis-plugins.
    $selected = [ordered]@{}
    $pending = @{}
    function Add-ItinavisRequiredModule([string]$Id) {
        if ($Id -cnotin $names.Keys) { throw "No registered Cargo provider named '$Id'." }
        if ($selected.Contains($Id)) { return }
        if ($pending.ContainsKey($Id)) { throw "Circular plugin dependency at '$Id'." }
        $pending.Add($Id, $true)
        $register = Get-Content -LiteralPath $registrations[$Id] -Raw
        if ($register -cnotmatch '(?m)^\s+requires:\s*\[([^\]]*)\]') { throw "Missing requirements for '$Id'." }
        foreach ($slot in ($Matches[1] -split ',')) {
            $slot = $slot.Trim()
            if (!$slot) { continue }
            $dependency = $slots[$slot]
            if (!$dependency) { throw "Unknown dependency '$slot' for '$Id'." }
            if ($registrations.ContainsKey($dependency)) { Add-ItinavisRequiredModule $dependency }
        }
        $pending.Remove($Id)
        $selected.Add($Id, $names[$Id])
    }
    foreach ($id in $Name) { Add-ItinavisRequiredModule $id }
    return $selected
}
