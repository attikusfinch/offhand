//! Embeds the icon and version information. Without the Windows SDK the build still works.
use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let kits = PathBuf::from(env::var_os("ProgramFiles(x86)").unwrap_or_default())
        .join("Windows Kits/10/bin");
    let rc = fs::read_dir(kits)
        .into_iter()
        .flatten()
        .flatten()
        .map(|d| d.path().join("x64/rc.exe"))
        .filter(|p| p.exists())
        .max()
        .unwrap_or_else(|| PathBuf::from("rc.exe"));
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let numbers = version.replace('.', ",") + ",0";
    let path = |file: &str| {
        let p = fs::canonicalize(file).unwrap().display().to_string();
        p.replace(r"\\?\", "").replace('\\', "/")
    };
    let (icon, manifest) = (path("assets/offhand.ico"), path("assets/app.manifest"));
    for bin in ["offhand", "oh"] {
        let script = format!(
            r#"1 ICON "{icon}"
1 24 "{manifest}"
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILETYPE 1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "FileDescription", "Offhand"
      VALUE "ProductName", "Offhand"
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
        );
        fs::write(out.join(format!("{bin}.rc")), script).unwrap();
        let done = Command::new(&rc)
            .current_dir(&out)
            .args(["/nologo", &format!("{bin}.rc")])
            .status()
            .is_ok_and(|s| s.success());
        if done {
            let res = out.join(format!("{bin}.res"));
            println!("cargo:rustc-link-arg-bin={bin}={}", res.display());
        } else {
            println!("cargo:warning=Windows SDK rc.exe is unavailable, building without an icon");
        }
    }
}
