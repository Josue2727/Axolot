// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! VideoSR: el componente HQScaler de AMF con el algoritmo VideoSR.

use core::ffi::c_void;
use core::ptr;
use std::sync::Arc;

use crate::error::comprobar;
use crate::{sys, Amf, Contexto, Error, Formato, Objeto, Textura};

/// Algoritmo VideoSR que quedó activo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlgoritmoSr {
    /// `AMF_HQ_SCALER_ALGORITHM_VIDEOSR1_0` (basado en FSR 1.0; admite NV12).
    VideoSr1_0,
    /// `AMF_HQ_SCALER_ALGORITHM_VIDEOSR1_1` (solo RGBA/BGRA en DX11/DX12; AMD lo marca como
    /// experimental).
    VideoSr1_1,
}

impl AlgoritmoSr {
    const fn valor(self) -> i64 {
        match self {
            AlgoritmoSr::VideoSr1_0 => sys::AMF_HQ_SCALER_ALGORITHM_VIDEOSR1_0,
            AlgoritmoSr::VideoSr1_1 => sys::AMF_HQ_SCALER_ALGORITHM_VIDEOSR1_1,
        }
    }
}

/// Algoritmos a probar, del preferido al de respaldo.
pub(crate) fn candidatos(formato: Formato) -> &'static [AlgoritmoSr] {
    match formato {
        Formato::Nv12 => &[AlgoritmoSr::VideoSr1_0],
        Formato::Bgra | Formato::Rgba => &[AlgoritmoSr::VideoSr1_1, AlgoritmoSr::VideoSr1_0],
    }
}

/// Reescalador VideoSR sobre D3D11.
///
/// Es síncrono del lado de la CPU: [`VideoSr::procesar`] hace `SubmitInput` + `QueryOutput` y la
/// salida llega en el primer `QueryOutput` (medido con el runtime 1.5.3). La GPU la calcula de
/// forma asíncrona en el contexto inmediato, ordenada con lo que la app encole después.
pub struct VideoSr {
    componente: Objeto,
    contexto: Arc<Contexto>,
    formato: Formato,
    entrada: (u32, u32),
    salida: (u32, u32),
    algoritmo: AlgoritmoSr,
}

// SAFETY: ver `Objeto`; `procesar` exige `&mut self`.
unsafe impl Send for VideoSr {}

fn dimension(v: u32, que: &'static str) -> Result<i32, Error> {
    if v == 0 || v > 16384 {
        return Err(Error::Parametro(que));
    }
    Ok(v as i32)
}

impl VideoSr {
    /// Crea el reescalador de `entrada` (ancho, alto) a `salida` (si la proporción cambia, estira;
    /// no añade bandas).
    ///
    /// `nitidez` es el `HQScalerSharpness` de AMF, de 0.0 a 2.0 (se recorta al rango; AMF usa 0.5
    /// por defecto). **Ojo: cuanto más bajo, más afilado**, como los "stops" de RCAS en FSR 1:
    /// medido en un borde, 0.0 da la pendiente máxima (con algo de halo) y 2.0 casi no afila.
    ///
    /// Elige VideoSR 1.1 y, si el runtime o el formato no lo admiten, VideoSR 1.0.
    pub fn nuevo(
        amf: &Amf,
        formato: Formato,
        entrada: (u32, u32),
        salida: (u32, u32),
        nitidez: f32,
    ) -> Result<VideoSr, Error> {
        let (wi, hi) = (
            dimension(entrada.0, "ancho de entrada")?,
            dimension(entrada.1, "alto de entrada")?,
        );
        let (wo, ho) = (
            dimension(salida.0, "ancho de salida")?,
            dimension(salida.1, "alto de salida")?,
        );
        if !nitidez.is_finite() {
            return Err(Error::Parametro("nitidez no es un número finito"));
        }
        let nitidez = nitidez.clamp(0.0, 2.0);

        let contexto = Arc::clone(amf.contexto());
        let mut ultimo = Error::amf("Init", sys::AMF_NOT_SUPPORTED);
        for &algoritmo in candidatos(formato) {
            // Un componente nuevo por intento: tras un Init fallido no se garantiza que acepte
            // otro algoritmo.
            let componente = contexto.componente(sys::AMF_HQ_SCALER)?;
            let configurado = (|| {
                componente.poner(
                    sys::AMF_HQ_SCALER_ENGINE_TYPE,
                    sys::Variante::entero(sys::AMF_MEMORY_DX11),
                )?;
                componente.poner(
                    sys::AMF_HQ_SCALER_ALGORITHM,
                    sys::Variante::entero(algoritmo.valor()),
                )?;
                componente.poner(
                    sys::AMF_HQ_SCALER_OUTPUT_SIZE,
                    sys::Variante::tamano(wo, ho),
                )?;
                componente.poner(
                    sys::AMF_HQ_SCALER_KEEP_ASPECT_RATIO,
                    sys::Variante::booleano(false),
                )?;
                componente.poner(sys::AMF_HQ_SCALER_FILL, sys::Variante::booleano(false))?;
                // La entrada ya viene codificada en sRGB (UNORM de 8 bits): sin reconversión. En
                // las pruebas con UNORM no cambió nada con true o false; se fija por si otro
                // runtime sí lo aplica.
                componente.poner(sys::AMF_HQ_SCALER_FROM_SRGB, sys::Variante::booleano(false))?;
                // HQScaler.h la documenta como Float, pero el runtime 1.5.3 rechaza
                // AMF_VARIANT_FLOAT con AMF_INVALID_ARG y acepta AMF_VARIANT_DOUBLE.
                componente.poner(
                    sys::AMF_HQ_SCALER_SHARPNESS,
                    sys::Variante::doble(f64::from(nitidez)),
                )?;
                // SAFETY: componente válido.
                let r = unsafe {
                    (componente.tabla::<sys::ComponenteVtbl>().init)(
                        componente.raw(),
                        formato.superficie_amf(),
                        wi,
                        hi,
                    )
                };
                comprobar("Init", r)
            })();
            match configurado {
                Ok(()) => {
                    // Si el runtime cambió el algoritmo por su cuenta, lo reflejamos.
                    let algoritmo = match componente
                        .leer(sys::AMF_HQ_SCALER_ALGORITHM)
                        .ok()
                        .and_then(|v| v.como_entero())
                    {
                        Some(sys::AMF_HQ_SCALER_ALGORITHM_VIDEOSR1_0) => AlgoritmoSr::VideoSr1_0,
                        _ => algoritmo,
                    };
                    return Ok(VideoSr {
                        componente,
                        contexto,
                        formato,
                        entrada,
                        salida,
                        algoritmo,
                    });
                }
                Err(e) => ultimo = e,
            }
        }
        Err(ultimo)
    }

