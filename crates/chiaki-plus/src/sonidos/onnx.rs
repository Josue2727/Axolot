// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Lector mínimo de los pesos de un `.onnx`: solo los `initializer` del grafo (nombre, forma y
//! valores), en `FLOAT` o `FLOAT16`. El grafo en sí no se interpreta: la red la arma
//! [`super::red`] con nombres conocidos. Formato: protobuf de `onnx.proto` (ModelProto.graph = 7,
//! GraphProto.initializer = 5; TensorProto: dims = 1, data_type = 2, float_data = 4,
//! int32_data = 5, name = 8, raw_data = 9).

use std::collections::HashMap;

/// Un tensor de pesos, ya en `f32`.
#[derive(Debug, Clone, PartialEq)]
pub struct Tensor {
    pub dims: Vec<usize>,
    pub datos: Vec<f32>,
}

const FLOAT: u64 = 1;
const FLOAT16: u64 = 10;
/// Cualquier peso de YAMNet cabe de sobra (el más grande: 1024 × 1024).
const MAX_VALORES: usize = 1 << 24;

struct Lector<'a> {
    b: &'a [u8],
    i: usize,
}

enum Valor<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
    Fijo,
}

impl<'a> Lector<'a> {
    fn nuevo(b: &'a [u8]) -> Self {
        Lector { b, i: 0 }
    }

    fn varint(&mut self) -> Result<u64, String> {
        let mut v = 0u64;
        for s in 0..10 {
            let Some(&x) = self.b.get(self.i) else {
                return Err("truncated varint".into());
            };
            self.i += 1;
            v |= u64::from(x & 0x7f) << (7 * s);
            if x & 0x80 == 0 {
                return Ok(v);
            }
        }
        Err("varint too long".into())
    }

    /// El siguiente campo: (número, valor). `None` al final.
    fn campo(&mut self) -> Result<Option<(u64, Valor<'a>)>, String> {
        if self.i >= self.b.len() {
            return Ok(None);
        }
        let clave = self.varint()?;
        let (n, tipo) = (clave >> 3, clave & 7);
        let v = match tipo {
            0 => Valor::Varint(self.varint()?),
            1 | 5 => {
                let largo = if tipo == 1 { 8 } else { 4 };
                if self.i + largo > self.b.len() {
                    return Err("truncated fixed field".into());
                }
                self.i += largo;
                Valor::Fijo
            }
            2 => {
                let largo = usize::try_from(self.varint()?).map_err(|_| "field too long")?;
                let fin = self.i.checked_add(largo).ok_or("field too long")?;
                let Some(b) = self.b.get(self.i..fin) else {
                    return Err("truncated field".into());
                };
                self.i = fin;
                Valor::Bytes(b)
            }
            t => return Err(format!("unsupported protobuf wire type {t}")),
        };
        Ok(Some((n, v)))
    }
}

/// Los pesos de `modelo` (los bytes del `.onnx`), por nombre.
pub fn pesos(modelo: &[u8]) -> Result<HashMap<String, Tensor>, String> {
    let mut grafo = None;
    let mut l = Lector::nuevo(modelo);
    while let Some((n, v)) = l.campo()? {
        if let (7, Valor::Bytes(b)) = (n, v) {
            grafo = Some(b);
        }
    }
    let grafo = grafo.ok_or("the file has no graph")?;
    let mut todos = HashMap::new();
    let mut l = Lector::nuevo(grafo);
    while let Some((n, v)) = l.campo()? {
        if let (5, Valor::Bytes(b)) = (n, v) {
            let (nombre, t) = tensor(b)?;
            todos.insert(nombre, t);
        }
    }
    Ok(todos)
}

