// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
// Extra: módulo nuevo de Axolot.
//! Generación de cuadros con **AMD FSR Frame Generation 4** (con IA, RDNA 4) para el visor de
//! capturadora: el cuadro intermedio entre el anterior y el que acaba de llegar.
//!
//! - [`Generador`]: el contexto de FSR FG. Se despacha **a mano** en una textura propia
//!   (`FFX_FRAMEGENERATION_FLAG_NO_SWAPCHAIN_CONTEXT_NOTIFY`, sin la swapchain de FSR): el visor
//!   sigue presentando con su D3D11 y su ritmo, igual que con la fluidez AMD (AMF FRC).
//! - [`Interpolador`]: el camino de un cuadro, como [`crate::Escalador`]: el visor dibuja el RGB
//!   en una textura compartida, el flujo óptico propio da los vectores (profundidad en cero, sin
//!   jitter, `reset` en los cortes) y FSR FG deja la intermedia en otra textura compartida.
//!
//! El driver AMD no trae FSR FG 4 en su `amd_fidelityfx_dx12.dll` (solo la 1.1.2, sin IA): hace
//! falta la DLL firmada del SDK (`amd_fidelityfx_framegeneration_dx12.dll` con su
//! `amd_fidelityfx_loader_dx12.dll`), que Axolot **no reparte** (ver `docs/ESCALADO.md`).

use core::ffi::c_void;

use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM,
    DXGI_FORMAT_R16G16_FLOAT, DXGI_FORMAT_R32_FLOAT,
};
use windows::core::Interface;

use crate::ffx::{self, Biblioteca, Cabecera, Version};
use crate::flujo::Flujo;
use crate::marcas::{Marcas11, Marcas12};
use crate::puente::{Compartida, Puente, transicion};

/// Versiones de FSR FG con IA (4 o más) que da `lib` para `disp`, la más nueva primero.
pub fn versiones_ml(lib: &Biblioteca, disp: &ID3D12Device) -> Vec<Version> {
    // SAFETY: dispositivo vivo.
    let mut v: Vec<Version> = unsafe { lib.versiones_de(ffx::TIPO_CREAR_GENERACION, disp.as_raw()) }
        .into_iter()
        .filter(|v| v.numero().0 >= 4)
        .collect();
    v.sort_by_key(|v| std::cmp::Reverse(v.numero()));
    v
}

/// ¿El dispositivo tiene el modelo de shaders 6.6 que pide FSR FG 4 (Agility SDK 1.4.9 o el
/// runtime de D3D12 de Windows 11)?
pub fn modelo_66(disp: &ID3D12Device) -> bool {
    let mut sm = D3D12_FEATURE_DATA_SHADER_MODEL {
        HighestShaderModel: D3D_SHADER_MODEL_6_6,
    };
    // SAFETY: estructura del tamaño indicado.
    let r = unsafe {
        disp.CheckFeatureSupport(
            D3D12_FEATURE_SHADER_MODEL,
            (&raw mut sm).cast(),
            core::mem::size_of_val(&sm) as u32,
        )
    };
    r.is_ok() && sm.HighestShaderModel.0 >= D3D_SHADER_MODEL_6_6.0
}

/// El formato de FSR para los colores (`R8G8B8A8_UNORM` o `B8G8R8A8_UNORM`).
fn formato_ffx(f: DXGI_FORMAT) -> Option<u32> {
    match f {
        DXGI_FORMAT_R8G8B8A8_UNORM => Some(ffx::FORMATO_R8G8B8A8_UNORM),
        DXGI_FORMAT_B8G8R8A8_UNORM => Some(ffx::FORMATO_B8G8R8A8_UNORM),
        _ => None,
    }
}

