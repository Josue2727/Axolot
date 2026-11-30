//! Build-Script: bettet das App-Logo als EXE-/Fenster-Icon ein (Explorer +
//! Taskbar). Nur für Windows-Targets relevant.
//!
//! Extra: también el manifiesto. Antes lo ponía gpui (feature «windows-manifest»), pero esa
//! feature va apagada en el workspace porque su recurso chocaría con el manifiesto propio del
//! instalador (ver `Cargo.toml`). Es el mismo de gpui: DPI por monitor y controles comunes v6.
//! Solo con comillas dobles: winresource escribe `'` como `\'` en el .rc, rc.exe deja la barra
//! y Windows no abre un exe con el manifiesto roto («side-by-side configuration», 14001).

const MANIFIESTO: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0" xmlns:asmv3="urn:schemas-microsoft-com:asm.v3">
    <asmv3:application>
        <asmv3:windowsSettings>
            <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true</dpiAware>
            <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
        </asmv3:windowsSettings>
    </asmv3:application>
    <dependency>
        <dependentAssembly>
            <assemblyIdentity type="win32"
                name="Microsoft.Windows.Common-Controls"
                version="6.0.0.0" processorArchitecture="*"
                publicKeyToken="6595b64144ccf1df" />
        </dependentAssembly>
    </dependency>
</assembly>
"#;

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../crates/chiaki-ui/assets/logo.ico");
    res.set_manifest(MANIFIESTO);
    // Extra: el nombre con el que el exe se presenta a Windows (aviso del firewall,
    // Administrador de tareas, «Abrir con»). Sin esto, cargo pone el del paquete: «chiaki-app».
    res.set("FileDescription", "Axolot");
    res.set("ProductName", "Axolot");
    res.set("InternalName", "axolot");
    res.set("OriginalFilename", "axolot.exe");
    res.compile().expect("winresource: embedding logo.ico");
}
