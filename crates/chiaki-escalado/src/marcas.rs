// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
// Extra: módulo nuevo de Axolot.
//! Marcas de tiempo de GPU para medir (solo cuando se pide): un par en D3D11 (con la consulta
//! «disjunta» que da la frecuencia) y otro en una lista de D3D12.

use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;

fn error(q: &'static str) -> impl Fn(windows::core::Error) -> String {
    move |e| format!("{q}: {e}")
}

/// Inicio y fin de un tramo en el contexto inmediato de D3D11.
pub struct Marcas11 {
    disjunta: ID3D11Query,
    inicio: ID3D11Query,
    fin: ID3D11Query,
}

impl Marcas11 {
    pub fn nueva(d: &ID3D11Device) -> Result<Marcas11, String> {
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
            .map_err(error("D3D11 query"))?;
            q.ok_or_else(|| "null query".to_string())
        };
        Ok(Marcas11 {
            disjunta: consulta(D3D11_QUERY_TIMESTAMP_DISJOINT)?,
            inicio: consulta(D3D11_QUERY_TIMESTAMP)?,
            fin: consulta(D3D11_QUERY_TIMESTAMP)?,
        })
    }

    pub fn empezar(&self, ctx: &ID3D11DeviceContext) {
        // SAFETY: consultas propias del mismo dispositivo.
        unsafe {
            ctx.Begin(&self.disjunta);
            ctx.End(&self.inicio);
        }
    }

    pub fn terminar(&self, ctx: &ID3D11DeviceContext) {
        // SAFETY: como arriba.
        unsafe {
            ctx.End(&self.fin);
            ctx.End(&self.disjunta);
        }
    }

    /// Milisegundos entre las dos marcas (espera a que estén; `NaN` si el reloj saltó).
    pub fn ms(&self, ctx: &ID3D11DeviceContext) -> f64 {
        // `GetData` da `S_FALSE` (que también es «Ok») hasta que la GPU llega a la consulta, y
        // entonces no escribe nada: se espera a que el dato cambie.
        // SAFETY: consultas propias; se lee el tamaño exacto de cada resultado.
        unsafe {
            ctx.Flush();
            let mut dj = D3D11_QUERY_DATA_TIMESTAMP_DISJOINT::default();
            while ctx
                .GetData(
                    &self.disjunta,
                    Some((&mut dj as *mut D3D11_QUERY_DATA_TIMESTAMP_DISJOINT).cast()),
                    std::mem::size_of::<D3D11_QUERY_DATA_TIMESTAMP_DISJOINT>() as u32,
                    0,
                )
                .is_err()
                || dj.Frequency == 0
            {
                std::thread::yield_now();
            }
            let leer = |q: &ID3D11Query| {
                let mut t = 0u64;
                while ctx
                    .GetData(q, Some((&mut t as *mut u64).cast()), 8, 0)
                    .is_err()
                    || t == 0
                {
                    std::thread::yield_now();
                }
                t
            };
            let (a, b) = (leer(&self.inicio), leer(&self.fin));
            if dj.Disjoint.as_bool() || dj.Frequency == 0 {
                f64::NAN
            } else {
                (b.saturating_sub(a)) as f64 * 1000.0 / dj.Frequency as f64
            }
        }
    }
}

/// Inicio y fin de un tramo en una lista de D3D12.
pub struct Marcas12 {
    monticulo: ID3D12QueryHeap,
    lectura: ID3D12Resource,
    frecuencia: u64,
}

impl Marcas12 {
    pub fn nueva(d12: &ID3D12Device, cola: &ID3D12CommandQueue) -> Result<Marcas12, String> {
        // SAFETY: descripciones válidas.
        unsafe {
            let mut monticulo: Option<ID3D12QueryHeap> = None;
            d12.CreateQueryHeap(
                &D3D12_QUERY_HEAP_DESC {
                    Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP,
                    Count: 2,
                    NodeMask: 0,
                },
                &mut monticulo,
            )
            .map_err(error("query heap"))?;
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
                    SampleDesc: DXGI_SAMPLE_DESC {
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
            .map_err(error("readback buffer"))?;
            Ok(Marcas12 {
                monticulo: monticulo.ok_or("null query heap")?,
                lectura: lectura.ok_or("null readback buffer")?,
                frecuencia: cola
                    .GetTimestampFrequency()
                    .map_err(error("timestamp frequency"))?,
            })
        }
    }

    pub fn empezar(&self, lista: &ID3D12GraphicsCommandList) {
        // SAFETY: lista abierta; montículo propio.
        unsafe { lista.EndQuery(&self.monticulo, D3D12_QUERY_TYPE_TIMESTAMP, 0) };
    }

    pub fn terminar(&self, lista: &ID3D12GraphicsCommandList) {
        // SAFETY: como arriba; el búfer de lectura es de 16 bytes.
        unsafe {
            lista.EndQuery(&self.monticulo, D3D12_QUERY_TYPE_TIMESTAMP, 1);
            lista.ResolveQueryData(
                &self.monticulo,
                D3D12_QUERY_TYPE_TIMESTAMP,
                0,
                2,
                &self.lectura,
                0,
            );
        }
    }

    /// Milisegundos entre las dos marcas. Quien llama ya esperó a que la lista terminara.
    pub fn ms(&self) -> Result<f64, String> {
        // SAFETY: búfer de lectura de 16 bytes ya resuelto y terminado.
        unsafe {
            let mut p = std::ptr::null_mut();
            self.lectura
                .Map(0, Some(&D3D12_RANGE { Begin: 0, End: 16 }), Some(&mut p))
                .map_err(|e| e.to_string())?;
            let t = std::slice::from_raw_parts(p as *const u64, 2);
            let ms = t[1].saturating_sub(t[0]) as f64 * 1000.0 / self.frecuencia as f64;
            self.lectura.Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }));
            Ok(ms)
        }
    }
}