/// Las texturas de un cuadro (D3D12).
pub struct EntradasGeneracion<'a> {
    /// El cuadro real que acaba de llegar (en el formato del contexto,
    /// `NON_PIXEL_SHADER_RESOURCE`).
    pub color: &'a ID3D12Resource,
    /// Vectores de movimiento en píxeles (`R16G16_FLOAT`, `NON_PIXEL_SHADER_RESOURCE`).
    pub vectores: &'a ID3D12Resource,
    /// Profundidad en cero (`R32_FLOAT`, `NON_PIXEL_SHADER_RESOURCE`).
    pub profundidad: &'a ID3D12Resource,
    /// Donde salen las intermedias, en orden (en el formato del contexto, `UNORDERED_ACCESS`).
    /// Extra: de 1 a 4 (`numGeneratedFrames` de FSR FG 4: ×2 a ×5).
    pub salidas: &'a [&'a ID3D12Resource],
}

/// Extra: intermedias por cuadro que acepta FSR FG 4 (`outputs[4]` de
/// `ffxDispatchDescFrameGeneration`).
pub const MAXIMO_GENERADAS: usize = 4;

/// Un contexto de FSR Frame Generation.
pub struct Generador {
    lib: &'static Biblioteca,
    contexto: *mut c_void,
    /// Versión en uso («4.0.2»).
    pub version: String,
    pub tam: (u32, u32),
    /// Formato de los colores (de entrada y de salida).
    pub formato: DXGI_FORMAT,
    /// Memoria de la GPU que dice usar (bytes), si lo dice.
    pub memoria: Option<u64>,
    /// Debe subir de a uno por cuadro (si no, FSR FG se reinicia).
    id: u64,
}

// SAFETY: el contexto se usa desde un solo hilo a la vez (`&mut self`).
unsafe impl Send for Generador {}

impl Generador {
    /// Contexto para cuadros de `tam` en `formato` (RGBA8 o BGRA8) en `disp`, con la versión
    /// con IA más nueva que dé `lib`.
    pub fn nuevo(
        lib: &'static Biblioteca,
        disp: &ID3D12Device,
        tam: (u32, u32),
        formato: DXGI_FORMAT,
    ) -> Result<Generador, String> {
        if !modelo_66(disp) {
            return Err("D3D12 without shader model 6.6".into());
        }
        if formato_ffx(formato).is_none() {
            return Err(format!("unsupported color format {}", formato.0));
        }
        let versiones = versiones_ml(lib, disp);
        let mut ultimo = String::from("no FSR Frame Generation 4 version");
        for v in versiones {
            match Generador::crear(lib, disp, tam, formato, &v) {
                Ok(g) => return Ok(g),
                Err(e) => {
                    tracing::warn!("framegen: FSR FG {}: {e}", v.nombre);
                    ultimo = e;
                }
            }
        }
        Err(ultimo)
    }

