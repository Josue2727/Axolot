// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Incrusta todas las traducciones: `locales/<código>/*.toml`. Para añadir un idioma basta con
//! crear su carpeta; cada parte de la app tiene su archivo para que varias personas puedan
//! traducir a la vez sin pisarse.

use std::{env, fs, path::PathBuf};

fn main() {
    let dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("locales");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut idiomas: Vec<PathBuf> = fs::read_dir(&dir)
        .expect("locales/")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    idiomas.sort();
    let mut codigo = String::from("pub(crate) const ARCHIVOS: &[(&str, &[(&str, &str)])] = &[\n");
    for d in &idiomas {
        println!("cargo:rerun-if-changed={}", d.display());
        let id = d.file_name().unwrap().to_string_lossy();
        let mut partes: Vec<PathBuf> = fs::read_dir(d)
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "toml"))
            .collect();
        partes.sort();
        codigo.push_str(&format!("    ({id:?}, &[\n"));
        for p in &partes {
            println!("cargo:rerun-if-changed={}", p.display());
            let nombre = p.file_name().unwrap().to_string_lossy();
            codigo.push_str(&format!(
                "        ({nombre:?}, include_str!({:?})),\n",
                p.display().to_string()
            ));
        }
        codigo.push_str("    ]),\n");
    }
    codigo.push_str("];\n");
    fs::write(
        PathBuf::from(env::var("OUT_DIR").unwrap()).join("idiomas.rs"),
        codigo,
    )
    .unwrap();
}
