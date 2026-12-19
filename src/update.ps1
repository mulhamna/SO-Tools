$ErrorActionPreference = 'Stop'
try {
    $parent = Get-Process -Id $env:SO_TOOLS_PARENT -ErrorAction SilentlyContinue
    if ($parent) { $parent.WaitForExit() }
    if ($env:SO_TOOLS_CHANNEL -eq 'github') {
        & ([ScriptBlock]::Create($env:SO_TOOLS_INSTALLER))
    } else {
        & cargo install --locked --registry crates-io --root $env:SO_TOOLS_CARGO_ROOT so-tools
        if ($LASTEXITCODE) { throw 'Cargo gagal memperbarui SO-Tools.' }
        & (Join-Path $env:SO_TOOLS_CARGO_ROOT 'bin/so-tools.exe') --refresh-installed
        if ($LASTEXITCODE) { throw 'Gagal memperbarui salinan pengirim.' }
    }
    Write-Host 'Pembaruan selesai.'
} catch {
    Write-Host $_ -ForegroundColor Red
    Read-Host 'Tekan Enter untuk menutup'
    exit 1
}
