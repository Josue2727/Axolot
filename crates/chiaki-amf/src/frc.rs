// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! FRC: interpolación de cuadros de AMF (genera el cuadro intermedio entre dos cuadros).

use core::ffi::c_void;
use core::ptr;
use std::sync::Arc;

use crate::error::comprobar;
use crate::{sys, Amf, Contexto, Error, Formato, Objeto, Textura};

/// Duración nominal que se pone a cada cuadro enviado (1/60 s en unidades de 100 ns). FRC solo
/// la usa para sellar la salida; la interpolación siempre es al punto medio.
const DURACION_CUADRO: i64 = 10_000_000 / 60;

/// Salidas que se descartan tras crear el componente: con el runtime 1.5.3 las dos primeras son
/// copias del primer cuadro (todavía no hay vectores de movimiento).
const DESCARTE_INICIAL: u32 = 2;

/// Salidas que se descartan tras [`Frc::reiniciar`]: `Flush` no borra el cuadro anterior, así que
/// la primera salida tras el corte funde el cuadro de antes con el de después.
const DESCARTE_TRAS_REINICIO: u32 = 1;

/// Perfil de búsqueda de movimiento recomendado por AMD para la resolución: `HIGH` hasta 1440p,
/// `SUPER` desde 1440p.
pub(crate) const fn perfil_para(alto: u32) -> i64 {
    if alto >= 1440 {
        sys::FRC_PROFILE_SUPER
    } else {
        sys::FRC_PROFILE_HIGH
    }
}

/// Interpolador de cuadros (FRC) sobre D3D11.
///
/// Configuración fija: motor DX11, modo `FRC_ONLY_INTERPOLATED` (solo devuelve los cuadros
/// generados; la app presenta los reales por su cuenta), sin cuadro futuro
/// (`FRCUseFutureFrame = false`: el intermedio entre A y B sale en cuanto llega B, sin un cuadro
/// extra de retardo), búsqueda de movimiento a resolución completa, sin indicador en pantalla y
/// sin mezcla de respaldo.
///
/// # Protocolo (medido con el runtime 1.5.3 en RDNA4)
/// - Cada [`Frc::enviar`] produce exactamente una salida, disponible en el `QueryOutput`
///   inmediato (no hay que esperar ni sondear). La GPU la calcula de forma asíncrona en el
///   contexto inmediato, ordenada con lo que la app encole después.
/// - El intermedio entre el cuadro N-1 y el N sale al enviar N: la latencia añadida es solo el
///   tiempo de GPU del propio FRC.
/// - Tras crear el interpolador hacen falta **tres** cuadros para el primer intermedio (AMF
///   devuelve copias del primer cuadro para los dos primeros; este tipo las descarta y
///   [`Frc::intermedio`] da `None`). Tras [`Frc::reiniciar`] basta con dos.
/// - Interpola de verdad movimientos moderados; con saltos muy grandes entre cuadros (en las
///   pruebas, 100 px o más a 1080p) el resultado se parece más a una mezcla de los dos cuadros.
pub struct Frc {
    componente: Objeto,
    contexto: Arc<Contexto>,
    formato: Formato,
    tamano: (u32, u32),
    pts: i64,
    /// Salidas que aún hay que descartar (copias o cruces de un corte).
    descartar: u32,
    /// Salida recogida en un `enviar` con la cola llena, a la espera de `intermedio`.
    pendiente: Option<Textura>,
}

// SAFETY: ver `Objeto`; todos los métodos que tocan el componente exigen `&mut self`.
unsafe impl Send for Frc {}

impl Frc {
    /// Crea el interpolador para cuadros de `tamano` (ancho, alto) en `formato`.
    ///
    /// La primera vez que un ejecutable lo crea, el driver compila los shaders de FRC y la
    /// llamada puede tardar varios segundos (unos 7 s medidos en una RX 9060 XT); después sale de
    /// la caché del driver (unos 35 ms). Conviene crearlo fuera del hilo de render o al arrancar.
    pub fn nuevo(amf: &Amf, formato: Formato, tamano: (u32, u32)) -> Result<Frc, Error> {
        let (w, h) = tamano;
        if w == 0 || h == 0 || w > 16384 || h > 16384 {
            return Err(Error::Parametro("tamaño de cuadro"));
        }
        let contexto = Arc::clone(amf.contexto());
        let componente = contexto.componente(sys::AMF_FRC)?;
        componente.poner(
            sys::AMF_FRC_ENGINE_TYPE,
            sys::Variante::entero(sys::FRC_ENGINE_DX11),
        )?;
        componente.poner(
            sys::AMF_FRC_MODE,
            sys::Variante::entero(sys::FRC_ONLY_INTERPOLATED),
        )?;
        componente.poner(sys::AMF_FRC_ENABLE_FALLBACK, sys::Variante::booleano(false))?;
        componente.poner(sys::AMF_FRC_INDICATOR, sys::Variante::booleano(false))?;
        componente.poner(sys::AMF_FRC_PROFILE, sys::Variante::entero(perfil_para(h)))?;
        componente.poner(
            sys::AMF_FRC_MV_SEARCH_MODE,
            sys::Variante::entero(sys::FRC_MV_SEARCH_NATIVE),
        )?;
        componente.poner(
            sys::AMF_FRC_USE_FUTURE_FRAME,
            sys::Variante::booleano(false),
        )?;
        // SAFETY: componente válido.
        let r = unsafe {
            (componente.tabla::<sys::ComponenteVtbl>().init)(
                componente.raw(),
                formato.superficie_amf(),
                w as i32,
                h as i32,
            )
        };
        comprobar("Init", r)?;
        Ok(Frc {
            componente,
            contexto,
            formato,
            tamano,
            pts: 0,
            descartar: DESCARTE_INICIAL,
            pendiente: None,
        })
    }

