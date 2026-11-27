// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Lo mismo que `chiaki --momentos …`, con consola (para probar sin compilar la app entera):
//! `cargo run -p chiaki-plus --release --example momentos -- <grabación>`.

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match chiaki_plus::momentos::ejecutar(&args) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}
