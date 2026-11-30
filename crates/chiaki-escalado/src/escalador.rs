// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
// Extra: módulo nuevo de Axolot.
//! El camino completo de un cuadro: el visor dibuja el RGB en [`Escalador::rtv_entrada`] →
//! [`Escalador::procesar`] (flujo óptico en D3D11, FSR en D3D12) → la salida en una vista de
//! D3D11 del tamaño pedido, lista para dibujarla 1:1.

use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R16G16_FLOAT, DXGI_FORMAT_R32_FLOAT,
};

use crate::ffx::Biblioteca;
use crate::flujo::Flujo;
use crate::fsr::{Entradas, Fsr, Preferencia};
use crate::puente::{Compartida, Puente, transicion};

/// Recursos que dependen del tamaño de entrada y de salida.
struct Recursos {
    flujo: Flujo,
    fsr: Fsr,
    color: Compartida,
    color_rtv: ID3D11RenderTargetView,
    color_srv: ID3D11ShaderResourceView,
    vectores: Compartida,
    vectores_uav: ID3D11UnorderedAccessView,
    profundidad: Compartida,
    salida: Compartida,
    salida_srv: ID3D11ShaderResourceView,
}

/// Tiempos de GPU del último cuadro (solo con [`Escalador::medir`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tiempos {
    /// Flujo óptico en D3D11 (ms).
    pub flujo: f64,
    /// FSR en D3D12 (ms).
    pub fsr: f64,
}

struct Marcas11 {
    disjunta: ID3D11Query,
    inicio: ID3D11Query,
    fin: ID3D11Query,
}

struct Marcas12 {
    monticulo: ID3D12QueryHeap,
    lectura: ID3D12Resource,
    frecuencia: u64,
}

/// FSR con flujo óptico para un visor D3D11.
pub struct Escalador {
    /// Primero los recursos: se sueltan antes que el puente (que espera a la GPU al soltarse).
    rec: Option<Recursos>,
    puente: Puente,
    lib: &'static Biblioteca,
    preferencia: Preferencia,
    marcas: Option<(Marcas11, Marcas12)>,
}

impl Escalador {
    /// Carga FSR del driver y crea D3D12 en el adaptador de `disp11`. Falla sin GPU AMD (o sin
    /// la DLL del driver) o sin D3D12.
    pub fn nuevo(disp11: &ID3D11Device, preferencia: Preferencia) -> Result<Escalador, String> {
        let lib = Biblioteca::del_driver()?;
        let puente = Puente::nuevo(disp11).map_err(|e| format!("D3D12: {e}"))?;
        Ok(Escalador {
            rec: None,
            puente,
            lib,
            preferencia,
            marcas: None,
        })
    }

    /// ¿El driver da alguna versión de FSR de las que pide la preferencia? (Sin GPU AMD RDNA 4
    /// no hay FSR 4.)
    pub fn hay_version(&self) -> bool {
        // SAFETY: dispositivo D3D12 vivo del puente.
        let v = unsafe { self.lib.versiones(windows::core::Interface::as_raw(&self.puente.disp12)) };
        !crate::fsr::orden(&v, self.preferencia).is_empty()
    }

    /// Prepara (o rehace) todo para `entrada` → `salida` píxeles. No hace nada si ya está así.
    pub fn preparar(&mut self, entrada: (u32, u32), salida: (u32, u32)) -> Result<(), String> {
        if self
            .rec
            .as_ref()
            .is_some_and(|r| r.fsr.entrada == entrada && r.fsr.salida == salida)
        {
            return Ok(());
        }
        if self.rec.is_some() {
            // Que la GPU suelte lo viejo antes de destruirlo.
            self.puente.esperar_todo().map_err(|e| e.to_string())?;
            self.rec = None;
        }
        self.rec = Some(self.crear(entrada, salida)?);
        Ok(())
    }

