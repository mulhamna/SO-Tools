use crate::Error;
use std::env;
#[cfg(windows)]
use std::path::Path;

pub fn run() -> Result<(), Error> {
    let exe = env::current_exe()?.canonicalize()?;
    #[cfg(windows)]
    let standalone = env::var_os("LOCALAPPDATA")
        .map(|dir| Path::new(&dir).join("SO-Tools/so-tools.exe"))
        .and_then(|path| path.canonicalize().ok())
        .as_ref()
        == Some(&exe);
    #[cfg(not(windows))]
    let standalone = false;

    let bin = exe.parent().ok_or("Lokasi binary tidak valid.")?;
    let root = bin.parent().ok_or("Lokasi instalasi tidak valid.")?;
    if !standalone
        && !(bin.file_name() == Some("bin".as_ref())
            && (root.join(".crates.toml").is_file() || root.join(".crates2.json").is_file()))
    {
        return Err(
            "Jalankan so-tools update dari instalasi npm, Cargo, atau installer Windows.".into(),
        );
    }

    #[cfg(windows)]
    {
        use std::{os::windows::process::CommandExt, process::Command};
        // Windows releases the executable only after this process exits.
        let shell = Path::new(&env::var_os("SystemRoot").ok_or("SystemRoot kosong")?)
            .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        Command::new(shell)
            .args(["-NoProfile", "-Command", include_str!("update.ps1")])
            .env("SO_TOOLS_PARENT", std::process::id().to_string())
            .env(
                "SO_TOOLS_CHANNEL",
                if standalone { "github" } else { "cargo" },
            )
            .env("SO_TOOLS_CARGO_ROOT", root)
            .env("SO_TOOLS_INSTALLER", include_str!("../install.ps1"))
            .creation_flags(0x00000010) // CREATE_NEW_CONSOLE
            .spawn()?;
        println!("Ikuti hasil pembaruan pada jendela PowerShell.");
    }
    #[cfg(not(windows))]
    if !std::process::Command::new("cargo")
        .args(["install", "--locked", "--registry", "crates-io", "--root"])
        .arg(root)
        .arg("so-tools")
        .status()?
        .success()
    {
        return Err("Cargo gagal memperbarui SO-Tools.".into());
    }
    Ok(())
}