    fn crear(
        lib: &'static Biblioteca,
        disp: &ID3D12Device,
        tam: (u32, u32),
        formato: DXGI_FORMAT,
        version: &Version,
    ) -> Result<Generador, String> {
        // Cadena: generación → backend → versión de la API → versión pedida.
        let mut forzar = ffx::ForzarVersion {
            cabecera: Cabecera::de(ffx::TIPO_FORZAR_VERSION),
            id: version.id,
        };
        let mut api = ffx::VersionApi {
            cabecera: Cabecera {
                tipo: ffx::TIPO_VERSION_API_GENERACION,
                siguiente: &raw mut forzar.cabecera,
            },
            version: ffx::VERSION_API_GENERACION,
        };
        let mut backend = ffx::BackendDx12 {
            cabecera: Cabecera {
                tipo: ffx::TIPO_BACKEND_DX12,
                siguiente: &raw mut api.cabecera,
            },
            dispositivo: disp.as_raw(),
        };
        let dim = ffx::Dimensiones {
            ancho: tam.0,
            alto: tam.1,
        };
        let mut desc = ffx::CrearGeneracion {
            cabecera: Cabecera {
                tipo: ffx::TIPO_CREAR_GENERACION,
                siguiente: &raw mut backend.cabecera,
            },
            banderas: ffx::GENERACION_PROFUNDIDAD_INVERTIDA | ffx::GENERACION_PROFUNDIDAD_INFINITA,
            tam_pantalla: dim,
            max_render: dim,
            formato_buffer: formato_ffx(formato).unwrap_or(ffx::FORMATO_R8G8B8A8_UNORM),
        };
        let mut contexto: *mut c_void = core::ptr::null_mut();
        // SAFETY: cadena de descriptores que viven durante la llamada.
        let r = unsafe { lib.crear(&mut contexto, &raw mut desc.cabecera) };
        if r != ffx::OK || contexto.is_null() {
            return Err(format!("ffxCreateContext: {} ({r})", ffx::nombre_codigo(r)));
        }
        let mut g = Generador {
            lib,
            contexto,
            version: version.nombre.clone(),
            tam,
            formato,
            memoria: None,
            id: 0,
        };
        let mut m = ffx::MemoriaEfecto::default();
        let mut qm = ffx::ConsultaMemoriaGeneracion {
            cabecera: Cabecera::de(ffx::TIPO_CONSULTA_MEMORIA_GENERACION),
            memoria: &mut m,
        };
        // SAFETY: contexto recién creado; la salida es un puntero propio.
        if unsafe { lib.consultar(&mut g.contexto, &mut qm.cabecera) } == ffx::OK && m.total > 0 {
            g.memoria = Some(m.total);
        }
        tracing::info!(
            "framegen: FSR FG {} {}×{} ({} MB)",
            g.version,
            tam.0,
            tam.1,
            g.memoria.map_or(0, |b| b / (1024 * 1024))
        );
        Ok(g)
    }

    /// Graba en `lista` las intermedias entre el cuadro anterior y `e.color`: configura, prepara
    /// (vectores y profundidad) y genera a mano en `e.salidas`, sin swapchain. `reiniciar`: corte
    /// de escena (o primer cuadro): FSR FG olvida el anterior.
    pub fn grabar(
        &mut self,
        lista: &ID3D12GraphicsCommandList,
        e: &EntradasGeneracion,
        reiniciar: bool,
        delta_ms: f32,
    ) -> Result<(), String> {
        self.id += 1;
        let (w, h) = self.tam;
        let color = formato_ffx(self.formato).unwrap_or(ffx::FORMATO_R8G8B8A8_UNORM);
        let recurso = |r: &ID3D12Resource, formato: u32, salida: bool| ffx::Recurso {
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
        };
        let rect = ffx::Rectangulo {
            izquierda: 0,
            arriba: 0,
            ancho: w as i32,
            alto: h as i32,
        };
        let banderas = ffx::GENERACION_SIN_SWAPCHAIN;
        let config = ffx::ConfigurarGeneracion {
            cabecera: Cabecera::de(ffx::TIPO_CONFIGURAR_GENERACION),
            swapchain: core::ptr::null_mut(),
            al_presentar: None,
            al_presentar_usuario: core::ptr::null_mut(),
            al_generar: None,
            al_generar_usuario: core::ptr::null_mut(),
            habilitada: true,
            asincrona: false,
            sin_hud: ffx::Recurso::default(),
            banderas,
            solo_generados: false,
            rectangulo: rect,
            id_cuadro: self.id,
        };
        // SAFETY: contexto propio; descriptor que vive durante la llamada.
        let r = unsafe { self.lib.configurar(&mut self.contexto, &config.cabecera) };
        if r != ffx::OK {
            return Err(format!("ffxConfigure: {} ({r})", ffx::nombre_codigo(r)));
        }
        let preparar = ffx::PrepararGeneracion {
            cabecera: Cabecera::de(ffx::TIPO_PREPARAR_GENERACION),
            id_cuadro: self.id,
            banderas,
            lista: lista.as_raw(),
            tam_render: ffx::Dimensiones { ancho: w, alto: h },
            jitter: ffx::Coordenadas::default(),
            // Vectores ya en píxeles.
            escala_vectores: ffx::Coordenadas { x: 1.0, y: 1.0 },
            delta_ms: delta_ms.clamp(1.0, 100.0),
            reiniciar,
            // Sin cámara: todo «en el infinito» (profundidad en cero, invertida e infinita) y
            // una cámara quieta mirando hacia adelante.
            cerca: f32::MAX,
            lejos: 0.1,
            fov_vertical: 1.0,
            metros_por_unidad: 1.0,
            profundidad: recurso(e.profundidad, ffx::FORMATO_R32_FLOAT, false),
            vectores: recurso(e.vectores, ffx::FORMATO_R16G16_FLOAT, false),
            camara_posicion: [0.0, 0.0, 0.0],
            camara_arriba: [0.0, 1.0, 0.0],
            camara_derecha: [1.0, 0.0, 0.0],
            camara_adelante: [0.0, 0.0, 1.0],
        };
        // SAFETY: contexto propio; recursos vivos en los estados declarados; lista abierta.
        let r = unsafe { self.lib.despachar(&mut self.contexto, &preparar.cabecera) };
        if r != ffx::OK {
            return Err(format!("ffxDispatch (prepare): {} ({r})", ffx::nombre_codigo(r)));
        }
        let cuantos = e.salidas.len().clamp(1, MAXIMO_GENERADAS);
        let mut salidas = [ffx::Recurso::default(); 4];
        for (s, r) in salidas.iter_mut().zip(e.salidas) {
            *s = recurso(r, color, true);
        }
        let generar = ffx::DespachoGeneracion {
            cabecera: Cabecera::de(ffx::TIPO_DESPACHO_GENERACION),
            lista: lista.as_raw(),
            color: recurso(e.color, color, false),
            salidas,
            cuantos: cuantos as u32,
            reiniciar,
            transferencia: ffx::TRANSFERENCIA_SRGB,
            luminancia: [0.0, 1.0],
            rectangulo: rect,
            id_cuadro: self.id,
        };
        // SAFETY: como arriba.
        let r = unsafe { self.lib.despachar(&mut self.contexto, &generar.cabecera) };
        if r != ffx::OK {
            return Err(format!("ffxDispatch (generate): {} ({r})", ffx::nombre_codigo(r)));
        }
        Ok(())
    }
}

