# Exercise the foreground menu and its detached worker in a disposable user profile.
param([string]$Binary = 'target/release/so-tools.exe')
$ErrorActionPreference = 'Stop'
$env:LOCALAPPDATA = Join-Path $env:TEMP ([guid]::NewGuid().ToString())
$root = Join-Path $env:LOCALAPPDATA 'SO-Tools'
[IO.Directory]::CreateDirectory($root) | Out-Null
$env:SO_TOOLS_BINARY = (Resolve-Path -LiteralPath $Binary).Path
Copy-Item -LiteralPath $env:SO_TOOLS_BINARY -Destination $root
$file = Join-Path $root 'exp ort.tsv'
[IO.File]::WriteAllText($file, '')
function Invoke-Action([string]$Action, [string]$Body = '') {
    Write-Host "Menguji tindakan $Action"
    $env:SO_TOOLS_ACTION = $Action
    $info = New-Object Diagnostics.ProcessStartInfo
    $info.FileName = 'powershell.exe'
    $info.Arguments = '-NoProfile -NonInteractive -File "{0}/../src/menu.ps1"' -f $PSScriptRoot
    $info.UseShellExecute = $false
    $info.RedirectStandardInput = $true
    $info.RedirectStandardOutput = $true
    $info.StandardOutputEncoding = [Text.Encoding]::UTF8
    $process = [Diagnostics.Process]::Start($info)
    try {
        $bytes = [Text.Encoding]::UTF8.GetBytes($Body)
        $stream = $process.StandardInput.BaseStream
        $stream.Write($bytes, 0, $bytes.Length)
        $stream.Close()
        $output = $process.StandardOutput.ReadToEndAsync()
        if (!$process.WaitForExit(30000)) {
            $process.Kill()
            throw "Proses menu melewati batas 30 detik pada tindakan $Action."
        }
        if (!$output.Wait(5000)) { throw "Output menu masih terbuka setelah tindakan $Action." }
        $result = $output.Result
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
    $expected = @{
        file = (Get-Item -LiteralPath $file).FullName
        endpoint = $endpoint
        health_url = [string]$form.health_url
        payload = $payload
    }
    foreach ($key in $expected.Keys) {
        $actual = $view.$key
        if ($actual -isnot [string] -or $actual -cne $expected[$key]) {
            throw "Status berbeda pada '$key'. Harapan: '$($expected[$key])'. Hasil: '$actual'."
        }
    }
    if ($view.PSObject.Properties['token']) { throw 'Status memuat token.' }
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
