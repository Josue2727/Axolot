// SPDX-License-Identifier: AGPL-3.0-only
// Extra: prueba de Axolot.
//! El decodificador marca los cuadros dañados (`DecodedFrame::damaged`) y los cuadros clave
//! (`DecodedFrame::key`) con las banderas que deja FFmpeg, leídas por la tabla de la versión
//! cargada. Se genera un H.264 con un cuadro clave cada 30 (con el `ffmpeg.exe` de
//! `CHIAKI_FFMPEG_DIR`), se corta a la mitad el cuadro 40 (como si faltaran sus últimos paquetes)
//! y se decodifica por software: ese sale dañado y nada antes; los cuadros clave, marcados.
//!
//! `cargo test -p chiaki-media --test cuadro_danado -- --ignored --nocapture`

use std::path::PathBuf;
use std::process::Command;

use chiaki_core::Codec;
use chiaki_media::{Decoder, HwBackend};

const DANADO: usize = 40;

fn h264() -> Option<Vec<u8>> {
    let dir = std::env::var_os("CHIAKI_FFMPEG_DIR").map(PathBuf::from)?;
    let exe = dir.join(if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" });
    if !exe.exists() {
        eprintln!("sin ffmpeg en CHIAKI_FFMPEG_DIR");
        return None;
    }
    let salida = std::env::temp_dir().join(format!("axolot-danado-{}.h264", std::process::id()));
    let ok = Command::new(exe)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=60"])
        .args(["-frames:v", "60", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-threads", "1"])
        .args([
            "-x264-params",
            "keyint=30:min-keyint=30:scenecut=0:bframes=0",
            "-f",
            "h264",
        ])
        .arg(&salida)
        .status()
        .ok()?
        .success();
    if !ok {
        return None;
    }
    let v = std::fs::read(&salida).ok();
    let _ = std::fs::remove_file(&salida);
    v
}

/// Unidades de acceso H.264 (Annex-B): una por NAL de imagen (1 o 5, un corte por imagen), con
/// los NAL sin imagen (SEI, SPS, PPS) que vienen antes.
fn unidades(flujo: &[u8]) -> Vec<Vec<u8>> {
    let mut inicios = Vec::new();
    let mut i = 0;
    while i + 3 < flujo.len() {
        if flujo[i] == 0 && flujo[i + 1] == 0 && flujo[i + 2] == 1 {
            let ini = if i > 0 && flujo[i - 1] == 0 { i - 1 } else { i };
            inicios.push((ini, flujo[i + 3] & 0x1f));
            i += 3;
        } else {
            i += 1;
        }
    }
    let mut au = Vec::new();
    let mut actual: Vec<u8> = Vec::new();
    for (k, &(ini, tipo)) in inicios.iter().enumerate() {
        let fin = inicios.get(k + 1).map_or(flujo.len(), |n| n.0);
        actual.extend_from_slice(&flujo[ini..fin]);
        if matches!(tipo, 1 | 5) {
            au.push(std::mem::take(&mut actual));
        }
    }
    au
}

#[test]
#[ignore = "necesita CHIAKI_FFMPEG_DIR con ffmpeg y las DLL de FFmpeg"]
fn marca_el_cuadro_danado_y_los_cuadros_clave() {
    let Some(flujo) = h264() else {
        eprintln!("no se pudo generar el H.264 de prueba");
        return;
    };
    let mut au = unidades(&flujo);
    assert_eq!(au.len(), 60, "unidades de acceso");
    // El cuadro 40 (un P) sin su segunda mitad, como si faltaran sus últimos paquetes.
    let mitad = au[DANADO].len() / 2;
    au[DANADO].truncate(mitad);
    let mut dec = Decoder::new(Codec::H264, HwBackend::None, 60).expect("decodificador");
    let mut cuadros = Vec::new();
    for (n, a) in au.iter().enumerate() {
        if let Ok(Some(f)) = dec.decode_packet(a) {
            cuadros.push((n, f.key, f.damaged));
        }
    }
    eprintln!("{} cuadros decodificados", cuadros.len());
    let claves: Vec<usize> = cuadros.iter().filter(|c| c.1).map(|c| c.0).collect();
    assert_eq!(claves, [0, 30], "cuadros clave");
    let danados: Vec<usize> = cuadros.iter().filter(|c| c.2).map(|c| c.0).collect();
    eprintln!("dañados: {danados:?}");
    assert_eq!(danados.first(), Some(&DANADO), "el primer cuadro dañado");
    assert!(
        cuadros.iter().all(|c| c.0 >= DANADO || !c.2),
        "nada dañado antes del cuadro {DANADO}"
    );
}
