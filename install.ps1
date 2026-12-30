# Installs or updates shareboard on Windows: puts one program in %LOCALAPPDATA%\shareboard.
& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'  # the progress bar makes downloads very slow in Windows PowerShell
    $base = 'https://github.com/Xterbase/shareboard/releases/latest/download'
    $name = 'shareboard-windows-x86_64.exe'
    $folder = Join-Path $env:LOCALAPPDATA 'shareboard'
    $new = Join-Path $folder 'shareboard.new.exe'
    $program = Join-Path $folder 'shareboard.exe'

    New-Item -ItemType Directory -Force $folder | Out-Null
    Invoke-WebRequest -UseBasicParsing "$base/$name" -OutFile $new
    Invoke-WebRequest -UseBasicParsing "$base/$name.sha256" -OutFile "$new.sha256"
    $want = (Get-Content "$new.sha256" -Raw).Trim().Split(' ')[0]
    Remove-Item "$new.sha256"
    if ((Get-FileHash $new -Algorithm SHA256).Hash -ne $want) {
        Remove-Item $new
        throw 'The download is damaged.'
    }
    try { Move-Item -Force $new $program } catch { throw 'shareboard is running. Stop it with Ctrl-C and try again.' }

    $path = [Environment]::GetEnvironmentVariable('Path', 'User')
    if (($path -split ';') -notcontains $folder) {
        [Environment]::SetEnvironmentVariable('Path', (@($path, $folder) | Where-Object { $_ }) -join ';', 'User')
    }
    if (($env:Path -split ';') -notcontains $folder) { $env:Path += ";$folder" }
    Write-Host "Installed $(& $program --version). Run: shareboard show"
}
