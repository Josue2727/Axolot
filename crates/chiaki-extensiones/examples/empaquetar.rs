//! Empaqueta la carpeta de una extensión y la comprueba como lo hace la app al instalarla.
//!
//! ```text
//! cargo run -p chiaki-extensiones --example empaquetar -- docs/extensiones/ejemplo ejemplo.axolot-ext
//! ```
//!
//! Cualquier programa que haga ZIP sirve igual; esto solo ahorra un paso y dice qué está mal.

use std::path::PathBuf;
use std::process::ExitCode;

use chiaki_extensiones::{marca, paquete};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [carpeta, salida] = args.as_slice() else {
        eprintln!("usage: empaquetar <extension folder> <output.{}>", marca::EXTENSION_ARCHIVO);
        return ExitCode::from(2);
    };
    let bytes = match paquete::empaquetar(&PathBuf::from(carpeta)) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("could not read {carpeta}: {e}");
            return ExitCode::FAILURE;
        }
    };
    let p = match paquete::analizar_bytes(&bytes) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("the package would be rejected: {e}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(e) = std::fs::write(salida, &bytes) {
        eprintln!("could not write {salida}: {e}");
        return ExitCode::FAILURE;
    }
    let m = &p.manifiesto;
    println!(
        "{salida}: {} {} by {} ({}), {} bytes",
        m.id,
        m.version,
        m.autor,
        m.licencia,
        bytes.len()
    );
    println!(
        "  {} themes, {} backgrounds, languages: {}",
        p.temas.len(),
        m.fondos.len(),
        if p.idiomas().is_empty() { "-".to_owned() } else { p.idiomas().join(", ") }
    );
    ExitCode::SUCCESS
}
