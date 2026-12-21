#Requires -Version 7.2
[CmdletBinding()]
param(
    [ValidateSet('preview','stable')][string]$Channel = 'preview',
    [switch]$CoreOnly,
    [switch]$TestInstall
)
$ErrorActionPreference = 'Stop'
$arguments = @("$PSScriptRoot/build.py", 'package', '--channel', $Channel)
if ($CoreOnly) { $arguments += '--core-only' }
if ($TestInstall) { $arguments += '--test-install' }
uv run @arguments
if ($LASTEXITCODE) { throw 'Native packaging failed.' }
