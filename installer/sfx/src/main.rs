#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::fs;
use std::io::{self, Read};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use flate2::read::GzDecoder;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

static PAYLOAD_VOXLINK_GZ: &[u8] = include_bytes!("../payload/voxlink.exe.gz");
static PAYLOAD_ICON: &[u8] = include_bytes!("../payload/voxlink.ico");
static PAYLOAD_INSTALL_PS1: &[u8] = include_bytes!("../payload/install.ps1");
static PAYLOAD_UNINSTALL_CMD: &[u8] = include_bytes!("../payload/uninstall.cmd");
static PAYLOAD_UNINSTALL_PS1: &[u8] = include_bytes!("../payload/uninstall.ps1");
static PAYLOAD_README: &[u8] = include_bytes!("../payload/README.md");

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn extract_payload(dir: &Path) -> io::Result<()> {
    let mut decoder = GzDecoder::new(PAYLOAD_VOXLINK_GZ);
    let mut exe_bytes = Vec::with_capacity(16 * 1024 * 1024);
    decoder.read_to_end(&mut exe_bytes)?;

    fs::write(dir.join("voxlink.exe"), &exe_bytes)?;
    fs::write(dir.join("voxlink.ico"), PAYLOAD_ICON)?;
    fs::write(dir.join("install.ps1"), PAYLOAD_INSTALL_PS1)?;
    fs::write(dir.join("uninstall.cmd"), PAYLOAD_UNINSTALL_CMD)?;
    fs::write(dir.join("uninstall.ps1"), PAYLOAD_UNINSTALL_PS1)?;
    fs::write(dir.join("README.md"), PAYLOAD_README)?;
    Ok(())
}

fn main() {
    let temp_dir = std::env::temp_dir().join(format!("voxlink-setup-{}", std::process::id()));
    let _ = fs::remove_dir_all(&temp_dir);
    if let Err(err) = fs::create_dir_all(&temp_dir) {
        eprintln!("Failed to create temp directory: {err}");
        std::process::exit(1);
    }
    let _guard = TempDirGuard(temp_dir.clone());

    if let Err(err) = extract_payload(&temp_dir) {
        eprintln!("Failed to extract VoxLink setup payload: {err}");
        std::process::exit(1);
    }

    let install_ps1 = temp_dir.join("install.ps1");
    let mut cmd = Command::new("powershell.exe");
    cmd.creation_flags(CREATE_NO_WINDOW)
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-WindowStyle",
            "Hidden",
            "-File",
        ])
        .arg(&install_ps1);

    for arg in std::env::args_os().skip(1) {
        cmd.arg(arg);
    }

    let code = match cmd.status() {
        Ok(status) => status.code().unwrap_or(1),
        Err(err) => {
            eprintln!("Failed to launch PowerShell setup wizard: {err}");
            1
        }
    };

    drop(_guard);
    std::process::exit(code);
}
