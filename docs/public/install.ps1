& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

    if (-not [Environment]::Is64BitOperatingSystem) {
        throw 'XE needs 64-bit Windows.'
    }

    $asset = 'xe-x86_64-windows.zip'
    $releases = 'https://github.com/V8V88V8V88/XE/releases'
    $base = if ($env:XE_DOWNLOAD_URL) { $env:XE_DOWNLOAD_URL }
        elseif ($env:XE_VERSION) { "$releases/download/$env:XE_VERSION" }
        else { "$releases/latest/download" }
    $target = if ($env:XE_INSTALL_DIR) { $env:XE_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA 'Programs\XE\bin' }
    $temp = Join-Path ([IO.Path]::GetTempPath()) ('xe-install-' + [Guid]::NewGuid())
    New-Item -ItemType Directory -Path $temp | Out-Null

    try {
        $sums = Join-Path $temp 'sha256sums.txt'
        Invoke-WebRequest -UseBasicParsing "$base/sha256sums.txt" -OutFile $sums
        if (-not (Select-String -Path $sums -SimpleMatch $asset -Quiet)) {
            $asset = 'xe-x86_64-pc-windows-gnu.zip'
        }
        $zip = Join-Path $temp $asset
        Write-Host "Downloading $asset..."
        Invoke-WebRequest -UseBasicParsing "$base/$asset" -OutFile $zip

        $expected = Get-Content $sums | ForEach-Object {
            $hash, $name = $_ -split '\s+', 2
            if ($name -and $name.TrimStart('*') -eq $asset) { $hash }
        } | Select-Object -First 1
        if (-not $expected) {
            throw "sha256sums.txt has no entry for $asset."
        }
        if ((Get-FileHash -Algorithm SHA256 $zip).Hash -ne $expected) {
            throw "The checksum of $asset does not match sha256sums.txt. Do not use this download."
        }
        Write-Host 'Checksum verified.'

        Expand-Archive -Path $zip -DestinationPath $temp
        $xe = Join-Path $temp 'xe.exe'
        if (@($env:Path -split ';') -notcontains $target) {
            $env:Path = "$target;$env:Path"
        }
        & $xe install --to $target
        if ($LASTEXITCODE -ne 0) {
            throw 'XE was not installed.'
        }

        $current = [Environment]::GetEnvironmentVariable('Path', 'User')
        if (@($current -split ';') -notcontains $target) {
            [Environment]::SetEnvironmentVariable('Path', (@($target, $current) | Where-Object { $_ }) -join ';', 'User')
        }
        Write-Host "Run 'xe setup' next. It checks for Rust, which XE uses to build programs, and offers to install it."
    }
    finally {
        Remove-Item -Recurse -Force $temp -ErrorAction SilentlyContinue
    }
}
