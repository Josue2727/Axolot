// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Incrusta todas las traducciones: `locales/<código>/*.toml` (revisadas) y
//! `locales-borrador/<código>/*.toml` (traducción automática sin revisión nativa). Para añadir un
//! idioma basta con crear su carpeta; cada parte de la app tiene su archivo para que varias
//! personas puedan traducir a la vez sin pisarse.

use std::{env, fs, path::PathBuf};

fn main() {
    let raiz = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let mut idiomas: Vec<(PathBuf, bool)> = Vec::new();
    for (carpeta, borrador) in [("locales", false), ("locales-borrador", true)] {
        let dir = raiz.join(carpeta);
        println!("cargo:rerun-if-changed={}", dir.display());
        let Ok(entradas) = fs::read_dir(&dir) else {
            assert!(borrador, "falta {carpeta}/");
            continue;
        };
        idiomas.extend(
            entradas
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.is_dir())
                .map(|p| (p, borrador)),
        );
    }
    idiomas.sort_by(|a, b| a.0.file_name().cmp(&b.0.file_name()));
    if let Some(par) = idiomas
        .windows(2)
        .find(|par| par[0].0.file_name() == par[1].0.file_name())
    {
        panic!(
            "{} y {} son el mismo idioma: deja solo una carpeta",
            par[0].0.display(),
            par[1].0.display()
        );
    }
    // (código, ¿borrador?, [(archivo, contenido)])
    let mut codigo = String::from(
        "pub(crate) type Archivos = (&'static str, bool, &'static [(&'static str, &'static str)]);\n\
         pub(crate) const ARCHIVOS: &[Archivos] = &[\n",
    );
    for (d, borrador) in &idiomas {
        println!("cargo:rerun-if-changed={}", d.display());
        let id = d.file_name().unwrap().to_string_lossy();
        let mut partes: Vec<PathBuf> = fs::read_dir(d)
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "toml"))
            .collect();
        partes.sort();
        codigo.push_str(&format!("    ({id:?}, {borrador}, &[\n"));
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
