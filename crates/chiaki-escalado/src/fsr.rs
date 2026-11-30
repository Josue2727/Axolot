// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
// Extra: módulo nuevo de Axolot.
//! Un contexto de FSR (escalado) sobre D3D12: elige la versión, crea el contexto y graba el
//! despacho de cada cuadro.
//!
//! Versión: cada versión 3.x o más nueva, de la más nueva a la más vieja, hasta que una arranque
//! (con un driver AMD reciente en RDNA4: «4.1.2 *», FSR 4 del driver, y si no, «3.1.3», FSR 3.1
//! de la DLL). Las 2.x no se usan: sin máscara reactiva dejan estelas.

use core::ffi::c_void;

use windows::Win32::Graphics::Direct3D12::{ID3D12Device, ID3D12GraphicsCommandList, ID3D12Resource};
use windows::core::Interface;

use crate::ffx::{self, Biblioteca, Cabecera, Version};

/// Qué versión de FSR usar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Preferencia {
    /// La más nueva que haya (FSR 4 si el driver lo da), y si falla, las demás.
    #[default]
    Auto,
    /// Solo FSR 3.x (para comparar o si FSR 4 da problemas).
    Fsr3,
    /// Solo FSR 4 o más nuevo (el de IA del driver, RDNA 4). Lo que usa el visor: sin el jitter
    /// de cámara de un juego (una capturadora no lo da), FSR 3.1 no supera al bilineal (medido
    /// con `examples/medir_escalado.rs`; ver `docs/ESCALADO.md`).
    Fsr4,
}

/// Versiones a probar, en orden: 3.x o más nuevas, de la más nueva a la más vieja (`Fsr3`: solo
/// las 3.x; `Fsr4`: solo las 4 o más nuevas).
pub fn orden(versiones: &[Version], preferencia: Preferencia) -> Vec<Version> {
    let mut v: Vec<Version> = versiones
        .iter()
        .filter(|v| match preferencia {
            Preferencia::Auto => v.numero().0 >= 3,
            Preferencia::Fsr3 => v.numero().0 == 3,
            Preferencia::Fsr4 => v.numero().0 >= 4,
        })
        .cloned()
        .collect();
    v.sort_by(|a, b| b.numero().cmp(&a.numero()).then(b.del_driver().cmp(&a.del_driver())));
    v
}

/// Recursos de un cuadro (todos del mismo dispositivo D3D12).
pub struct Entradas<'a> {
    pub color: &'a ID3D12Resource,
    pub vectores: &'a ID3D12Resource,
    pub profundidad: &'a ID3D12Resource,
    pub salida: &'a ID3D12Resource,
}

pub struct Fsr {
    lib: &'static Biblioteca,
    contexto: *mut c_void,
    /// Nombre de la versión en uso («4.1.2 *», «3.1.3»…).
    pub version: String,
    pub entrada: (u32, u32),
    pub salida: (u32, u32),
    /// Memoria de la GPU que dice usar (bytes), si lo dice.
    pub memoria: Option<u64>,
}

// SAFETY: el contexto de FSR se usa desde un solo hilo a la vez (`&mut self`).
unsafe impl Send for Fsr {}

const BANDERAS: u32 = ffx::CREAR_PROFUNDIDAD_INVERTIDA
    | ffx::CREAR_PROFUNDIDAD_INFINITA
    | ffx::CREAR_AUTO_EXPOSICION
    | ffx::CREAR_COLOR_NO_LINEAL;