    fn crear(&mut self, entrada: (u32, u32), salida: (u32, u32)) -> Result<Recursos, String> {
        let e = |q: &'static str| move |err: windows::core::Error| format!("{q}: {err}");
        let p = &self.puente;
        let color = p
            .textura(
                entrada.0,
                entrada.1,
                DXGI_FORMAT_R8G8B8A8_UNORM,
                D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
            )
            .map_err(|err| format!("shared color: {err}"))?;
        let vectores = p
            .textura(
                entrada.0,
                entrada.1,
                DXGI_FORMAT_R16G16_FLOAT,
                D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            )
            .map_err(|err| format!("shared motion vectors: {err}"))?;
        let profundidad = p
            .textura(
                entrada.0,
                entrada.1,
                DXGI_FORMAT_R32_FLOAT,
                D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            )
            .map_err(|err| format!("shared depth: {err}"))?;
        let sal = p
            .textura(
                salida.0,
                salida.1,
                DXGI_FORMAT_R8G8B8A8_UNORM,
                D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            )
            .map_err(|err| format!("shared output: {err}"))?;
        let d = &p.disp11;
        // SAFETY: vistas de texturas abiertas en este mismo dispositivo.
        let (color_rtv, color_srv, vectores_uav, salida_srv) = unsafe {
            let (mut rtv, mut srv, mut uav, mut out) = (None, None, None, None);
            d.CreateRenderTargetView(&color.d3d11, None, Some(&mut rtv))
                .map_err(e("color RTV"))?;
            d.CreateShaderResourceView(&color.d3d11, None, Some(&mut srv))
                .map_err(e("color SRV"))?;
            d.CreateUnorderedAccessView(&vectores.d3d11, None, Some(&mut uav))
                .map_err(e("vectors UAV"))?;
            d.CreateShaderResourceView(&sal.d3d11, None, Some(&mut out))
                .map_err(e("output SRV"))?;
            // Profundidad: cero (lejos del todo, con profundidad invertida) una sola vez.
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
                out.ok_or_else(falta)?,
            )
        };
        let flujo = Flujo::nuevo(d, entrada.0, entrada.1).map_err(e("optical flow"))?;
        let fsr = Fsr::nuevo(self.lib, &p.disp12, entrada, salida, self.preferencia)?;
        Ok(Recursos {
            flujo,
            fsr,
            color,
            color_rtv,
            color_srv,
            vectores,
            vectores_uav,
            profundidad,
            salida: sal,
            salida_srv,
        })
    }

    /// Dónde dibuja el visor el cuadro nuevo (RGB del tamaño de entrada), si está preparado.
    pub fn rtv_entrada(&self) -> Option<&ID3D11RenderTargetView> {
        self.rec.as_ref().map(|r| &r.color_rtv)
    }

    /// La textura de entrada (D3D11), para copiar en ella en vez de dibujar.
    pub fn textura_entrada(&self) -> Option<&ID3D11Texture2D> {
        self.rec.as_ref().map(|r| &r.color.d3d11)
    }

    /// Los vectores de movimiento del último cuadro (D3D11, `R16G16_FLOAT`; para pruebas).
    pub fn textura_vectores(&self) -> Option<&ID3D11Texture2D> {
        self.rec.as_ref().map(|r| &r.vectores.d3d11)
    }

    /// La salida del último cuadro (D3D11, `R8G8B8A8_UNORM`; para pruebas).
    pub fn textura_salida(&self) -> Option<&ID3D11Texture2D> {
        self.rec.as_ref().map(|r| &r.salida.d3d11)
    }

    /// Dispositivo D3D11 en el que trabaja.
    pub fn dispositivo11(&self) -> &ID3D11Device {
        &self.puente.disp11
    }

    /// Contexto inmediato de D3D11.
    pub fn contexto11(&self) -> &ID3D11DeviceContext {
        &self.puente.ctx11
    }

    /// Versión de FSR en uso.
    pub fn version(&self) -> Option<&str> {
        self.rec.as_ref().map(|r| r.fsr.version.as_str())
    }

    /// Memoria de la GPU (bytes): la que dice FSR, el flujo y las texturas compartidas.
    pub fn memoria(&self) -> Option<(u64, u64, u64)> {
        let r = self.rec.as_ref()?;
        let tex = |c: &Compartida, b: u64| u64::from(c.ancho) * u64::from(c.alto) * b;
        let compartidas = tex(&r.color, 4) + tex(&r.vectores, 4) + tex(&r.profundidad, 4) + tex(&r.salida, 4);
        Some((r.fsr.memoria.unwrap_or(0), r.flujo.memoria(), compartidas))
    }

    /// Escala lo que el visor dibujó en [`Escalador::rtv_entrada`]: flujo óptico respecto del
    /// cuadro anterior y FSR. `reiniciar`: corte de escena (FSR descarta su historia).
    /// `delta_ms`: tiempo desde el cuadro anterior. Devuelve la salida para dibujarla.
    pub fn procesar(
        &mut self,
        reiniciar: bool,
        delta_ms: f32,
    ) -> Result<ID3D11ShaderResourceView, String> {
        let r = self.rec.as_mut().ok_or("not prepared")?;
        let ctx = self.puente.ctx11.clone();
        if let Some((m11, _)) = &self.marcas {
            // SAFETY: consultas propias del mismo dispositivo.
            unsafe {
                ctx.Begin(&m11.disjunta);
                ctx.End(&m11.inicio);
            }
        }
        r.flujo
            .calcular(&r.color_srv, &r.vectores_uav, reiniciar);
        if let Some((m11, _)) = &self.marcas {
            // SAFETY: como arriba.
            unsafe {
                ctx.End(&m11.fin);
                ctx.End(&m11.disjunta);
            }
        }
        let err = |q: &'static str| move |e: windows::core::Error| format!("{q}: {e}");
        self.puente
            .de_d3d11_a_d3d12()
            .map_err(err("D3D11 → D3D12"))?;
        let marcas12 = self.marcas.as_ref().map(|(_, m)| m);
        let lista = self.puente.empezar().map_err(err("command list"))?;
        let compartidas = [&r.color.d3d12, &r.vectores.d3d12, &r.profundidad.d3d12];
        let ida: Vec<_> = compartidas
            .iter()
            .map(|t| {
                transicion(
                    t,
                    D3D12_RESOURCE_STATE_COMMON,
                    D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                )
            })
            .chain([transicion(
                &r.salida.d3d12,
                D3D12_RESOURCE_STATE_COMMON,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            )])
            .collect();
        let vuelta: Vec<_> = compartidas
            .iter()
            .map(|t| {
                transicion(
                    t,
                    D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                    D3D12_RESOURCE_STATE_COMMON,
                )
            })
            .chain([transicion(
                &r.salida.d3d12,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                D3D12_RESOURCE_STATE_COMMON,
            )])
            .collect();
        // SAFETY: lista abierta; recursos vivos; las barreras no suman referencias.
        unsafe {
            lista.ResourceBarrier(&ida);
            if let Some(m) = marcas12 {
                lista.EndQuery(&m.monticulo, D3D12_QUERY_TYPE_TIMESTAMP, 0);
            }
        }
        let grabado = r.fsr.grabar(
            lista,
            &Entradas {
                color: &r.color.d3d12,
                vectores: &r.vectores.d3d12,
                profundidad: &r.profundidad.d3d12,
                salida: &r.salida.d3d12,
            },
            reiniciar,
            delta_ms,
        );
        // SAFETY: como arriba. La lista se cierra y envía aunque FSR haya fallado, para no dejar
        // el puente a medias (D3D11 espera esa señal).
        unsafe {
            if let Some(m) = marcas12 {
                lista.EndQuery(&m.monticulo, D3D12_QUERY_TYPE_TIMESTAMP, 1);
                lista.ResolveQueryData(&m.monticulo, D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, &m.lectura, 0);
            }
            lista.ResourceBarrier(&vuelta);
        }
        self.puente.enviar().map_err(err("submit"))?;
        grabado?;
        Ok(r.salida_srv.clone())
    }

    /// Activa la medida de tiempos de GPU ([`Escalador::tiempos`]).
    pub fn medir(&mut self) -> Result<(), String> {
        let e = |q: &'static str| move |err: windows::core::Error| format!("{q}: {err}");
        let d = &self.puente.disp11;
        let consulta = |tipo| -> Result<ID3D11Query, String> {
            let mut q = None;
            // SAFETY: descripción válida.
            unsafe {
                d.CreateQuery(
                    &D3D11_QUERY_DESC {
                        Query: tipo,
                        MiscFlags: 0,
                    },
                    Some(&mut q),
                )
            }
            .map_err(e("D3D11 query"))?;
            q.ok_or_else(|| "null query".to_string())
        };
        let m11 = Marcas11 {
            disjunta: consulta(D3D11_QUERY_TIMESTAMP_DISJOINT)?,
            inicio: consulta(D3D11_QUERY_TIMESTAMP)?,
            fin: consulta(D3D11_QUERY_TIMESTAMP)?,
        };
        let d12 = &self.puente.disp12;
        // SAFETY: descripciones válidas.
        let m12 = unsafe {
            let mut monticulo: Option<ID3D12QueryHeap> = None;
            d12.CreateQueryHeap(
                &D3D12_QUERY_HEAP_DESC {
                    Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP,
                    Count: 2,
                    NodeMask: 0,
                },
                &mut monticulo,
            )
            .map_err(e("query heap"))?;
            let mut lectura: Option<ID3D12Resource> = None;
            d12.CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES {
                    Type: D3D12_HEAP_TYPE_READBACK,
                    ..Default::default()
                },
                D3D12_HEAP_FLAG_NONE,
                &D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                    Width: 16,
                    Height: 1,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                    ..Default::default()
                },
                D3D12_RESOURCE_STATE_COPY_DEST,
                None,
                &mut lectura,
            )
            .map_err(e("readback buffer"))?;
            Marcas12 {
                monticulo: monticulo.ok_or("null query heap")?,
                lectura: lectura.ok_or("null readback buffer")?,
                frecuencia: self
                    .puente
                    .cola
                    .GetTimestampFrequency()
                    .map_err(e("timestamp frequency"))?,
            }
        };
        self.marcas = Some((m11, m12));
        Ok(())
    }

    /// Tiempos de GPU del último [`Escalador::procesar`]. **Espera** a que la GPU termine (solo
    /// para medir).
    pub fn tiempos(&mut self) -> Result<Tiempos, String> {
        let valor = self.puente.valor();
        self.puente
            .esperar_cpu(valor)
            .map_err(|e| e.to_string())?;
        let (m11, m12) = self.marcas.as_ref().ok_or("not measuring")?;
        let ctx = &self.puente.ctx11;
        // SAFETY: consultas propias; se lee el tamaño exacto de cada resultado.
        let flujo = unsafe {
            let mut dj = D3D11_QUERY_DATA_TIMESTAMP_DISJOINT::default();
            while ctx.GetData(
                &m11.disjunta,
                Some((&mut dj as *mut D3D11_QUERY_DATA_TIMESTAMP_DISJOINT).cast()),
                std::mem::size_of::<D3D11_QUERY_DATA_TIMESTAMP_DISJOINT>() as u32,
                0,
            ) != Ok(())
            {
                std::thread::yield_now();
            }
            let leer = |q: &ID3D11Query| {
                let mut t = 0u64;
                while ctx.GetData(q, Some((&mut t as *mut u64).cast()), 8, 0) != Ok(()) {
                    std::thread::yield_now();
                }
                t
            };
            let (a, b) = (leer(&m11.inicio), leer(&m11.fin));
            if dj.Disjoint.as_bool() || dj.Frequency == 0 {
                f64::NAN
            } else {
                (b.saturating_sub(a)) as f64 * 1000.0 / dj.Frequency as f64
            }
        };
        // SAFETY: búfer de lectura de 16 bytes ya resuelto y terminado (se esperó arriba).
        let fsr = unsafe {
            let mut p = std::ptr::null_mut();
            m12.lectura
                .Map(0, Some(&D3D12_RANGE { Begin: 0, End: 16 }), Some(&mut p))
                .map_err(|e| e.to_string())?;
            let t = std::slice::from_raw_parts(p as *const u64, 2);
            let ms = t[1].saturating_sub(t[0]) as f64 * 1000.0 / m12.frecuencia as f64;
            m12.lectura.Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }));
            ms
        };
        Ok(Tiempos { flujo, fsr })
    }

    /// El puente (para medir o depurar).
    pub fn puente(&mut self) -> &mut Puente {
        &mut self.puente
    }
}

impl Drop for Escalador {
    fn drop(&mut self) {
        // Antes de destruir el contexto de FSR y las texturas, que la GPU termine con ellos.
        if self.rec.is_some()
            && let Err(e) = self.puente.esperar_todo()
        {
            tracing::warn!("upscale: waiting for the GPU before dropping: {e}");
        }
        self.rec = None;
    }
}
