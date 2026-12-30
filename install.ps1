# Installs or updates agentandem on Windows: puts one program in %LOCALAPPDATA%\agentandem.
& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'  # the progress bar makes downloads very slow in Windows PowerShell
    $releases = if ($env:AGENTANDEM_RELEASES) { $env:AGENTANDEM_RELEASES } else { 'https://github.com/Xterbase/Agentandem/releases' }
    $base = "$releases/latest/download"
    $name = 'agentandem-windows-x86_64.exe'
    $folder = Join-Path $env:LOCALAPPDATA 'agentandem'
    $new = Join-Path $folder 'agentandem.new.exe'
    $program = Join-Path $folder 'agentandem.exe'

    New-Item -ItemType Directory -Force $folder | Out-Null
    Invoke-WebRequest -UseBasicParsing "$base/$name" -OutFile $new
    Invoke-WebRequest -UseBasicParsing "$base/$name.sha256" -OutFile "$new.sha256"
    $want = (Get-Content "$new.sha256" -Raw).Trim().Split(' ')[0]
    Remove-Item "$new.sha256"
    if ((Get-FileHash $new -Algorithm SHA256).Hash -ne $want) {
        Remove-Item $new
        throw 'The download is damaged.'
    }
    $version = & $new --version
    if ($LASTEXITCODE -ne 0) {
        Remove-Item $new
        throw 'The downloaded program does not run on this computer.'
    }

    # Windows does not overwrite a running program but lets it be renamed; the next install removes what is left.
    Get-ChildItem $folder -Filter 'agentandem.old-*.exe' | Remove-Item -Force -ErrorAction SilentlyContinue
    $old = Join-Path $folder "agentandem.old-$([Guid]::NewGuid().ToString('N')).exe"
    if (Test-Path $program) { Move-Item $program $old }
    try { Move-Item $new $program } catch {
        if (Test-Path $old) { Move-Item $old $program }
        throw
    }
    Remove-Item $old -Force -ErrorAction SilentlyContinue

    $path = [Environment]::GetEnvironmentVariable('Path', 'User')
    if (($path -split ';') -notcontains $folder) {
        [Environment]::SetEnvironmentVariable('Path', (@($path, $folder) | Where-Object { $_ }) -join ';', 'User')
    }
    if (($env:Path -split ';') -notcontains $folder) { $env:Path += ";$folder" }
    Write-Host "Installed $version. Run: agentandem show"
}