impl Drop for Generador {
    /// Quien lo suelta tiene que haber esperado a que la GPU termine sus despachos.
    fn drop(&mut self) {
        // SAFETY: contexto propio, se destruye una vez.
        let r = unsafe { self.lib.destruir(&mut self.contexto) };
        if r != ffx::OK {
            tracing::warn!("framegen: ffxDestroyContext: {}", ffx::nombre_codigo(r));
        }
    }
}

/// Recursos que dependen del tamaño.
struct Recursos {
    flujo: Flujo,
    generador: Generador,
    color: Compartida,
    color_rtv: ID3D11RenderTargetView,
    color_srv: ID3D11ShaderResourceView,
    vectores: Compartida,
    vectores_uav: ID3D11UnorderedAccessView,
    profundidad: Compartida,
    /// Extra: de 1 a [`MAXIMO_GENERADAS`] (se crean al pedirlas).
    salidas: Vec<(Compartida, ID3D11ShaderResourceView)>,
}

/// Tiempos de GPU del último cuadro (solo con [`Interpolador::medir`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TiemposGeneracion {
    /// Flujo óptico en D3D11 (ms).
    pub flujo: f64,
    /// FSR FG (preparar y generar) en D3D12 (ms).
    pub generar: f64,
}

/// FSR FG con flujo óptico para un visor D3D11.
pub struct Interpolador {
    /// Primero los recursos: se sueltan antes que el puente (que espera a la GPU al soltarse).
    rec: Option<Recursos>,
    puente: Puente,
    lib: &'static Biblioteca,
    marcas: Option<(Marcas11, Marcas12)>,
}