    fn tabla(&self) -> &sys::ComponenteVtbl {
        // SAFETY: es un AMFComponent.
        unsafe { self.componente.tabla::<sys::ComponenteVtbl>() }
    }

    /// Envía un cuadro real (`ID3D11Texture2D` del mismo dispositivo, con el formato y tamaño de
    /// [`Frc::nuevo`] y `D3D11_BIND_SHADER_RESOURCE`).
    ///
    /// Si la cola de AMF está llena (`AMF_INPUT_FULL`, p. ej. porque no se llamó a
    /// [`Frc::intermedio`]), se recoge la salida pendiente (queda la más nueva para el próximo
    /// `intermedio`) y se reintenta. `AMF_NEED_MORE_INPUT` cuenta como cuadro aceptado.
    ///
    /// # Safety
    /// `textura` debe ser nulo o un objeto COM válido, y nadie más puede estar usando el contexto
    /// inmediato del dispositivo durante la llamada.
    pub unsafe fn enviar(&mut self, textura: *mut c_void) -> Result<(), Error> {
        // SAFETY: lo garantiza quien llama.
        let superficie = unsafe {
            self.contexto
                .superficie_de(textura, self.formato, self.tamano)?
        };
        // SAFETY: es un AMFSurface (hereda AMFData).
        unsafe {
            let datos = &superficie.tabla::<sys::SuperficieVtbl>().datos;
            (datos.set_pts)(superficie.raw(), self.pts);
            (datos.set_duration)(superficie.raw(), DURACION_CUADRO);
        }
        self.pts += DURACION_CUADRO;

        for _ in 0..4 {
            // SAFETY: componente inicializado; la superficie es un AMFData válido.
            let r = unsafe { (self.tabla().submit_input)(self.componente.raw(), superficie.raw()) };
            match r {
                sys::AMF_OK | sys::AMF_NEED_MORE_INPUT => return Ok(()),
                sys::AMF_INPUT_FULL => {
                    if let Some(t) = self.recoger()? {
                        self.pendiente = Some(t);
                    }
                }
                otro => return Err(Error::amf("SubmitInput", otro)),
            }
        }
        Err(Error::amf("SubmitInput", sys::AMF_INPUT_FULL))
    }

    /// Cuadro intermedio entre los dos últimos cuadros enviados, o `None` si todavía no hay (ver
    /// el protocolo en [`Frc`]). Si se enviaron varios cuadros sin pedir intermedios, devuelve el
    /// más reciente y descarta los viejos.
    pub fn intermedio(&mut self) -> Result<Option<Textura>, Error> {
        let nuevo = self.recoger()?;
        Ok(nuevo.or_else(|| self.pendiente.take()))
    }

    /// Descarta el historial (llamar en un corte de escena, salto de vídeo o pérdida de cuadros):
    /// el siguiente cuadro enviado no se interpolará con el anterior; el intermedio vuelve con el
    /// segundo cuadro tras el corte.
    pub fn reiniciar(&mut self) {
        // Lo que quedara en cola es de antes del corte.
        let _ = self.recoger();
        self.pendiente = None;
        // SAFETY: componente inicializado.
        unsafe { (self.tabla().flush)(self.componente.raw()) };
        self.descartar = self.descartar.max(DESCARTE_TRAS_REINICIO);
    }

    /// Saca todas las salidas disponibles y devuelve la última válida.
    fn recoger(&mut self) -> Result<Option<Textura>, Error> {
        let mut ultima = None;
        loop {
            let mut dato = ptr::null_mut();
            // SAFETY: componente inicializado; puntero de salida válido.
            let r = unsafe { (self.tabla().query_output)(self.componente.raw(), &mut dato) };
            let dato = Objeto::tomar(dato);
            match (r, dato) {
                // REPEAT sin dato = "nada más por ahora" (es lo que devuelve tras cada salida).
                (sys::AMF_OK | sys::AMF_REPEAT, Some(d)) => {
                    if self.descartar > 0 {
                        self.descartar -= 1;
                    } else {
                        ultima = Some(Textura::desde_salida(d, &self.contexto)?);
                    }
                    if r == sys::AMF_REPEAT {
                        break;
                    }
                }
                (sys::AMF_OK | sys::AMF_REPEAT | sys::AMF_NEED_MORE_INPUT | sys::AMF_EOF, _) => {
                    break
                }
                (otro, _) => return Err(Error::amf("QueryOutput", otro)),
            }
        }
        if ultima.is_some() {
            self.pendiente = None;
        }
        Ok(ultima)
    }
}

impl Drop for Frc {
    fn drop(&mut self) {
        self.pendiente = None;
        // SAFETY: componente válido; el contexto sigue vivo (lo tenemos en `self.contexto`).
        unsafe { (self.tabla().terminate)(self.componente.raw()) };
    }
}

impl std::fmt::Debug for Frc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Frc")
            .field("formato", &self.formato)
            .field("tamano", &self.tamano)
            .finish()
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn perfil_segun_resolucion() {
        assert_eq!(perfil_para(720), sys::FRC_PROFILE_HIGH);
        assert_eq!(perfil_para(1080), sys::FRC_PROFILE_HIGH);
        assert_eq!(perfil_para(1439), sys::FRC_PROFILE_HIGH);
        assert_eq!(perfil_para(1440), sys::FRC_PROFILE_SUPER);
        assert_eq!(perfil_para(2160), sys::FRC_PROFILE_SUPER);
    }
}
