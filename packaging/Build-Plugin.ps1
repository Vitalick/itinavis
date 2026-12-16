#Requires -Version 7.2
# Build one native plugin and its required providers without compiling the applications.
[CmdletBinding(SupportsShouldProcess)]
param(
    [Parameter(Mandatory)]
    [ValidatePattern('^[a-z0-9][a-z0-9-]*$')]
    [string]$Name,
    [Parameter(Mandatory)]
    [ValidateNotNullOrEmpty()]
    [string]$Destination,
    [ValidatePattern('^[a-zA-Z0-9_][a-zA-Z0-9_.-]*$')]
    [string]$Target,
    [switch]$Offline,
    [string]$Rustc = $env:RUSTC,
    [string]$Linker = $env:RUSTC_LINKER
)
$ErrorActionPreference = 'Stop'
& "$PSScriptRoot/Build-Plugins.ps1" -Release @PSBoundParameters
