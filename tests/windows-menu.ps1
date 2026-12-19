# Exercise the foreground menu and its detached worker in a disposable user profile.
$ErrorActionPreference = 'Stop'
$env:LOCALAPPDATA = Join-Path $env:TEMP ([guid]::NewGuid().ToString())
$root = Join-Path $env:LOCALAPPDATA 'SO-Tools'
[IO.Directory]::CreateDirectory($root) | Out-Null
$env:SO_TOOLS_BINARY = (Resolve-Path target/release/so-tools.exe).Path
Copy-Item -LiteralPath $env:SO_TOOLS_BINARY -Destination $root
$file = Join-Path $root 'exp ort.tsv'
[IO.File]::WriteAllText($file, '')
function Invoke-Action([string]$Action, [string]$Body = '') {
    $env:SO_TOOLS_ACTION = $Action
    $info = New-Object Diagnostics.ProcessStartInfo
    $info.FileName = 'powershell.exe'
    $info.Arguments = '-NoProfile -NonInteractive -File "{0}/../src/menu.ps1"' -f $PSScriptRoot
    $info.UseShellExecute = $false
    $info.RedirectStandardInput = $true
    $info.RedirectStandardOutput = $true
    $process = [Diagnostics.Process]::Start($info)
    try {
        $bytes = [Text.Encoding]::UTF8.GetBytes($Body)
        $stream = $process.StandardInput.BaseStream
        $stream.Write($bytes, 0, $bytes.Length)
        $stream.Close()
        $result = $process.StandardOutput.ReadToEnd()
        $process.WaitForExit()
        if ($process.ExitCode) { throw "Operasi $Action gagal." }
        if ($result) { $result }
    } finally { $process.Dispose() }
}
$endpoint = 'http://127.0.0.1:48150/demo'
foreach ($payload in '{}', '{"names":{"chip":"tag_id"},"extra":{"device_id":"finish"}}') {
    $form = @{file=$file; endpoint=$endpoint; payload=$payload; token='demo'}
    if ($payload -ne '{}') { $form.health_url = 'http://127.0.0.1:48150/health' }
    Invoke-Action save ($form | ConvertTo-Json -Compress)
    $view = Invoke-Action status | ConvertFrom-Json
    if ($view.payload -cne $payload -or $view.file -ne $file -or $view.token -or $view.health_url -ne [string]$form.health_url) { throw 'Konfigurasi berbeda.' }
}
try {
    Invoke-Action start
    try {
        $probe = [IO.File]::Open("$root/worker.lock", 'Open', 'Write', 'None')
        $probe.Dispose()
        throw 'Pengirim berhenti setelah menu tutup.'
    } catch [IO.IOException] {
        if (($_.Exception.GetBaseException().HResult -band 65535) -ne 32) { throw }
    }
} finally {
    Invoke-Action stop
}
$probe = [IO.File]::Open("$root/worker.lock", 'Open', 'Write', 'None')
$probe.Dispose()
