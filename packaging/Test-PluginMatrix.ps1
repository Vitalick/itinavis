#Requires -Version 7.2
# Run the same GUI, file pane and SSH binaries beside different physical
# module sets. Omitted libraries stay in the original build directory.
param([string]$PluginDirectory)
$ErrorActionPreference = 'Stop'
if ($PluginDirectory) { $PluginDirectory = (Resolve-Path -LiteralPath $PluginDirectory).Path }
Push-Location (Split-Path -Parent $PSScriptRoot)
$previous = $env:ITINAVIS_DISABLE_PLUGINS
try {
    if (!$PluginDirectory) { & "$PSScriptRoot/Build-Plugins.ps1" -Offline | Out-Null }
    $buildCli = cargo build --offline --locked --message-format json -p itinavis-cli --bin itinavis-cli
    if ($LASTEXITCODE) {throw 'Failed to build inventory command'}
    $cli = @($buildCli | ForEach-Object { $_ | ConvertFrom-Json } |
        Where-Object { $_.reason -eq 'compiler-artifact' -and $_.executable -and $_.target.name -eq 'itinavis-cli' })
    if ($cli.Count -ne 1) {throw 'Expected one CLI inventory command'}
    $build = cargo test --offline --locked --no-run --message-format json -p itinavis-ui -p itinavis-files-ui -p itinavis-ssh -p itinavis-viewer -p itinavis-viewer-ui
    if ($LASTEXITCODE) {throw 'Failed to build test programs'}
    $programs = @($build | ForEach-Object { $_ | ConvertFrom-Json } |
        Where-Object { $_.reason -eq 'compiler-artifact' -and $_.executable -and $_.profile.test -and $_.target.name -in 'itinavis-ui','itinavis_files_ui','itinavis_ssh','itinavis_viewer','itinavis_viewer_ui' })
    if ($programs.Count -ne 5) {throw 'Expected five test programs'}
    $metadata = cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json -AsHashtable
    $base = Join-Path $metadata.target_directory "debug/plugin-tests" ([guid]::NewGuid().ToString('N'))
    $ext = if ($IsWindows) { 'dll' } elseif ($IsMacOS) { 'dylib' } else { 'so' }
    . "$PSScriptRoot/PluginNames.ps1"
    if (!$PluginDirectory) { $PluginDirectory = Join-Path $metadata.target_directory "debug/plugins" }
    $modules = @((Get-ItinavisModuleNames $ext).Values | ForEach-Object {
        Get-Item -LiteralPath (Join-Path $PluginDirectory $_)
    })
    if (!$modules.Count) {throw 'Build did not stage native modules'}
    $cases = @(
        @{Name='core'; Include=@()},
        @{Name='broken'; Include=@('sftp','json')},
        @{Name='import-only'; Include=@('import')},
        @{Name='sql-only'; Include=@('sql')},
        @{Name='ssh-only'; Include=@('ssh')},
        @{Name='sftp-without-ssh'; Include=@('sftp')},
        @{Name='sftp-with-ssh'; Include=@('ssh','sftp')},
        @{Name='http-only'; Include=@('http')},
        @{Name='network-only'; Include=@('network')},
        @{Name='without-network'; Include=@('ftp','http','webdav','s3')},
        @{Name='disabled-network'; Include=@('ftp','http','webdav','s3','network'); Disable='network'},
        @{Name='http-with-webdav'; Include=@('http','webdav','network')},
        @{Name='s3-with-network'; Include=@('s3','network')},
        @{Name='disabled-ssh'; Disable='ssh'},
        @{Name='partial'; Omit=@('ftp','s3','ssh','image','pdf','yaml','markdown')},
        @{Name='json-only'; Include=@('json')},
        @{Name='image-only'; Include=@('image')},
        @{Name='table-only'; Include=@('table')},
        @{Name='web-only'; Include=@('web')},
        @{Name='svg-only'; Include=@('svg')},
        $(if ($IsWindows) { @{Name='compat-only'; Include=@('compat')} }),
        $(if ($IsWindows) { @{Name='pdf-only'; Include=@('pdf')} }),
        @{Name='no-viewer'; Disable='viewer'; Omit=@('ssh','sftp')},
        @{Name='no-shell'; Disable='terminal'},
        @{Name='full'}
    )
    foreach ($case in $cases) {
        if (!$case) { continue }
        $env:ITINAVIS_DISABLE_PLUGINS = $case['Disable']
        Write-Output "Testing $($case.Name)"
        $folder = Join-Path $base $case.Name
        $plugins = Join-Path $folder 'plugins'
        [IO.Directory]::CreateDirectory($plugins) | Out-Null
        foreach ($module in $modules) {
            $id = $module.BaseName -creplace '^[a-z]+-', ''
            if ($case.ContainsKey('Include') -and $id -notin $case.Include) {continue}
            if ($id -in $case['Omit']) {continue}
            Copy-Item -LiteralPath $module.FullName -Destination $plugins
        }
        if ($case.Name -eq 'broken') {
            # One unreadable library, one valid library in the wrong slot,
            # and one malformed executable manifest must not break startup.
            [IO.File]::WriteAllText((Join-Path $plugins "terminal-ssh.$ext"), 'invalid')
            Copy-Item -LiteralPath (Join-Path $plugins "viewer-json.$ext") -Destination (Join-Path $plugins "interface-sql.$ext")
            [IO.Directory]::CreateDirectory((Join-Path $plugins 'broken-manifest')) | Out-Null
            [IO.File]::WriteAllText((Join-Path $plugins 'broken-manifest/plugin.json'), '{')
        }
        $inventory = Join-Path $folder (Split-Path -Leaf $cli[0].executable)
        Copy-Item -LiteralPath $cli[0].executable -Destination $inventory
        $registry = & $inventory --portable plugins | ConvertFrom-Json
        if ($LASTEXITCODE -or !$registry.plugins) { throw "Cannot inspect $($case.Name)" }
        $ssh = $registry.plugins | Where-Object id -eq 'ssh'
        $sftp = $registry.plugins | Where-Object id -eq 'sftp'
        $http = $registry.plugins | Where-Object id -eq 'http'
        $network = $registry.plugins | Where-Object id -eq 'network'
        $ftp = $registry.plugins | Where-Object id -eq 'ftp'
        $webdav = $registry.plugins | Where-Object id -eq 'webdav'
        $s3 = $registry.plugins | Where-Object id -eq 's3'
        if ($case.Name -eq 'broken') {
            $sql = $registry.plugins | Where-Object id -eq 'sql'
            $bad = $registry.plugins | Where-Object id -eq 'broken-manifest'
            $json = $registry.plugins | Where-Object id -eq 'json'
            if ($ssh.status -ne 'invalid' -or $sql.status -ne 'incompatible' -or
                $bad.status -ne 'invalid' -or !$json.enabled -or $sftp.status -ne 'dependency') {
                throw 'Invalid providers were not isolated from working modules.'
            }
        }
        if (!$network -or $network.builtin -or $network.kind -ne 'service' -or
            'service' -notin $network.kinds -or $network.settings.Count) {
            throw 'The shared network provider must be a service without settings.'
        }
        if ('network' -notin $webdav.requires -or 'network' -notin $s3.requires -or 'network' -in $ftp.requires) {
            throw 'Only S3 and WebDAV must depend directly on the network service.'
        }
        if ($case.Name -in 'without-network','disabled-network') {
            $status = if ($case.Disable) { 'disabled' } else { 'missing' }
            if ($network.status -ne $status -or $network.enabled -or !$ftp.enabled) {
                throw "Unexpected network or FTP state in $($case.Name)"
            }
            foreach ($provider in $s3,$webdav) {
                if ($provider.enabled -or $provider.status -ne 'dependency' -or 'network' -notin $provider.blocked_by) {
                    throw "$($provider.id) did not report the unavailable network service in $($case.Name)"
                }
            }
        }
        if ($case.Name -eq 'network-only' -and !$network.enabled) { throw 'Network service cannot load on its own.' }
        if ($case.Name -eq 's3-with-network' -and !$s3.enabled) { throw 'S3 failed to load with the network service.' }
        if (!$http -or 'webdav' -notin $http.requires -or 'network' -in $http.requires) { throw 'HTTP must depend on WebDAV for networking' }
        if ($case.Name -in 'http-only','without-network','disabled-network' -and
            ($http.enabled -or $http.status -ne 'dependency' -or 'webdav' -notin $http.blocked_by)) {
            throw 'HTTP did not report the missing WebDAV engine'
        }
        if ($case.Name -eq 'http-with-webdav' -and !$http.enabled) { throw 'HTTP failed to load with WebDAV' }
        if (!$ssh -or !$sftp -or 'ssh' -notin $sftp.requires) { throw 'SFTP must declare its SSH dependency' }
        $expectedSsh = $case.Name -in 'ssh-only','sftp-with-ssh','no-shell','full'
        $expectedSftp = $case.Name -in 'sftp-with-ssh','no-shell','full'
        if ($ssh.enabled -ne $expectedSsh -or $sftp.enabled -ne $expectedSftp) {
            throw "Unexpected SSH or SFTP state in $($case.Name)"
        }
        if ($case.Name -in 'sftp-without-ssh','disabled-ssh','partial' -and
            ($sftp.status -ne 'dependency' -or 'ssh' -notin $sftp.blocked_by)) {
            throw "SFTP did not report the missing SSH dependency in $($case.Name)"
        }
        if ($case.Name -eq 'full' -and @($registry.plugins | Where-Object { !$_.enabled }).Count) {
            throw 'The full installation has disabled providers.'
        }
        if ($case.Name -eq 'full' -and ($registry.plugins.Count -ne (11 + $modules.Count) -or
            @($registry.plugins | Where-Object builtin).Count -ne 11)) {
            throw 'Expected eleven built-ins and all native providers in the full installation.'
        }
        foreach ($entry in $registry.plugins | Where-Object enabled) {
            if (!$entry.name.en -or !$entry.name.ru -or !$entry.description.en -or !$entry.description.ru -or
                !$entry.kinds -or 'multi' -in $entry.kinds -or ('viewer' -eq $entry.kind -and 'viewer' -notin $entry.kinds)) {
                throw "Missing or inconsistent plugin metadata for $($entry.id)."
            }
            if ($entry.kind -eq 'multi' -and $entry.kinds.Count -lt 2) {
                throw "Expected a list of supported types for $($entry.id)."
            }
        }
        foreach ($viewer in ($registry.plugins | Where-Object { $_.kind -eq 'viewer' -and !$_.builtin })) {
            $present = Test-Path -LiteralPath (Join-Path $plugins "viewer-$($viewer.id).$ext")
            if ('viewer' -notin $viewer.requires -or $viewer.enabled -ne ($present -and $case.Name -ne 'no-viewer')) {
                throw "Unexpected availability of $($viewer.id) in $($case.Name)"
            }
        }
        foreach ($program in $programs) {
            $filters = @(switch ($program.target.name) {
                'itinavis-ui' {
                    'registered_commands_and_customized_menu_visibility_agree'
                    'empty_window_offers_installed_modules_and_preferences'
                    'multi_plugin_lists_each_capability_even_offline'
                    if ($case.Name -in 'core','broken','full') { 'unavailable_plugins_survive_cold_start_and_resave_without_running' }
                    if ($case.Name -eq 'core') {
                        'restored_connect_button_targets_only_the_requested_saved_tab'
                        'startup_reuses_pinned_sftp_tab_and_keeps_remote_folder'
                        'restored_ftp_prompts_before_connecting_and_rechecks_the_tab'
                    }
                    'catalog_roundtrips_with_disabled_network_plugins'
                    'xml_menu_waits_for_the_catalog_without_opening_a_tab'
                    'xml_import_requires_the_native_reader'
                    if ($case.Name -eq 'sql-only') { 'plugin_returns_utf8_and_rejects_writes_before_execution' }
                }
                'itinavis_files_ui' {'restored_gallery_and_finder_controls_follow_viewer_availability'}
                'itinavis_viewer' {
                    'document_plugins_follow_availability_without_losing_rules'
                    if ($case.Name -in 'table-only','web-only','full') {
                        'csv_and_map_visitors_transfer_the_full_data_through_the_native_abi'
                    }
                }
                'itinavis_viewer_ui' {
                    if ($case.Name -eq 'core') { 'disabled_viewers_leave_remote_files_in_the_prefix_viewer' }
                    if ($case.Name -eq 'image-only') { 'remote_31_kib_loads_automatically_and_converts_to_bgra' }
                    if ($case.Name -eq 'svg-only') { 'transparent_svg_keeps_xml_in_the_same_download' }
                    if ($case.Name -eq 'pdf-only') { 'remote_pdf_waits_for_confirmation_without_decoding' }
                }
                'itinavis_ssh' {
                    if ($case.Name -eq 'ssh-only') {'ssh_channel_policy_is_independent_of_the_file_service'}
                    if ($case.Name -eq 'sftp-with-ssh') {'each_service_can_be_used_when_the_other_is_disabled'}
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
        # Each successful case contains full copies of the test programs.
        # Retain failed cases for diagnostics, release successful ones as we go.
        $completed = (Resolve-Path -LiteralPath $folder).Path
        if ([IO.Path]::GetDirectoryName($completed) -cne [IO.Path]::GetFullPath($base) -or
            [IO.Path]::GetFileName($completed) -cne $case.Name -or
            (Get-Item -LiteralPath $completed).Attributes -band [IO.FileAttributes]::ReparsePoint) {
            throw "Unexpected test folder: $completed"
        }
        Remove-Item -LiteralPath $completed -Force -Recurse
    }
    [IO.Directory]::Delete($base, $false)
} finally {
    $env:ITINAVIS_DISABLE_PLUGINS = $previous
    Pop-Location
}
