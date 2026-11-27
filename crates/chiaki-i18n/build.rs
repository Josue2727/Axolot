// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Incrusta todos los `locales/*.toml`: para añadir un idioma basta con crear su archivo.

use std::{env, fs, path::PathBuf};

fn main() {
    let dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("locales");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut archivos: Vec<PathBuf> = fs::read_dir(&dir)
        .expect("locales/")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .collect();
    archivos.sort();
    let mut codigo = String::from("pub(crate) const ARCHIVOS: &[(&str, &str)] = &[\n");
    for p in &archivos {
        println!("cargo:rerun-if-changed={}", p.display());
        let id = p.file_stem().unwrap().to_string_lossy();
        codigo.push_str(&format!(
            "    ({id:?}, include_str!({:?})),\n",
            p.display().to_string()
        ));
    }
    codigo.push_str("];\n");
    fs::write(
        PathBuf::from(env::var("OUT_DIR").unwrap()).join("idiomas.rs"),
        codigo,
    )
    .unwrap();
}
