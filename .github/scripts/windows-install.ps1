$ErrorActionPreference = 'Stop'
$repo = (Get-Location).Path
$work = Join-Path $env:RUNNER_TEMP 'xe-install'
$site = Join-Path $work 'site'
$asset = 'xe-x86_64-windows.zip'
$bin = Join-Path $env:LOCALAPPDATA 'Programs\XE\bin'
$xe = Join-Path $bin 'xe.exe'

function Check($name, $passed) {
    if (-not $passed) { throw "FAILED: $name" }
    Write-Host "ok: $name"
}

function UserPath { @([Environment]::GetEnvironmentVariable('Path', 'User') -split ';') }

function Forget {
    for ($try = 1; Test-Path $bin; $try++) {
        try { Remove-Item -Recurse -Force $bin -ErrorAction Stop }
        catch {
            if ($try -ge 30) {
                Get-CimInstance Win32_Process -Filter "Name = 'xe.exe'" | Format-List ProcessId, CommandLine | Out-Host
                throw
            }
            Start-Sleep 1
        }
    }
    [Environment]::SetEnvironmentVariable('Path', (UserPath | Where-Object { $_ -ne $bin }) -join ';', 'User')
}

New-Item -ItemType Directory -Force $site | Out-Null
Copy-Item "$repo\target\debug\xe.exe" "$work\xe.exe"
Compress-Archive "$work\xe.exe" "$site\$asset"
Copy-Item "$repo\docs\public\install.ps1" $site
$hash = (Get-FileHash "$site\$asset").Hash.ToLower()
$server = Start-Process python -ArgumentList '-m', 'http.server', '8765', '--bind', '127.0.0.1', '--directory', $site -PassThru -WindowStyle Hidden
$env:XE_DOWNLOAD_URL = 'http://127.0.0.1:8765'
$line = 'irm http://127.0.0.1:8765/install.ps1 | iex; xe --version'

try {
    Start-Sleep 3

    Set-Content "$site\sha256sums.txt" "$('0' * 64)  $asset"
    $output = powershell -NoProfile -ExecutionPolicy Bypass -Command $line 2>&1 | Out-String
    Check 'a wrong checksum is refused' ($output.Contains('does not match') -and -not (Test-Path $xe))

    Set-Content "$site\sha256sums.txt" "$hash  $asset"
    foreach ($shell in 'powershell', 'pwsh') {
        Forget
        $output = & $shell -NoProfile -ExecutionPolicy Bypass -Command $line 2>&1 | Out-String
        Write-Host $output
        Check "$shell installs XE and can run it at once" ($output -match 'xe version \d' -and (Test-Path $xe))
        Check "$shell adds XE to the user PATH once" (@(UserPath | Where-Object { $_ -eq $bin }).Count -eq 1)
    }
    & powershell -NoProfile -ExecutionPolicy Bypass -Command $line | Out-Null
    Check 'installing again works' ($LASTEXITCODE -eq 0 -and @(UserPath | Where-Object { $_ -eq $bin }).Count -eq 1)

    $env:CARGO_HOME = Join-Path $work 'cargo'
    $env:RUSTUP_HOME = Join-Path $work 'rustup'
    $env:RUSTUP_TOOLCHAIN = $null
    $env:Path = "$env:SystemRoot\System32;$env:SystemRoot;$env:SystemRoot\System32\WindowsPowerShell\v1.0"
    foreach ($tool in 'rustc', 'cargo', 'gcc', 'link', 'cl') {
        Check "$tool is not on PATH" (-not (Get-Command "$tool.exe" -ErrorAction SilentlyContinue))
    }

    & $xe setup -y
    Check 'xe setup installs Rust and builds a program' ($LASTEXITCODE -eq 0)
    $host_line = & "$env:CARGO_HOME\bin\rustc.exe" -vV | Select-String 'host:'
    Check 'Rust uses the GNU toolchain' ("$host_line" -match 'windows-gnu')
    Set-Content "$work\hello.xe" "fun main():`n    print(`"hello from windows`")"
    $output = & $xe run "$work\hello.xe" | Out-String
    Check 'xe run works' ($output.Trim() -eq 'hello from windows')

    $zone = (Get-TimeZone).Id
    try {
    Set-TimeZone -Id 'Eastern Standard Time'
    Set-Content "$work\system.xe" @'
print(format_date(timestamp(2026, 1, 15, 12), "%F %T %z", "local"))
print(format_date(timestamp(2026, 7, 15, 12), "%F %T %z", "local"))
print(timestamp(2026, 11, 1, 1, 30, 0, "local"), date(-20000000000, "local")["year"])
print(parallel(lambda n: n * n, [1, 2, 3]))
spawn(lambda: http_serve(8799, {"GET /": lambda request: "served"}))
for attempt in range(100):
    try:
        print(http_get("http://127.0.0.1:8799/")["body"])
        break
    catch IOError as e:
        sleep(0.1)
exit(0)
'@
    $output = & $xe run "$work\system.xe" | Out-String
    } finally {
        Set-TimeZone -Id $zone
    }
    Write-Host $output
    $expected = '2026-01-15 07:00:00 -0500', '2026-07-15 08:00:00 -0400', '1793511000 1336', '[1, 4, 9]', 'served'
    Check 'local time, tasks and the HTTP server work' (($output.Trim() -split '\r?\n') -join '|' -eq ($expected -join '|'))

    Forget
    $window = Start-Process "$work\xe.exe" -PassThru
    $deadline = (Get-Date).AddSeconds(90)
    while ((Get-Date) -lt $deadline -and -not ((UserPath) -contains $bin)) { Start-Sleep 1 }
    Check 'opening xe.exe installs XE' ((Test-Path $xe) -and (UserPath) -contains $bin)
    do {
        Start-Sleep 2
        $children = @(Get-CimInstance Win32_Process -Filter "ParentProcessId = $($window.Id) AND Name = 'xe.exe'")
    } while ((Get-Date) -lt $deadline -and $children.Count -gt 0)
    Check 'the window stays open when it has finished' ($children.Count -eq 0 -and -not $window.HasExited)
    Stop-Process -Id $window.Id
}
finally {
    Stop-Process -Id $server.Id
}
