#Requires -Version 7.2
# Run the same GUI, file pane and SSH binaries beside different physical
# module sets. Never change a developer's installed or Cargo-built plugins.
$ErrorActionPreference = 'Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
$previous = $env:ITINAVIS_DISABLE_PLUGINS
try {
    $build = cargo test --offline --locked --no-run --message-format json -p itinavis-ui -p itinavis-files-ui -p itinavis-ssh
    if ($LASTEXITCODE) {throw 'Failed to build test programs'}
    $programs = @($build | ForEach-Object { $_ | ConvertFrom-Json } |
        Where-Object { $_.executable -and $_.profile.test -and $_.target.name -in 'itinavis-ui','itinavis_files_ui','itinavis_ssh' })
    if ($programs.Count -ne 3) {throw 'Expected three test programs'}
    $metadata = cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json -AsHashtable
    $base = Join-Path $metadata.target_directory "plugin-tests" ([guid]::NewGuid().ToString('N'))
    $modules = Get-ChildItem (Join-Path $metadata.target_directory 'debug/plugins') -File -Filter 'itinavis-*' |
        Where-Object Extension -In '.dll','.dylib','.so'
    if (!$modules.Count) {throw 'Build did not stage native modules'}
    $cases = @(
        @{Name='core'; Include=@()},
        @{Name='import-only'; Include=@('import')},
        @{Name='ssh-only'; Include=@('ssh')},
        @{Name='partial'; Omit=@('ftp','s3','ssh','viewer')},
        @{Name='no-shell'; Disable='terminal'},
        @{Name='full'}
    )
    foreach ($case in $cases) {
        $env:ITINAVIS_DISABLE_PLUGINS = $case.Disable
        Write-Output "Testing $($case.Name)"
        $folder = Join-Path $base $case.Name
        $plugins = Join-Path $folder 'plugins'
        [IO.Directory]::CreateDirectory($plugins) | Out-Null
        foreach ($module in $modules) {
            $id = $module.BaseName -replace '^itinavis-', ''
            if ($case.ContainsKey('Include') -and $id -notin $case.Include) {continue}
            if ($id -in $case.Omit) {continue}
            Copy-Item -LiteralPath $module.FullName -Destination $plugins
        }
        foreach ($program in $programs) {
            $filters = @(switch ($program.target.name) {
                'itinavis-ui' {
                    'registered_commands_and_customized_menu_visibility_agree'
                    'empty_window_offers_installed_modules_and_preferences'
                    'catalog_roundtrips_with_disabled_network_plugins'
                    'xml_menu_waits_for_the_catalog_without_opening_a_tab'
                }
                'itinavis_files_ui' {'restored_gallery_and_finder_controls_follow_viewer_availability'}
                'itinavis_ssh' {
                    if ($case.Name -eq 'ssh-only') {'ssh_channel_policy_is_independent_of_the_file_service'}
                }
            })
            if (!$filters.Count) {continue}
            $binary = Join-Path $folder (Split-Path -Leaf $program.executable)
            Copy-Item -LiteralPath $program.executable -Destination $binary
            # PowerShell can return before a Windows GUI subsystem test executable exits.
            $info = [Diagnostics.ProcessStartInfo]::new($binary)
            $info.UseShellExecute = $false
            $info.RedirectStandardOutput = $true
            $info.RedirectStandardError = $true
            $info.ArgumentList.Add('--test-threads=1')
            foreach ($filter in $filters) { $info.ArgumentList.Add($filter) }
            $proc = [Diagnostics.Process]::Start($info)
            $stdout = $proc.StandardOutput.ReadToEndAsync()
            $stderr = $proc.StandardError.ReadToEndAsync()
            $proc.WaitForExit()
            $stdout.Result | Write-Output
            if ($proc.ExitCode -or $stdout.Result -notmatch "test result: ok\. $($filters.Count) passed") {
                throw "Failed or missing tests in $($case.Name), $($program.target.name) ($($proc.ExitCode)) $($stderr.Result)"
            }
            $proc.Dispose()
        }
    }
} finally {
    $env:ITINAVIS_DISABLE_PLUGINS = $previous
    Pop-Location
}