impl Interpolador {
    /// D3D12 en el adaptador de `disp11` y FSR FG de `lib` (el loader del SDK). Falla sin
    /// D3D12, sin el modelo de shaders 6.6 o si `lib` no da FSR FG 4 para esta GPU.
    pub fn nuevo(disp11: &ID3D11Device, lib: &'static Biblioteca) -> Result<Interpolador, String> {
        let puente = Puente::nuevo(disp11).map_err(|e| format!("D3D12: {e}"))?;
        if !modelo_66(&puente.disp12) {
            return Err("D3D12 without shader model 6.6".into());
        }
        if versiones_ml(lib, &puente.disp12).is_empty() {
            return Err("no FSR Frame Generation 4 for this GPU".into());
        }
        Ok(Interpolador {
            rec: None,
            puente,
            lib,
            marcas: None,
        })
    }

    /// Prepara (o rehace) todo para cuadros de `tam` en `formato` (`R8G8B8A8_UNORM` o
    /// `B8G8R8A8_UNORM`: el de la entrada y la salida). No hace nada si ya está así.
    pub fn preparar(&mut self, tam: (u32, u32), formato: DXGI_FORMAT) -> Result<(), String> {
        if self
            .rec
            .as_ref()
            .is_some_and(|r| r.generador.tam == tam && r.generador.formato == formato)
        {
            return Ok(());
        }
        if self.rec.is_some() {
            self.puente.esperar_todo().map_err(|e| e.to_string())?;
            self.rec = None;
        }
        self.rec = Some(self.crear(tam, formato)?);
        Ok(())
    }

    fn crear(&mut self, tam: (u32, u32), formato: DXGI_FORMAT) -> Result<Recursos, String> {
        let e = |q: &'static str| move |err: windows::core::Error| format!("{q}: {err}");
        let p = &self.puente;
        let (w, h) = tam;
        let color = p
            .textura(w, h, formato, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET)
            .map_err(|err| format!("shared color: {err}"))?;
        let vectores = p
            .textura(w, h, DXGI_FORMAT_R16G16_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS)
            .map_err(|err| format!("shared motion vectors: {err}"))?;
        let profundidad = p
            .textura(w, h, DXGI_FORMAT_R32_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS)
            .map_err(|err| format!("shared depth: {err}"))?;
        let salida = Self::salida(p, tam, formato)?;
        let d = &p.disp11;
        // SAFETY: vistas de texturas abiertas en este mismo dispositivo.
        let (color_rtv, color_srv, vectores_uav) = unsafe {
            let (mut rtv, mut srv, mut uav) = (None, None, None);
            d.CreateRenderTargetView(&color.d3d11, None, Some(&mut rtv))
                .map_err(e("color RTV"))?;
            d.CreateShaderResourceView(&color.d3d11, None, Some(&mut srv))
                .map_err(e("color SRV"))?;
            d.CreateUnorderedAccessView(&vectores.d3d11, None, Some(&mut uav))
                .map_err(e("vectors UAV"))?;
            let mut prof = None;
            d.CreateUnorderedAccessView(&profundidad.d3d11, None, Some(&mut prof))
                .map_err(e("depth UAV"))?;
            if let Some(prof) = prof {
                p.ctx11
                    .ClearUnorderedAccessViewFloat(&prof, &[0.0, 0.0, 0.0, 0.0]);
            }
            let falta = || "null view".to_string();
            (
                rtv.ok_or_else(falta)?,
                srv.ok_or_else(falta)?,
                uav.ok_or_else(falta)?,
            )
        };
        let flujo = Flujo::nuevo(d, w, h).map_err(e("optical flow"))?;
        let generador = Generador::nuevo(self.lib, &p.disp12, tam, formato)?;
        Ok(Recursos {
            flujo,
            generador,
            color,
            color_rtv,
            color_srv,
            vectores,
            vectores_uav,
            profundidad,
            salidas: vec![salida],
        })
    }

    /// Extra: una textura de salida compartida (D3D12 → D3D11) con su vista.
    fn salida(
        p: &Puente,
        (w, h): (u32, u32),
        formato: DXGI_FORMAT,
    ) -> Result<(Compartida, ID3D11ShaderResourceView), String> {
        let salida = p
            .textura(w, h, formato, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS)
            .map_err(|err| format!("shared output: {err}"))?;
        let mut out = None;
        // SAFETY: vista de una textura abierta en este mismo dispositivo.
        unsafe { p.disp11.CreateShaderResourceView(&salida.d3d11, None, Some(&mut out)) }
            .map_err(|err| format!("output SRV: {err}"))?;
        let out = out.ok_or_else(|| "null view".to_string())?;
        Ok((salida, out))
    }