impl Fsr {
    /// Contexto de `entrada` a `salida` píxeles en `disp`.
    pub fn nuevo(
        lib: &'static Biblioteca,
        disp: &ID3D12Device,
        entrada: (u32, u32),
        salida: (u32, u32),
        preferencia: Preferencia,
    ) -> Result<Fsr, String> {
        // SAFETY: dispositivo vivo.
        let versiones = unsafe { lib.versiones(disp.as_raw()) };
        if versiones.is_empty() {
            return Err("no FSR versions for this GPU".into());
        }
        tracing::info!(
            "upscale: FSR versions: {}",
            versiones
                .iter()
                .map(|v| v.nombre.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
        // Siempre con la versión pedida explícitamente (la más nueva primero): así se sabe cuál
        // corre (sin pedirla, el proveedor del driver no dice su nombre) y, si una falla, se
        // prueba la siguiente.
        let mut ultimo = String::from("no FSR 3+ version");
        for v in orden(&versiones, preferencia) {
            match Fsr::crear(lib, disp, entrada, salida, &v) {
                Ok(f) => return Ok(f),
                Err(e) => {
                    tracing::warn!("upscale: FSR {}: {e}", v.nombre);
                    ultimo = e;
                }
            }
        }
        Err(ultimo)
    }

    fn crear(
        lib: &'static Biblioteca,
        disp: &ID3D12Device,
        entrada: (u32, u32),
        salida: (u32, u32),
        version: &Version,
    ) -> Result<Fsr, String> {
        // Cadena: escalado → backend → versión de la API → versión pedida. Se arma de atrás
        // hacia adelante: cada eslabón está completo antes de que otro apunte a él.
        let mut forzar = ffx::ForzarVersion {
            cabecera: Cabecera::de(ffx::TIPO_FORZAR_VERSION),
            id: version.id,
        };
        let mut api = ffx::VersionApiEscalado {
            cabecera: Cabecera {
                tipo: ffx::TIPO_VERSION_API_ESCALADO,
                siguiente: &raw mut forzar.cabecera,
            },
            version: ffx::VERSION_API_ESCALADO,
        };
        let mut backend = ffx::BackendDx12 {
            cabecera: Cabecera {
                tipo: ffx::TIPO_BACKEND_DX12,
                siguiente: &raw mut api.cabecera,
            },
            dispositivo: disp.as_raw(),
        };
        let mut desc = ffx::CrearEscalado {
            cabecera: Cabecera {
                tipo: ffx::TIPO_CREAR_ESCALADO,
                siguiente: &raw mut backend.cabecera,
            },
            banderas: BANDERAS,
            max_render: ffx::Dimensiones {
                ancho: entrada.0,
                alto: entrada.1,
            },
            max_salida: ffx::Dimensiones {
                ancho: salida.0,
                alto: salida.1,
            },
            mensaje: Some(ffx::registrar_mensaje),
        };
        let mut contexto: *mut c_void = core::ptr::null_mut();
        // SAFETY: cadena de descriptores que viven durante la llamada.
        let r = unsafe { lib.crear(&mut contexto, &raw mut desc.cabecera) };
        if r != ffx::OK || contexto.is_null() {
            return Err(format!("ffxCreateContext: {} ({r})", ffx::nombre_codigo(r)));
        }
        let mut f = Fsr {
            lib,
            contexto,
            version: version.nombre.clone(),
            entrada,
            salida,
            memoria: None,
        };
        let mut q = ffx::ConsultaProveedor {
            cabecera: Cabecera::de(ffx::TIPO_CONSULTA_PROVEEDOR),
            id: 0,
            nombre: core::ptr::null(),
        };
        // SAFETY: contexto recién creado; la salida es un puntero propio.
        if unsafe { lib.consultar(&mut f.contexto, &mut q.cabecera) } == ffx::OK {
            // SAFETY: nombre que acaba de dar la consulta (cadena de la DLL).
            let n = unsafe { ffx::texto(q.nombre) };
            if !n.is_empty() {
                f.version = n;
            }
        }
        let mut m = ffx::MemoriaEfecto::default();
        let mut qm = ffx::ConsultaMemoria {
            cabecera: Cabecera::de(ffx::TIPO_CONSULTA_MEMORIA),
            memoria: &mut m,
        };
        // SAFETY: como arriba.
        if unsafe { lib.consultar(&mut f.contexto, &mut qm.cabecera) } == ffx::OK && m.total > 0 {
            f.memoria = Some(m.total);
        }
        tracing::info!(
            "upscale: FSR {} {}×{} → {}×{} ({} MB)",
            f.version,
            entrada.0,
            entrada.1,
            salida.0,
            salida.1,
            f.memoria.map_or(0, |b| b / (1024 * 1024))
        );
        Ok(f)
    }

    /// ¿Es FSR 4 o más nuevo?
    pub fn es_ml(&self) -> bool {
        ffx::numero_de(&self.version).0 >= 4
    }

    /// Graba el escalado del cuadro en `lista`. Los recursos tienen que estar en
    /// `NON_PIXEL_SHADER_RESOURCE` (entradas) y `UNORDERED_ACCESS` (salida).
    pub fn grabar(
        &mut self,
        lista: &ID3D12GraphicsCommandList,
        e: &Entradas,
        reiniciar: bool,
        delta_ms: f32,
    ) -> Result<(), String> {
        let recurso = |r: &ID3D12Resource, (w, h): (u32, u32), formato: u32, salida: bool| {
            ffx::Recurso {
                recurso: r.as_raw(),
                descripcion: ffx::DescripcionRecurso {
                    tipo: ffx::TIPO_TEXTURA_2D,
                    formato,
                    ancho: w,
                    alto: h,
                    profundidad: 1,
                    mips: 1,
                    banderas: 0,
                    uso: if salida {
                        ffx::USO_UAV
                    } else {
                        ffx::USO_SOLO_LECTURA
                    },
                },
                estado: if salida {
                    ffx::ESTADO_UAV
                } else {
                    ffx::ESTADO_LECTURA_COMPUTO
                },
            }
        };
        let desc = ffx::DespachoEscalado {
            cabecera: Cabecera::de(ffx::TIPO_DESPACHO_ESCALADO),
            lista: lista.as_raw(),
            color: recurso(e.color, self.entrada, ffx::FORMATO_R8G8B8A8_UNORM, false),
            profundidad: recurso(e.profundidad, self.entrada, ffx::FORMATO_R32_FLOAT, false),
            vectores: recurso(e.vectores, self.entrada, ffx::FORMATO_R16G16_FLOAT, false),
            exposicion: ffx::Recurso::default(),
            reactiva: ffx::Recurso::default(),
            transparencia: ffx::Recurso::default(),
            salida: recurso(e.salida, self.salida, ffx::FORMATO_R8G8B8A8_UNORM, true),
            jitter: ffx::Coordenadas::default(),
            // Vectores ya en píxeles.
            escala_vectores: ffx::Coordenadas { x: 1.0, y: 1.0 },
            tam_render: ffx::Dimensiones {
                ancho: self.entrada.0,
                alto: self.entrada.1,
            },
            tam_salida: ffx::Dimensiones {
                ancho: self.salida.0,
                alto: self.salida.1,
            },
            // La nitidez la pone el visor (AMD CAS, F5) al dibujar.
            afilar: false,
            nitidez: 0.0,
            delta_ms: delta_ms.clamp(1.0, 100.0),
            pre_exposicion: 1.0,
            reiniciar,
            // Sin cámara: profundidad en cero (infinita, invertida).
            cerca: f32::MAX,
            lejos: 0.1,
            fov_vertical: 1.0,
            metros_por_unidad: 1.0,
            banderas: ffx::DESPACHO_COLOR_SRGB,
        };
        // SAFETY: contexto propio; recursos vivos en los estados declarados; la lista está
        // abierta para grabar.
        let r = unsafe { self.lib.despachar(&mut self.contexto, &desc.cabecera) };
        if r != ffx::OK {
            return Err(format!("ffxDispatch: {} ({r})", ffx::nombre_codigo(r)));
        }
        Ok(())
    }
}

impl Drop for Fsr {
    /// Quien lo suelta tiene que haber esperado a que la GPU termine sus despachos.
    fn drop(&mut self) {
        // SAFETY: contexto propio, se destruye una vez.
        let r = unsafe { self.lib.destruir(&mut self.contexto) };
        if r != ffx::OK {
            tracing::warn!("upscale: ffxDestroyContext: {}", ffx::nombre_codigo(r));
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn v(id: u64, nombre: &str) -> Version {
        Version {
            id,
            nombre: nombre.into(),
        }
    }

    #[test]
    fn orden_de_las_versiones() {
        // Lo que dio el driver 26.11.2 en una RX 9060 XT.
        let lista = [
            v(0x8100_1002, "4.1.2 *"),
            v(0x00c0_1003, "3.1.3"),
            v(0x0080_3002, "2.3.2"),
        ];
        let o = orden(&lista, Preferencia::Auto);
        assert_eq!(
            o.iter().map(|v| v.nombre.as_str()).collect::<Vec<_>>(),
            ["4.1.2 *", "3.1.3"]
        );
        let o = orden(&lista, Preferencia::Fsr3);
        assert_eq!(
            o.iter().map(|v| v.nombre.as_str()).collect::<Vec<_>>(),
            ["3.1.3"]
        );
        let o = orden(&lista, Preferencia::Fsr4);
        assert_eq!(
            o.iter().map(|v| v.nombre.as_str()).collect::<Vec<_>>(),
            ["4.1.2 *"]
        );
        assert!(orden(&[v(1, "2.3.2")], Preferencia::Auto).is_empty());
        assert!(orden(&[v(2, "3.1.3")], Preferencia::Fsr4).is_empty());
    }
}