fn tensor(b: &[u8]) -> Result<(String, Tensor), String> {
    let mut dims = Vec::new();
    let mut tipo = 0;
    let mut nombre = String::new();
    let mut crudo: Option<&[u8]> = None;
    let mut flotantes: Vec<f32> = Vec::new();
    let mut enteros: Vec<u64> = Vec::new();
    let mut l = Lector::nuevo(b);
    while let Some((n, v)) = l.campo()? {
        match (n, v) {
            (1, Valor::Varint(d)) => dims.push(d),
            (1, Valor::Bytes(p)) => {
                let mut lp = Lector::nuevo(p);
                while lp.i < p.len() {
                    dims.push(lp.varint()?);
                }
            }
            (2, Valor::Varint(t)) => tipo = t,
            (4, Valor::Bytes(p)) => {
                flotantes.extend(p.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)))
            }
            (5, Valor::Varint(x)) => enteros.push(x),
            (5, Valor::Bytes(p)) => {
                let mut lp = Lector::nuevo(p);
                while lp.i < p.len() {
                    enteros.push(lp.varint()?);
                }
            }
            (8, Valor::Bytes(s)) => nombre = String::from_utf8_lossy(s).into_owned(),
            (9, Valor::Bytes(r)) => crudo = Some(r),
            _ => {}
        }
    }
    let dims: Vec<usize> = dims
        .into_iter()
        .map(|d| usize::try_from(d).map_err(|_| format!("{nombre}: bad dimension")))
        .collect::<Result<_, _>>()?;
    let cuantos = dims
        .iter()
        .try_fold(1usize, |a, &d| a.checked_mul(d))
        .filter(|&n| n <= MAX_VALORES)
        .ok_or_else(|| format!("{nombre}: tensor too big"))?;
    let datos: Vec<f32> = match (tipo, crudo) {
        (FLOAT, Some(r)) => r.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect(),
        (FLOAT, None) => flotantes,
        (FLOAT16, Some(r)) => r
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| half::f16::from_le_bytes(*c).to_f32())
            .collect(),
        (FLOAT16, None) => enteros
            .into_iter()
            .map(|x| half::f16::from_bits(x as u16).to_f32())
            .collect(),
        // Otros tipos (p. ej. los INT64 de un eje): no son pesos de la red.
        _ => Vec::new(),
    };
    if !datos.is_empty() && datos.len() != cuantos {
        return Err(format!(
            "{nombre}: {} values for shape {dims:?}",
            datos.len()
        ));
    }
    Ok((nombre, Tensor { dims, datos }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn varint(mut v: u64, out: &mut Vec<u8>) {
        loop {
            let b = (v & 0x7f) as u8;
            v >>= 7;
            if v == 0 {
                out.push(b);
                return;
            }
            out.push(b | 0x80);
        }
    }

    fn bytes(n: u64, b: &[u8], out: &mut Vec<u8>) {
        varint(n << 3 | 2, out);
        varint(b.len() as u64, out);
        out.extend_from_slice(b);
    }

    fn entero(n: u64, v: u64, out: &mut Vec<u8>) {
        varint(n << 3, out);
        varint(v, out);
    }

    /// Un modelo con dos pesos: uno FLOAT (dims sueltas) y uno FLOAT16 (dims empaquetadas).
    fn modelo() -> Vec<u8> {
        let mut t1 = Vec::new();
        entero(1, 2, &mut t1);
        entero(1, 2, &mut t1);
        entero(2, FLOAT, &mut t1);
        bytes(8, b"w", &mut t1);
        let raw: Vec<u8> = [1.0f32, -2.5, 0.0, 3.25]
            .iter()
            .flat_map(|f| f.to_le_bytes())
            .collect();
        bytes(9, &raw, &mut t1);

        let mut t2 = Vec::new();
        let mut dims = Vec::new();
        varint(3, &mut dims);
        bytes(1, &dims, &mut t2);
        entero(2, FLOAT16, &mut t2);
        bytes(8, b"h", &mut t2);
        let raw: Vec<u8> = [1.0f32, 0.5, -65504.0]
            .iter()
            .flat_map(|&f| half::f16::from_f32(f).to_le_bytes())
            .collect();
        bytes(9, &raw, &mut t2);

        let mut grafo = Vec::new();
        bytes(1, b"un nodo que no se lee", &mut grafo);
        bytes(5, &t1, &mut grafo);
        bytes(5, &t2, &mut grafo);
        let mut m = Vec::new();
        entero(1, 8, &mut m);
        bytes(7, &grafo, &mut m);
        m
    }

    #[test]
    fn lee_pesos_float_y_float16() {
        let p = pesos(&modelo()).unwrap();
        assert_eq!(
            p["w"],
            Tensor {
                dims: vec![2, 2],
                datos: vec![1.0, -2.5, 0.0, 3.25]
            }
        );
        assert_eq!(
            p["h"],
            Tensor {
                dims: vec![3],
                datos: vec![1.0, 0.5, -65504.0]
            }
        );
    }

    #[test]
    fn un_archivo_roto_da_error_y_no_entra_en_panico() {
        let m = modelo();
        for corte in [1, 5, m.len() / 2, m.len() - 1] {
            // Puede leer bien hasta el corte o fallar, pero nunca entrar en pánico.
            let _ = pesos(&m[..corte]);
        }
        assert!(pesos(b"").is_err(), "sin grafo");
        assert!(pesos(&[0xff; 12]).is_err());
    }
}