    /// Dónde dibuja el visor el cuadro nuevo (RGB), si está preparado.
    pub fn rtv_entrada(&self) -> Option<&ID3D11RenderTargetView> {
        self.rec.as_ref().map(|r| &r.color_rtv)
    }

    /// La textura de entrada (D3D11), para copiar en ella en vez de dibujar.
    pub fn textura_entrada(&self) -> Option<&ID3D11Texture2D> {
        self.rec.as_ref().map(|r| &r.color.d3d11)
    }

    /// La intermedia del último cuadro (D3D11, en el formato preparado).
    pub fn textura_salida(&self) -> Option<&ID3D11Texture2D> {
        self.textura_salida_n(0)
    }

    /// Extra: la intermedia `i` (desde 0) del último cuadro, si se generó.
    pub fn textura_salida_n(&self, i: usize) -> Option<&ID3D11Texture2D> {
        self.rec.as_ref()?.salidas.get(i).map(|(s, _)| &s.d3d11)
    }

    pub fn dispositivo11(&self) -> &ID3D11Device {
        &self.puente.disp11
    }

    pub fn contexto11(&self) -> &ID3D11DeviceContext {
        &self.puente.ctx11
    }

    /// Versión de FSR FG en uso.
    pub fn version(&self) -> Option<&str> {
        self.rec.as_ref().map(|r| r.generador.version.as_str())
    }

    /// Tamaño preparado.
    pub fn tam(&self) -> Option<(u32, u32)> {
        self.rec.as_ref().map(|r| r.generador.tam)
    }

    /// Memoria de la GPU (bytes): la que dice FSR FG, el flujo y las texturas compartidas.
    pub fn memoria(&self) -> Option<(u64, u64, u64)> {
        let r = self.rec.as_ref()?;
        let tex = |c: &Compartida| u64::from(c.ancho) * u64::from(c.alto) * 4;
        let compartidas = tex(&r.color)
            + tex(&r.vectores)
            + tex(&r.profundidad)
            + r.salidas.iter().map(|(s, _)| tex(s)).sum::<u64>();
        Some((r.generador.memoria.unwrap_or(0), r.flujo.memoria(), compartidas))
    }

    /// La intermedia entre el cuadro anterior y el que el visor dibujó en
    /// [`Interpolador::rtv_entrada`]. `reiniciar`: corte de escena o primer cuadro (no hay
    /// intermedia que valga: quien llama no la muestra). Devuelve la vista para dibujarla.
    pub fn procesar(
        &mut self,
        reiniciar: bool,
        delta_ms: f32,
    ) -> Result<ID3D11ShaderResourceView, String> {
        let mut v = self.procesar_varias(reiniciar, delta_ms, 1)?;
        v.pop().ok_or_else(|| "no output".to_string())
    }

