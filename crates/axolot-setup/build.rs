//! Icono de Axolot y manifiesto: controles comunes v6 (los diálogos de tareas los necesitan),
//! `asInvoker` (sin el manifiesto, Windows pide administrador a todo lo que se llame «setup») y
//! DPI por monitor.
//!
//! Y la acción del `.msi` (`crates/axolot-msi-ca`): una DLL sin dependencias que se compila aquí
//! con `rustc` y va dentro del exe (`include_bytes!`), así ningún `.msi` sale sin ella, se arme
//! en local o en la CI. Con la CRT estática para no depender de `VCRUNTIME140.dll`.

use std::path::PathBuf;
use std::process::Command;

fn accion_msi() {
    let fuente = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("axolot-msi-ca")
        .join("src")
        .join("lib.rs");
    println!("cargo:rerun-if-changed={}", fuente.display());
    let salida = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR")).join("axolot_msi_ca.dll");
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let destino = std::env::var("TARGET").expect("TARGET");
    let estado = Command::new(&rustc)
        .args(["--crate-name", "axolot_msi_ca", "--crate-type", "cdylib", "--edition", "2024"])
        .args(["--target", &destino])
        .args(["-C", "opt-level=s", "-C", "target-feature=+crt-static", "-C", "debuginfo=0"])
        .args(["-C", "strip=symbols", "--cap-lints", "warn", "-o"])
        .arg(&salida)
        .arg(&fuente)
        .status();
    match estado {
        Ok(e) if e.success() && salida.is_file() => {}
        Ok(e) => panic!(
            "axolot-setup: could not compile the .msi custom action DLL ({}, rustc exited with {e}); \
             the .msi cannot be built without it",
            fuente.display()
        ),
        Err(e) => panic!("axolot-setup: could not run rustc ({}) for the .msi custom action DLL: {e}", rustc.display()),
    }
}

const MANIFIESTO: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="Axolot.Setup" version="1.0.1.0" processorArchitecture="*"/>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0"
        processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
    </windowsSettings>
  </application>
</assembly>
"#;

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // Con un rerun-if-changed, Cargo ya no mira todo el paquete: se nombra lo que se usa.
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../chiaki-ui/assets/logo.ico");
    accion_msi();
    let mut res = winresource::WindowsResource::new();
    res.set_icon_with_id("../chiaki-ui/assets/logo.ico", "1");
    res.set_manifest(MANIFIESTO);
    res.set("FileDescription", "Axolot Setup");
    res.set("ProductName", "Axolot");
    res.compile().expect("winresource: icon and manifest");
}
