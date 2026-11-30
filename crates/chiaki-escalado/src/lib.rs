// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
// Extra: crate nuevo de Axolot.
//! Superresolución temporal para el visor de capturadora con **AMD FSR** sobre video, que no trae
//! vectores de movimiento. El visor usa solo FSR 4 (RDNA 4); FSR 3.1 queda para comparar
//! (`Preferencia`):
//!
//! 1. El visor convierte el cuadro a RGB directamente en una textura compartida D3D11/D3D12
//!    (`puente`).
//! 2. `flujo` calcula el **flujo óptico** entre ese cuadro y el anterior en D3D11 (búsqueda por
//!    bloques jerárquica, Lucas–Kanade para los decimales y elección por píxel; código propio) y
//!    lo deja como vectores de movimiento en otra textura compartida.
//! 3. FSR (de la DLL del driver AMD, `ffx`) escala en D3D12 con esos vectores, profundidad en
//!    cero, sin jitter y `reset` en los cortes de escena ([`corte`]).
//! 4. El visor dibuja la salida (otra textura compartida) 1:1.
//!
//! Ver `docs/ESCALADO.md`: licencias, medidas y lo que falta.

pub mod corte;
#[cfg(windows)]
pub mod escalador;
#[cfg(windows)]
pub mod ffx;
#[cfg(windows)]
pub mod flujo;
#[cfg(windows)]
pub mod fsr;
#[cfg(windows)]
pub mod prueba;
#[cfg(windows)]
pub mod puente;

#[cfg(windows)]
pub use escalador::{Escalador, Tiempos};
#[cfg(windows)]
pub use fsr::Preferencia;

#[cfg(all(test, windows))]
mod pruebas_gpu {
    use windows::core::Interface;

    use crate::{Escalador, Preferencia, prueba};

    /// Qué versiones de FSR da el driver en esta PC.
    /// `cargo test -p chiaki-escalado versiones_del_driver -- --ignored --nocapture`
    #[test]
    #[ignore = "necesita una GPU AMD con su driver"]
    fn versiones_del_driver() {
        let p = crate::puente::Puente::nuevo(&prueba::d3d11().unwrap()).expect("D3D12");
        let b = crate::ffx::Biblioteca::del_driver().expect("amd_fidelityfx_dx12.dll");
        // SAFETY: dispositivo vivo.
        let v = unsafe { b.versiones(p.disp12.as_raw()) };
        for x in &v {
            println!("{:#x} {:?} driver={}", x.id, x.nombre, x.del_driver());
        }
        assert!(!v.is_empty());
    }

    /// Un paneo de (6, −3) píxeles por cuadro: el flujo da (−6, +3) en casi toda la imagen y
    /// (0, 0) en el HUD; FSR saca una imagen 2× con el mismo brillo medio que la entrada.
    /// `cargo test -p chiaki-escalado flujo_y_fsr_en_la_gpu -- --ignored --nocapture`
    #[test]
    #[ignore = "necesita una GPU AMD con su driver"]
    fn flujo_y_fsr_en_la_gpu() {
        for pref in [Preferencia::Auto, Preferencia::Fsr3] {
            let (w, h) = (640u32, 360u32);
            let mut e = Escalador::nuevo(&prueba::d3d11().unwrap(), pref).expect("FSR");
            e.preparar((w, h), (w * 2, h * 2)).expect("preparar");
            println!("FSR {}", e.version().unwrap_or("?"));
            for i in 0..4 {
                let f = prueba::patron(w, h, 6.0 * i as f32, -3.0 * i as f32, 1);
                prueba::subir(&e, &f, w);
                e.procesar(i == 0, 16.7).expect("procesar");
            }
            let (d, c) = (e.dispositivo11().clone(), e.contexto11().clone());
            let (v, _, _) = prueba::leer(&d, &c, e.textura_vectores().unwrap(), 4).unwrap();
            let en = |x: u32, y: u32| {
                let i = ((y * w + x) * 4) as usize;
                (
                    prueba::f16(u16::from_le_bytes([v[i], v[i + 1]])),
                    prueba::f16(u16::from_le_bytes([v[i + 2], v[i + 3]])),
                )
            };
            // Lejos de los bordes (que entran y salen de la imagen) y del HUD.
            let (mut bien, mut total) = (0, 0);
            for y in (h / 4..h * 3 / 4).step_by(7) {
                for x in (w / 4..w * 3 / 4).step_by(7) {
                    let (vx, vy) = en(x, y);
                    total += 1;
                    if (vx + 6.0).abs() < 0.6 && (vy - 3.0).abs() < 0.6 {
                        bien += 1;
                    }
                }
            }
            println!(
                "vectores bien: {bien}/{total}; centro {:?}; HUD {:?}",
                en(w / 2, h / 2),
                en(10, 10)
            );
            assert!(bien * 10 >= total * 9, "{bien}/{total}");
            let (hx, hy) = en(10, 10);
            assert!(hx.abs() < 0.6 && hy.abs() < 0.6, "HUD: {hx}, {hy}");
            let (s, sw, sh) = prueba::leer(&d, &c, e.textura_salida().unwrap(), 4).unwrap();
            assert_eq!((sw, sh), (w * 2, h * 2));
            let media = |px: &[u8], n: u32| {
                px.iter().step_by(4).map(|&r| f64::from(r)).sum::<f64>() / f64::from(n)
            };
            let entrada = prueba::patron(w, h, 18.0, -9.0, 1);
            let (ms, me) = (media(&s, sw * sh), media(&entrada, w * h));
            println!("rojo medio: salida {ms:.1}, entrada {me:.1}");
            assert!((ms - me).abs() < 12.0);
        }
    }
}
