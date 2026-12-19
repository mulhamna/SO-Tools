$ErrorActionPreference = 'Stop'
$arch = if ($env:PROCESSOR_ARCHITEW6432) { $env:PROCESSOR_ARCHITEW6432 } else { $env:PROCESSOR_ARCHITECTURE }
$assetName = switch ($arch) {
    'AMD64' { 'so-tools.exe' }
    'x86'   { 'so-tools-x86.exe' }
    'ARM64' { 'so-tools-arm64.exe' }
    default { throw "Arsitektur Windows tidak didukung: $arch" }
}

$release = Invoke-RestMethod 'https://api.github.com/repos/mulhamna/SO-Tools/releases/latest'
$asset = $release.assets | Where-Object name -eq $assetName
if ($asset.digest -notmatch '^sha256:[0-9a-f]{64}$') { throw 'Rilis belum menyediakan binary dengan checksum SHA-256.' }

$root = Join-Path $env:LOCALAPPDATA 'SO-Tools'
[IO.Directory]::CreateDirectory($root) | Out-Null
$exe = Join-Path $root 'so-tools.exe'
$temp = Join-Path $root ([guid]::NewGuid().ToString() + '.tmp')
try {
    Invoke-WebRequest -UseBasicParsing -Uri $asset.browser_download_url -OutFile $temp
    if ("sha256:$((Get-FileHash -LiteralPath $temp -Algorithm SHA256).Hash)" -ne $asset.digest) {
        throw 'Checksum binary berbeda dari checksum rilis.'
    }
    if ([IO.File]::Exists($exe)) {
        $backup = "$temp.bak"
        [IO.File]::Replace($temp, $exe, $backup)
        [IO.File]::Delete($backup)
    } else {
        [IO.File]::Move($temp, $exe)
    }
} finally {
    [IO.File]::Delete($temp)
}
$linkPath = Join-Path ([Environment]::GetFolderPath('Programs')) 'SO-Tools.lnk'
$link = (New-Object -ComObject WScript.Shell).CreateShortcut($linkPath)
$link.TargetPath = $exe
$link.Save()
$userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
if (($userPath -split ';') -notcontains $root) {
    $entries = @($userPath, $root) | Where-Object { $_ }
    [Environment]::SetEnvironmentVariable('Path', ($entries -join ';'), 'User')
}
Write-Host 'Buka SO-Tools melalui menu Start atau jalankan so-tools dari terminal baru.'
