use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    let env = |k: &str| std::env::var(k).unwrap_or_default();
    if env("CARGO_CFG_TARGET_OS") != "windows" || env("CARGO_CFG_TARGET_ENV") != "gnu" {
        return;
    }

    println!("cargo:rustc-link-arg-bins=-Wl,--stack,16777216");
    let out = env("OUT_DIR");
    let (rc, obj) = (format!("{out}/iris.rc"), format!("{out}/iris.o"));
    std::fs::write(
        &rc,
        format!(
            r#"1 ICON "assets/icon.ico"
1 VERSIONINFO
FILEVERSION {v},0
PRODUCTVERSION {v},0
FILEOS 0x40004
FILETYPE 1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "CamilaTokisaki"
      VALUE "FileDescription", "Iris"
      VALUE "FileVersion", "{ver}"
      VALUE "InternalName", "Iris"
      VALUE "LegalCopyright", "Copyright (C) 2021-2026 CamilaTokisaki. All rights reserved."
      VALUE "OriginalFilename", "Iris.exe"
      VALUE "ProductName", "Iris"
      VALUE "ProductVersion", "{ver}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
            v = env("CARGO_PKG_VERSION").replace('.', ","),
            ver = env("CARGO_PKG_VERSION"),
        ),
    )
    .unwrap();

    match Command::new("x86_64-w64-mingw32-windres")
        .args([&rc, "-O", "coff", "-o", &obj])
        .status()
    {
        Ok(s) if s.success() => println!("cargo:rustc-link-arg-bins={obj}"),
        _ => println!("cargo:warning=windres не найден, Iris.exe будет без значка"),
    }
}
