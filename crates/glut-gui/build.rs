//! What Windows shows of the program outside its window: its icon, its name and its version. The icon file is
//! `app-icon.svg` in the sizes Windows asks for, and the one the window itself takes (GPUI looks for the number 1).

use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/app-icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let told = |name: &str| std::env::var(name).expect("cargo says it");
    let version = told("CARGO_PKG_VERSION");
    let numbers =
        ["MAJOR", "MINOR", "PATCH"].map(|part| told(&format!("CARGO_PKG_VERSION_{part}")));
    let numbers = numbers.join(",");
    let icon = Path::new(&told("CARGO_MANIFEST_DIR")).join("assets/app-icon.ico");
    let icon = icon.to_string_lossy().replace('\\', "/");
    // 040904B0: the words are English, in UTF-16.
    let resources = format!(
        r#"1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {numbers},0
PRODUCTVERSION {numbers},0
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "FileDescription", "Glut"
      VALUE "ProductName", "Glut"
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
      VALUE "OriginalFilename", "glut-gui.exe"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 0x04B0
  END
END
"#
    );
    let file = Path::new(&told("OUT_DIR")).join("glut-gui.rc");
    std::fs::write(&file, resources).expect("the build's own folder");
    embed_resource::compile(&file, embed_resource::NONE)
        .manifest_optional()
        .expect("a resource compiler");
}
