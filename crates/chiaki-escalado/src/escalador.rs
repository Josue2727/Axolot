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
use crate::xess::{self, Xess};
use crate::marcas::{Marcas11, Marcas12};
use crate::puente::{Compartida, Puente, transicion};

/// Recursos que dependen del tamaño de entrada y de salida.
struct Recursos {
    flujo: Flujo,
    motor: Motor,
    color: Compartida,
    color_rtv: ID3D11RenderTargetView,
    color_srv: ID3D11ShaderResourceView,
    vectores: Compartida,
    vectores_uav: ID3D11UnorderedAccessView,
    profundidad: Compartida,
    salida: Compartida,
    salida_srv: ID3D11ShaderResourceView,
}

/// Extra: quién escala en D3D12.
enum Motor {
    Fsr(Fsr),
    Xess(Xess),
}

impl Motor {
    fn tamanos(&self) -> ((u32, u32), (u32, u32)) {
        match self {
            Motor::Fsr(f) => (f.entrada, f.salida),
            Motor::Xess(x) => (x.entrada, x.salida),
        }
    }

    fn version(&self) -> &str {
        match self {
            Motor::Fsr(f) => &f.version,
            Motor::Xess(x) => &x.version,
        }
    }

    fn memoria(&self) -> Option<u64> {
        match self {
            Motor::Fsr(f) => f.memoria,
            Motor::Xess(x) => x.memoria,
        }
    }

    fn grabar(
        &mut self,
        lista: &ID3D12GraphicsCommandList,
        e: &Entradas,
        reiniciar: bool,
        delta_ms: f32,
    ) -> Result<(), String> {
        match self {
            Motor::Fsr(f) => f.grabar(lista, e, reiniciar, delta_ms),
            Motor::Xess(x) => x.grabar(lista, e, reiniciar),
        }
    }
}

/// Extra: de dónde sale el motor: FSR del driver AMD (con la versión preferida) o XeSS.
#[derive(Clone, Copy)]
enum Fuente {
    Fsr(&'static Biblioteca, Preferencia),
    /// Con el signo de los vectores.
    Xess(&'static xess::Biblioteca, f32),
}

/// Tiempos de GPU del último cuadro (solo con [`Escalador::medir`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tiempos {
    /// Flujo óptico en D3D11 (ms).
    pub flujo: f64,
    /// FSR (o XeSS) en D3D12 (ms).
    pub fsr: f64,
}


/// FSR con flujo óptico para un visor D3D11.
pub struct Escalador {
    /// Primero los recursos: se sueltan antes que el puente (que espera a la GPU al soltarse).
    rec: Option<Recursos>,
    puente: Puente,
    fuente: Fuente,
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
            fuente: Fuente::Fsr(lib, preferencia),
            marcas: None,
        })
    }

    /// Extra: con Intel XeSS Super Resolution en vez de FSR (cualquier GPU con D3D12 y Shader
    /// Model 6.4), con la `libxess.dll` ya bajada y comprobada.
    pub fn nuevo_xess(
        disp11: &ID3D11Device,
        lib: &'static xess::Biblioteca,
    ) -> Result<Escalador, String> {
        Escalador::nuevo_xess_con_signo(disp11, lib, xess::SIGNO_VECTORES)
    }

    /// Como [`Escalador::nuevo_xess`], con el signo de los vectores a mano (para medirlo).
    pub fn nuevo_xess_con_signo(
        disp11: &ID3D11Device,
        lib: &'static xess::Biblioteca,
        signo: f32,
    ) -> Result<Escalador, String> {
        let puente = Puente::nuevo(disp11).map_err(|e| format!("D3D12: {e}"))?;
        Ok(Escalador {
            rec: None,
            puente,
            fuente: Fuente::Xess(lib, signo),
            marcas: None,
        })
    }

    /// Extra: ¿escala con XeSS?
    pub fn es_xess(&self) -> bool {
        matches!(self.fuente, Fuente::Xess(..))
    }

    /// ¿El driver da alguna versión de FSR de las que pide la preferencia? (Sin GPU AMD RDNA 4
    /// no hay FSR 4.)
    pub fn hay_version(&self) -> bool {
        match self.fuente {
            Fuente::Fsr(lib, preferencia) => {
                // SAFETY: dispositivo D3D12 vivo del puente.
                let v =
                    unsafe { lib.versiones(windows::core::Interface::as_raw(&self.puente.disp12)) };
                !crate::fsr::orden(&v, preferencia).is_empty()
            }
            // XeSS dice si puede al crear el contexto (en `preparar`).
            Fuente::Xess(..) => true,
        }
    }

    /// Prepara (o rehace) todo para `entrada` → `salida` píxeles. No hace nada si ya está así.
    pub fn preparar(&mut self, entrada: (u32, u32), salida: (u32, u32)) -> Result<(), String> {
        if self
            .rec
            .as_ref()
            .is_some_and(|r| r.motor.tamanos() == (entrada, salida))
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
        let motor = match self.fuente {
            Fuente::Fsr(lib, preferencia) => {
                Motor::Fsr(Fsr::nuevo(lib, &p.disp12, entrada, salida, preferencia)?)
            }
            Fuente::Xess(lib, signo) => {
                Motor::Xess(Xess::nuevo_con_signo(lib, &p.disp12, entrada, salida, signo)?)
            }
        };
        Ok(Recursos {
            flujo,
            motor,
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

    /// Versión de FSR (o de XeSS) en uso.
    pub fn version(&self) -> Option<&str> {
        self.rec.as_ref().map(|r| r.motor.version())
    }

    /// Memoria de la GPU (bytes): la que dice FSR, el flujo y las texturas compartidas.
    pub fn memoria(&self) -> Option<(u64, u64, u64)> {
        let r = self.rec.as_ref()?;
        let tex = |c: &Compartida, b: u64| u64::from(c.ancho) * u64::from(c.alto) * b;
        let compartidas = tex(&r.color, 4) + tex(&r.vectores, 4) + tex(&r.profundidad, 4) + tex(&r.salida, 4);
        Some((r.motor.memoria().unwrap_or(0), r.flujo.memoria(), compartidas))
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
            m11.empezar(&ctx);
        }
        r.flujo
            .calcular(&r.color_srv, &r.vectores_uav, reiniciar);
        if let Some((m11, _)) = &self.marcas {
            m11.terminar(&ctx);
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
        unsafe { lista.ResourceBarrier(&ida) };
        if let Some(m) = marcas12 {
            m.empezar(lista);
        }
        let grabado = r.motor.grabar(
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
        // La lista se cierra y envía aunque FSR haya fallado, para no dejar el puente a medias
        // (D3D11 espera esa señal).
        if let Some(m) = marcas12 {
            m.terminar(lista);
        }
        // SAFETY: como arriba.
        unsafe { lista.ResourceBarrier(&vuelta) };
        self.puente.enviar().map_err(err("submit"))?;
        grabado?;
        Ok(r.salida_srv.clone())
    }

    /// Activa la medida de tiempos de GPU ([`Escalador::tiempos`]).
    pub fn medir(&mut self) -> Result<(), String> {
        self.marcas = Some((
            Marcas11::nueva(&self.puente.disp11)?,
            Marcas12::nueva(&self.puente.disp12, &self.puente.cola)?,
        ));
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
        Ok(Tiempos {
            flujo: m11.ms(&self.puente.ctx11),
            fsr: m12.ms()?,
        })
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