    /// Algoritmo activo.
    pub fn algoritmo(&self) -> AlgoritmoSr {
        self.algoritmo
    }

    /// Tamaño de salida (ancho, alto).
    pub fn tamano_salida(&self) -> (u32, u32) {
        self.salida
    }

    /// Reescala `entrada` (un `ID3D11Texture2D` del mismo dispositivo, con el formato y el tamaño
    /// de entrada de [`VideoSr::nuevo`] y `D3D11_BIND_SHADER_RESOURCE`). Devuelve una textura
    /// del tamaño de salida, del grupo de superficies de AMF (se recicla al soltar la
    /// [`Textura`]).
    ///
    /// # Safety
    /// `entrada` debe ser nulo o un objeto COM válido, y nadie más puede estar usando el contexto
    /// inmediato del dispositivo durante la llamada.
    pub unsafe fn procesar(&mut self, entrada: *mut c_void) -> Result<Textura, Error> {
        // SAFETY: lo garantiza quien llama.
        let superficie = unsafe {
            self.contexto
                .superficie_de(entrada, self.formato, self.entrada)?
        };
        // SAFETY: es un AMFComponent.
        let enviar = unsafe { self.componente.tabla::<sys::ComponenteVtbl>() }.submit_input;
        // SAFETY: componente inicializado; la superficie es un AMFData válido.
        let mut r = unsafe { enviar(self.componente.raw(), superficie.raw()) };
        if r == sys::AMF_INPUT_FULL {
            // Queda una salida sin recoger (no debería con este uso): se descarta y se reintenta.
            let _ = self.sacar();
            // SAFETY: igual que arriba.
            r = unsafe { enviar(self.componente.raw(), superficie.raw()) };
        }
        comprobar("SubmitInput", r)?;
        drop(superficie);

        // HQScaler devuelve la salida en el mismo QueryOutput; por si el runtime la difiere,
        // se reintenta brevemente antes de rendirse.
        for intento in 0..200 {
            if let Some(t) = self.sacar()? {
                return Ok(t);
            }
            if intento >= 10 {
                std::thread::sleep(std::time::Duration::from_micros(500));
            } else {
                std::thread::yield_now();
            }
        }
        Err(Error::amf("QueryOutput", sys::AMF_REPEAT))
    }

    /// Un `QueryOutput`: `Some` si hubo superficie.
    fn sacar(&mut self) -> Result<Option<Textura>, Error> {
        let mut dato = ptr::null_mut();
        // SAFETY: componente inicializado; puntero de salida válido.
        let r = unsafe {
            (self.componente.tabla::<sys::ComponenteVtbl>().query_output)(
                self.componente.raw(),
                &mut dato,
            )
        };
        let dato = Objeto::tomar(dato);
        match r {
            sys::AMF_OK | sys::AMF_REPEAT => match dato {
                Some(d) => Textura::desde_salida(d, &self.contexto).map(Some),
                None => Ok(None),
            },
            sys::AMF_NEED_MORE_INPUT | sys::AMF_EOF => Ok(None),
            otro => Err(Error::amf("QueryOutput", otro)),
        }
    }
}

impl Drop for VideoSr {
    fn drop(&mut self) {
        // SAFETY: componente válido; el contexto sigue vivo (lo tenemos en `self.contexto`).
        unsafe {
            (self.componente.tabla::<sys::ComponenteVtbl>().terminate)(self.componente.raw())
        };
    }
}

impl std::fmt::Debug for VideoSr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VideoSr")
            .field("formato", &self.formato)
            .field("entrada", &self.entrada)
            .field("salida", &self.salida)
            .field("algoritmo", &self.algoritmo)
            .finish()
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn nv12_no_intenta_videosr_1_1() {
        assert_eq!(candidatos(Formato::Nv12), &[AlgoritmoSr::VideoSr1_0]);
        assert_eq!(
            candidatos(Formato::Bgra),
            &[AlgoritmoSr::VideoSr1_1, AlgoritmoSr::VideoSr1_0]
        );
        assert_eq!(candidatos(Formato::Rgba)[0], AlgoritmoSr::VideoSr1_1);
        assert_eq!(AlgoritmoSr::VideoSr1_1.valor(), 4);
        assert_eq!(AlgoritmoSr::VideoSr1_0.valor(), 2);
    }

    #[test]
    fn dimensiones_validas() {
        assert!(dimension(0, "x").is_err());
        assert!(dimension(16385, "x").is_err());
        assert_eq!(dimension(1920, "x"), Ok(1920));
    }
}
