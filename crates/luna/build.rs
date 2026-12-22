//! Incrusta en `luna.exe` el icono de Luna y la información de versión que enseñan el Explorador y
//! el Administrador de tareas. El icono, como el de Linux, se genera desde `luna.png`:
//! `cargo run -p luna-ui --example luna_ico -- crates/luna/assets/luna.ico crates/luna-ui/assets/luna-256.png`

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=assets/luna.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let ico = dir.join("assets").join("luna.ico");
    // Como en `luna_core::version`.
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into()).replace('+', ".");
    let mut n = version.split(['.', '-']).map(|x| x.parse::<u16>().unwrap_or(0));
    let [a, b, c, d] = std::array::from_fn(|_| n.next().unwrap_or(0));
    let rc = format!(
        r#"1 ICON "{ico}"

1 VERSIONINFO
FILEVERSION {a},{b},{c},{d}
PRODUCTVERSION {a},{b},{c},{d}
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "0C0A04B0"
    BEGIN
      VALUE "FileDescription", "Luna"
      VALUE "ProductName", "Luna"
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
      VALUE "OriginalFilename", "luna.exe"
      VALUE "LegalCopyright", "GPL-3.0-or-later"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0C0A, 1200
  END
END
"#,
        ico = ico.display().to_string().replace('\\', "\\\\"),
    );
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("luna.rc");
    std::fs::write(&out, rc).expect("no se pudo escribir luna.rc");
    embed_resource::compile(&out, embed_resource::NONE).manifest_optional().expect("no se pudo compilar luna.rc");
}