    /// Extra: como [`Interpolador::procesar`] con `cuantas` intermedias (de 1 a
    /// [`MAXIMO_GENERADAS`]) repartidas a partes iguales entre el cuadro anterior y el nuevo,
    /// en orden. Devuelve sus vistas (válidas hasta el próximo cuadro).
    pub fn procesar_varias(
        &mut self,
        reiniciar: bool,
        delta_ms: f32,
        cuantas: usize,
    ) -> Result<Vec<ID3D11ShaderResourceView>, String> {
        let cuantas = cuantas.clamp(1, MAXIMO_GENERADAS);
        let r = self.rec.as_mut().ok_or("not prepared")?;
        while r.salidas.len() < cuantas {
            let tam = r.generador.tam;
            let formato = r.generador.formato;
            r.salidas.push(Self::salida(&self.puente, tam, formato)?);
        }
        let salidas: Vec<&ID3D12Resource> =
            r.salidas[..cuantas].iter().map(|(s, _)| &s.d3d12).collect();
        let ctx = self.puente.ctx11.clone();
        if let Some((m11, _)) = &self.marcas {
            m11.empezar(&ctx);
        }
        r.flujo.calcular(&r.color_srv, &r.vectores_uav, reiniciar);
        if let Some((m11, _)) = &self.marcas {
            m11.terminar(&ctx);
        }
        let err = |q: &'static str| move |e: windows::core::Error| format!("{q}: {e}");
        self.puente
            .de_d3d11_a_d3d12()
            .map_err(err("D3D11 → D3D12"))?;
        let marcas12 = self.marcas.as_ref().map(|(_, m)| m);
        let lista = self.puente.empezar().map_err(err("command list"))?;
        let entradas = [&r.color.d3d12, &r.vectores.d3d12, &r.profundidad.d3d12];
        let ida: Vec<_> = entradas
            .iter()
            .map(|t| {
                transicion(
                    t,
                    D3D12_RESOURCE_STATE_COMMON,
                    D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                )
            })
            .chain(salidas.iter().map(|s| {
                transicion(
                    s,
                    D3D12_RESOURCE_STATE_COMMON,
                    D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                )
            }))
            .collect();
        let vuelta: Vec<_> = entradas
            .iter()
            .map(|t| {
                transicion(
                    t,
                    D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                    D3D12_RESOURCE_STATE_COMMON,
                )
            })
            .chain(salidas.iter().map(|s| {
                transicion(
                    s,
                    D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                    D3D12_RESOURCE_STATE_COMMON,
                )
            }))
            .collect();
        // SAFETY: lista abierta; recursos vivos; las barreras no suman referencias.
        unsafe { lista.ResourceBarrier(&ida) };
        if let Some(m) = marcas12 {
            m.empezar(lista);
        }
        let grabado = r.generador.grabar(
            lista,
            &EntradasGeneracion {
                color: &r.color.d3d12,
                vectores: &r.vectores.d3d12,
                profundidad: &r.profundidad.d3d12,
                salidas: &salidas,
            },
            reiniciar,
            delta_ms,
        );
        // La lista se cierra y envía aunque FSR FG haya fallado (D3D11 espera esa señal).
        if let Some(m) = marcas12 {
            m.terminar(lista);
        }
        // SAFETY: como arriba.
        unsafe { lista.ResourceBarrier(&vuelta) };
        self.puente.enviar().map_err(err("submit"))?;
        grabado?;
        Ok(r.salidas[..cuantas].iter().map(|(_, v)| v.clone()).collect())
    }

    /// Activa la medida de tiempos de GPU ([`Interpolador::tiempos`]).
    pub fn medir(&mut self) -> Result<(), String> {
        self.marcas = Some((
            Marcas11::nueva(&self.puente.disp11)?,
            Marcas12::nueva(&self.puente.disp12, &self.puente.cola)?,
        ));
        Ok(())
    }

    /// Tiempos de GPU del último [`Interpolador::procesar`]. **Espera** a que la GPU termine
    /// (solo para medir).
    pub fn tiempos(&mut self) -> Result<TiemposGeneracion, String> {
        let valor = self.puente.valor();
        self.puente
            .esperar_cpu(valor)
            .map_err(|e| e.to_string())?;
        let (m11, m12) = self.marcas.as_ref().ok_or("not measuring")?;
        Ok(TiemposGeneracion {
            flujo: m11.ms(&self.puente.ctx11),
            generar: m12.ms()?,
        })
    }

    /// El puente (para medir o depurar).
    pub fn puente(&mut self) -> &mut Puente {
        &mut self.puente
    }
}

impl Drop for Interpolador {
    fn drop(&mut self) {
        if self.rec.is_some()
            && let Err(e) = self.puente.esperar_todo()
        {
            tracing::warn!("framegen: waiting for the GPU before dropping: {e}");
        }
        self.rec = None;
    }
}
