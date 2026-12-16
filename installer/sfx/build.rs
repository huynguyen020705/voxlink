use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=payload/voxlink.exe.gz");
    println!("cargo:rerun-if-changed=payload/voxlink.ico");
    println!("cargo:rerun-if-changed=payload/install.ps1");
    println!("cargo:rerun-if-changed=payload/uninstall.cmd");
    println!("cargo:rerun-if-changed=payload/uninstall.ps1");
    println!("cargo:rerun-if-changed=payload/README.md");

    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let ico_path = manifest_dir.join("payload").join("voxlink.ico");

    if !ico_path.exists() {
        return;
    }

    let windres = ["windres", "C:\\msys64\\mingw64\\bin\\windres.exe"]
        .into_iter()
        .find(|cand| {
            Path::new(cand).exists()
                || Command::new(cand)
                    .arg("--version")
                    .output()
                    .is_ok_and(|o| o.status.success())
        });

    let Some(windres_bin) = windres else {
        println!("cargo:warning=windres not found; building installer without embedded icon resource");
        return;
    };

    let ico_escaped = ico_path.to_string_lossy().replace('\\', "/");
    let rc_path = out_dir.join("voxlink_setup.rc");
    let res_path = out_dir.join("voxlink_setup.o");

    let rc_content = format!(
        r#"1 ICON "{ico_escaped}"

1 VERSIONINFO
FILEVERSION 0,1,0,0
PRODUCTVERSION 0,1,0,0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "VoxLink\0"
      VALUE "FileDescription", "VoxLink 0.1.0 Setup\0"
      VALUE "FileVersion", "0.1.0.0\0"
      VALUE "InternalName", "VoxLink-Setup\0"
      VALUE "OriginalFilename", "VoxLink-Setup-0.1.0.exe\0"
      VALUE "ProductName", "VoxLink\0"
      VALUE "ProductVersion", "0.1.0.0\0"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 1200
  END
END
"#
    );

    if std::fs::write(&rc_path, rc_content).is_err() {
        return;
    }

    let status = Command::new(windres_bin)
        .args(["-i", rc_path.to_str().unwrap(), "-o", res_path.to_str().unwrap()])
        .status();

    if status.is_ok_and(|s| s.success()) && res_path.exists() {
        println!("cargo:rustc-link-arg={}", res_path.display());
    } else {
        println!("cargo:warning=windres failed; building installer without icon resource");
    }
}
