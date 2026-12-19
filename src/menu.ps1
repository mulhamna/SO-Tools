$ErrorActionPreference = 'Stop'
[Console]::InputEncoding = [Text.UTF8Encoding]::new($false)
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$root = Join-Path $env:LOCALAPPDATA 'SO-Tools'
[IO.Directory]::CreateDirectory($root) | Out-Null
$exe = Join-Path $root 'so-tools.exe'
$settings = Join-Path $root 'config.xml'
$stopFile = Join-Path $root 'worker.stop'
$workerLock = Join-Path $root 'worker.lock'
$menuLock = [IO.File]::Open((Join-Path $root 'menu.lock'), 'OpenOrCreate', 'Write', 'None')

function Test-Running {
    try {
        $handle = [IO.File]::Open($workerLock, 'OpenOrCreate', 'Write', 'None')
        $handle.Dispose()
        return $false
    } catch [IO.IOException] {
        if (($_.Exception.GetBaseException().HResult -band 65535) -ne 32) { throw }
        return $true
    }
}

function Install-Sender {
    if ($env:SO_TOOLS_BINARY -ne $exe) { Copy-Item -LiteralPath $env:SO_TOOLS_BINARY -Destination $exe -Force }
    $linkPath = Join-Path ([Environment]::GetFolderPath('Programs')) 'SO-Tools.lnk'
    $link = (New-Object -ComObject WScript.Shell).CreateShortcut($linkPath)
    $link.TargetPath = $exe
    $link.Save()
    Write-Host 'Buka SO-Tools melalui menu Start.'
}

function Set-Configuration {
    $reader = [IO.StreamReader]::new([Console]::OpenStandardInput(), [Text.Encoding]::UTF8, $true)
    try { $form = $reader.ReadToEnd() | ConvertFrom-Json } finally { $reader.Dispose() }
    $file = Get-Item -LiteralPath $form.file
    if ($file -isnot [IO.FileInfo]) { throw 'Pilih file ekspor.' }
    $token = ConvertTo-SecureString -String $form.token -AsPlainText -Force
    $config = @{ File = $file.FullName; Endpoint = $form.endpoint; HealthUrl = [string]$form.health_url; Token = $token; Payload = $form.payload }
    $temp = Join-Path $root 'config.tmp'
    $config | Export-Clixml -LiteralPath $temp
    if ([IO.File]::Exists($settings)) {
        $backup = Join-Path $root 'config.previous'
        [IO.File]::Replace($temp, $settings, $backup)
        [IO.File]::Delete($backup)
    } else { [IO.File]::Move($temp, $settings) }
}

function Get-StatePath($cfg) {
    $hash = [Security.Cryptography.SHA256]::Create()
    try {
        $key = [Text.Encoding]::UTF8.GetBytes($cfg.File.ToUpperInvariant() + [char]0 + $cfg.Endpoint)
        Join-Path $root (([BitConverter]::ToString($hash.ComputeHash($key))) + '.cursor')
    } finally { $hash.Dispose() }
}

function Start-Sender {
    if (!(Test-Path -LiteralPath $exe)) { throw 'Pilih Pasang terlebih dahulu.' }
    if (!(Test-Path -LiteralPath $settings)) { throw 'Pilih Konfigurasi terlebih dahulu.' }
    $cfg = Import-Clixml -LiteralPath $settings
    $state = Get-StatePath $cfg
    [IO.File]::Delete($stopFile)
    $env:SO_TOOLS_STOP = $stopFile
    $env:SO_TOOLS_WORKER_LOG = Join-Path $root 'sender.log'
    $env:SO_TOOLS_PAYLOAD = $cfg.Payload
    $env:INGEST_URL = $cfg.Endpoint
    $env:SENDER_TOKEN = [Net.NetworkCredential]::new('', $cfg.Token).Password
    try {
        $arguments = '"{0}" "{1}"' -f $cfg.File, $state
        # Launch independently of the menu's redirected standard handles.
        $info = New-Object Diagnostics.ProcessStartInfo
        $info.FileName = $exe
        $info.Arguments = $arguments
        $info.UseShellExecute = $true
        $info.WindowStyle = 'Hidden'
        $process = [Diagnostics.Process]::Start($info)
    } finally { Remove-Item Env:SENDER_TOKEN }
    for ($i = 0; $i -lt 100; $i++) {
        if ($process.HasExited) { throw "Pengirim berhenti. Periksa $root\sender.log." }
        if (Test-Running) { return }
        Start-Sleep -Milliseconds 100
    }
    [IO.File]::WriteAllText($stopFile, '')
    throw 'Pengirim belum siap. Permintaan berhenti sudah tersimpan.'
}

try {
    $running = Test-Running
    $action = $env:SO_TOOLS_ACTION
    if ($running -and $action -in 'install','save','start') { throw 'Nonaktifkan pengirim terlebih dahulu.' }
    switch ($action) {
        'status' {
            $view = @{running=$running; file=''; endpoint=''; payload='{}'; health_url=''; state=''}
            if (Test-Path -LiteralPath $settings) {
                $cfg = Import-Clixml -LiteralPath $settings
                $view.file = [string]$cfg.File
                $view.state = Get-StatePath $cfg
                $view.endpoint = [string]$cfg.Endpoint
                $view.health_url = [string]$cfg.HealthUrl
                $view.payload = [string]$cfg.Payload
            }
            $view | ConvertTo-Json -Compress
        }
        'install' { Install-Sender }
        'save' { Set-Configuration }
        'start' { Start-Sender }
        'request-stop' { if ($running) { [IO.File]::WriteAllText($stopFile, '') } }
        'stop' {
            if ($running) {
                [IO.File]::WriteAllText($stopFile, '')
                while (Test-Running) { Start-Sleep -Milliseconds 200 }
            }
        }
        default { throw 'Operasi tidak dikenal.' }
    }
} finally { $menuLock.Dispose() }
