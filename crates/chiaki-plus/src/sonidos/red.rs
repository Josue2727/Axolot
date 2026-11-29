// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! La red de YAMNet (una MobileNet v1) sobre un parche log-mel de 96 × 64, igual que el grafo
//! del `.onnx`: una convolución 3 × 3 con paso 2, 13 bloques «depthwise 3 × 3 + pointwise
//! 1 × 1» (cada uno con su ReLU y el relleno «same» de TensorFlow), promedio global, una capa
//! densa a 521 clases y sigmoide. Las activaciones van como alto × ancho × canales, así cada
//! pointwise es un producto de matrices; esa parte (casi todo el cálculo) usa AVX2 + FMA si
//! la CPU los tiene.

use std::collections::HashMap;

use super::onnx::Tensor;

pub const CUADROS: usize = 96;
pub const BANDAS: usize = 64;
pub const CLASES: usize = 521;

/// Pasos de los bloques 2 a 14 (el resto de la forma sale de los pesos).
const PASOS: [usize; 13] = [1, 2, 1, 2, 1, 2, 1, 1, 1, 1, 1, 2, 1];

struct Bloque {
    canales: usize,
    salida: usize,
    paso: usize,
    /// [canal][9]
    dw: Vec<f32>,
    dw_b: Vec<f32>,
    /// [entrada][salida] (traspuesta del `.onnx`, para recorrer la salida seguida)
    pw: Vec<f32>,
    pw_b: Vec<f32>,
}

pub struct Red {
    /// Primera capa: [salida][9], una sola entrada.
    c1: Vec<f32>,
    c1_b: Vec<f32>,
    bloques: Vec<Bloque>,
    /// [1024][521]
    logits: Vec<f32>,
    logits_b: Vec<f32>,
}

fn tomar<'a>(p: &'a HashMap<String, Tensor>, nombres: &[&str]) -> Result<&'a Tensor, String> {
    nombres
        .iter()
        .find_map(|n| p.get(*n))
        .filter(|t| !t.datos.is_empty())
        .ok_or_else(|| format!("the model has no weight {}", nombres[0]))
}

fn forma(t: &Tensor, dims: &[usize], nombre: &str) -> Result<(), String> {
    if t.dims == dims {
        Ok(())
    } else {
        Err(format!("{nombre}: shape {:?}, expected {dims:?}", t.dims))
    }
}

impl Red {
    /// Arma la red con los pesos de YAMNet (nombres del `.onnx` de @audio/neural-tag:
    /// `layerN_depthwise_conv_w[_h]`, `layerN_pointwise_conv_b`, `logits_w_h`…).
    pub fn desde_pesos(p: &HashMap<String, Tensor>) -> Result<Red, String> {
        let c1 = tomar(p, &["layer1_conv_w", "layer1_conv_w_h"])?;
        let c1_b = tomar(p, &["layer1_conv_b"])?;
        forma(c1, &[32, 1, 3, 3], "layer1_conv_w")?;
        forma(c1_b, &[32], "layer1_conv_b")?;
        let mut canales = 32;
        let mut bloques = Vec::new();
        for (i, &paso) in PASOS.iter().enumerate() {
            let n = i + 2;
            let dw = tomar(
                p,
                &[
                    &format!("layer{n}_depthwise_conv_w"),
                    &format!("layer{n}_depthwise_conv_w_h"),
                ],
            )?;
            let dw_b = tomar(p, &[&format!("layer{n}_depthwise_conv_b")])?;
            let pw = tomar(
                p,
                &[
                    &format!("layer{n}_pointwise_conv_w_h"),
                    &format!("layer{n}_pointwise_conv_w"),
                ],
            )?;
            let pw_b = tomar(p, &[&format!("layer{n}_pointwise_conv_b")])?;
            forma(dw, &[canales, 1, 3, 3], "depthwise")?;
            forma(dw_b, &[canales], "depthwise bias")?;
            let salida = *pw.dims.first().ok_or("pointwise without shape")?;
            forma(pw, &[salida, canales, 1, 1], "pointwise")?;
            forma(pw_b, &[salida], "pointwise bias")?;
            let mut t = vec![0f32; canales * salida];
            for o in 0..salida {
                for c in 0..canales {
                    t[c * salida + o] = pw.datos[o * canales + c];
                }
            }
            bloques.push(Bloque {
                canales,
                salida,
                paso,
                dw: dw.datos.clone(),
                dw_b: dw_b.datos.clone(),
                pw: t,
                pw_b: pw_b.datos.clone(),
            });
            canales = salida;
        }
        let logits = tomar(p, &["logits_w_h", "logits_w"])?;
        let logits_b = tomar(p, &["logits_b"])?;
        forma(logits, &[canales, CLASES], "logits")?;
        forma(logits_b, &[CLASES], "logits bias")?;
        Ok(Red {
            c1: c1.datos.clone(),
            c1_b: c1_b.datos.clone(),
            bloques,
            logits: logits.datos.clone(),
            logits_b: logits_b.datos.clone(),
        })
    }

    /// Las 521 probabilidades (sigmoide por clase) de un parche de [`CUADROS`] × [`BANDAS`]
    /// (cuadro tras cuadro).
    pub fn puntajes(&self, parche: &[f32]) -> Vec<f32> {
        assert_eq!(parche.len(), CUADROS * BANDAS);
        let (mut alto, mut ancho) = (CUADROS, BANDAS);
        // Capa 1: 3 × 3, paso 2, «same» (relleno solo abajo y a la derecha).
        let (oa, on) = (alto.div_ceil(2), ancho.div_ceil(2));
        let c = self.c1_b.len();
        let mut x = vec![0f32; oa * on * c];
        for i in 0..oa {
            for j in 0..on {
                let o = &mut x[(i * on + j) * c..][..c];
                o.copy_from_slice(&self.c1_b);
                for ki in 0..3 {
                    let fi = i * 2 + ki;
                    if fi >= alto {
                        continue;
                    }
                    for kj in 0..3 {
                        let fj = j * 2 + kj;
                        if fj >= ancho {
                            continue;
                        }
                        let v = parche[fi * ancho + fj];
                        for (s, w) in o.iter_mut().zip(self.c1.iter().skip(ki * 3 + kj).step_by(9)) {
                            *s += v * w;
                        }
                    }
                }
                relu(o);
            }
        }
        (alto, ancho) = (oa, on);
        for b in &self.bloques {
            let (y, a, n) = depthwise(&x, alto, ancho, b);
            x = pointwise(&y, a * n, b);
            (alto, ancho) = (a, n);
        }
        // Promedio global, capa densa y sigmoide.
        let c = self.bloques.last().map_or(0, |b| b.salida);
        let mut media = vec![0f32; c];
        for p in x.chunks_exact(c) {
            for (m, v) in media.iter_mut().zip(p) {
                *m += v;
            }
        }
        let n = (alto * ancho) as f32;
        media.iter_mut().for_each(|m| *m /= n);
        let mut s = self.logits_b.clone();
        matmul(&media, 1, c, &self.logits, &mut s);
        s.iter_mut().for_each(|v| *v = 1.0 / (1.0 + (-*v).exp()));
        s
    }
}

fn relu(v: &mut [f32]) {
    v.iter_mut().for_each(|x| *x = x.max(0.0));
}

/// Depthwise 3 × 3 con el relleno «same» de TF: paso 1 = uno a cada lado; paso 2 = solo abajo
/// y a la derecha. Devuelve la salida y su alto y ancho.
fn depthwise(x: &[f32], alto: usize, ancho: usize, b: &Bloque) -> (Vec<f32>, usize, usize) {
    let c = b.canales;
    let (oa, on, antes) = if b.paso == 1 {
        (alto, ancho, 1isize)
    } else {
        (alto.div_ceil(2), ancho.div_ceil(2), 0)
    };
    let mut y = vec![0f32; oa * on * c];
    for i in 0..oa {
        for j in 0..on {
            let o = &mut y[(i * on + j) * c..][..c];
            o.copy_from_slice(&b.dw_b);
            for ki in 0..3isize {
                let fi = (i * b.paso) as isize + ki - antes;
                if fi < 0 || fi >= alto as isize {
                    continue;
                }
                for kj in 0..3isize {
                    let fj = (j * b.paso) as isize + kj - antes;
                    if fj < 0 || fj >= ancho as isize {
                        continue;
                    }
                    let e = &x[(fi as usize * ancho + fj as usize) * c..][..c];
                    let k = (ki * 3 + kj) as usize;
                    for ((s, v), w) in o.iter_mut().zip(e).zip(b.dw.iter().skip(k).step_by(9)) {
                        *s += v * w;
                    }
                }
            }
            relu(o);
        }
    }
    (y, oa, on)
}

fn pointwise(x: &[f32], puntos: usize, b: &Bloque) -> Vec<f32> {
    let mut y = Vec::with_capacity(puntos * b.salida);
    for _ in 0..puntos {
        y.extend_from_slice(&b.pw_b);
    }
    matmul(x, puntos, b.canales, &b.pw, &mut y);
    relu(&mut y);
    y
}

/// `y[p][o] += Σ_c x[p][c] · w[c][o]` (`y` ya trae el sesgo). Los ceros de `x` (la mitad, tras
/// la ReLU) se saltan.
fn matmul(x: &[f32], puntos: usize, entrada: usize, w: &[f32], y: &mut [f32]) {
    #[cfg(target_arch = "x86_64")]
    {
        if std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma")
        {
            // SAFETY: se acaba de comprobar que la CPU tiene AVX2 y FMA.
            unsafe { matmul_avx2(x, puntos, entrada, w, y) };
            return;
        }
    }
    matmul_comun(x, puntos, entrada, w, y);
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
unsafe fn matmul_avx2(x: &[f32], puntos: usize, entrada: usize, w: &[f32], y: &mut [f32]) {
    matmul_comun(x, puntos, entrada, w, y);
}

#[inline(always)]
fn matmul_comun(x: &[f32], puntos: usize, entrada: usize, w: &[f32], y: &mut [f32]) {
    let salida = y.len() / puntos.max(1);
    for p in 0..puntos {
        let fila = &mut y[p * salida..][..salida];
        for (c, &v) in x[p * entrada..][..entrada].iter().enumerate() {
            if v == 0.0 {
                continue;
            }
            for (s, &k) in fila.iter_mut().zip(&w[c * salida..][..salida]) {
                *s = v.mul_add(k, *s);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Una red pequeña con pesos inventados, del mismo armado que YAMNet.
    fn pesos_de_prueba() -> HashMap<String, Tensor> {
        let mut p = HashMap::new();
        let mut n = 0u32;
        let mut valor = |len: usize| -> Vec<f32> {
            (0..len)
                .map(|_| {
                    n = n.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                    ((n >> 16) % 2000) as f32 / 10_000.0 - 0.1
                })
                .collect()
        };
        let mut poner = |nombre: String, dims: Vec<usize>, valor: &mut dyn FnMut(usize) -> Vec<f32>| {
            let len = dims.iter().product();
            p.insert(nombre, Tensor { datos: valor(len), dims });
        };
        poner("layer1_conv_w".into(), vec![32, 1, 3, 3], &mut valor);
        poner("layer1_conv_b".into(), vec![32], &mut valor);
        let salidas = [64, 128, 128, 256, 256, 512, 512, 512, 512, 512, 512, 1024, 1024];
        let mut c = 32;
        for (i, &s) in salidas.iter().enumerate() {
            let k = i + 2;
            poner(format!("layer{k}_depthwise_conv_w"), vec![c, 1, 3, 3], &mut valor);
            poner(format!("layer{k}_depthwise_conv_b"), vec![c], &mut valor);
            poner(format!("layer{k}_pointwise_conv_w_h"), vec![s, c, 1, 1], &mut valor);
            poner(format!("layer{k}_pointwise_conv_b"), vec![s], &mut valor);
            c = s;
        }
        poner("logits_w_h".into(), vec![1024, CLASES], &mut valor);
        poner("logits_b".into(), vec![CLASES], &mut valor);
        p
    }

    #[test]
    fn arma_la_red_y_da_probabilidades() {
        let red = Red::desde_pesos(&pesos_de_prueba()).unwrap();
        let parche: Vec<f32> = (0..CUADROS * BANDAS).map(|i| ((i % 13) as f32 - 6.0) / 3.0).collect();
        let s = red.puntajes(&parche);
        assert_eq!(s.len(), CLASES);
        assert!(s.iter().all(|v| (0.0..=1.0).contains(v)));
        // Lo mismo dos veces (sin estado escondido).
        assert_eq!(s, red.puntajes(&parche));
    }

    #[test]
    fn sin_un_peso_o_con_otra_forma_da_error() {
        let mut p = pesos_de_prueba();
        p.remove("layer7_pointwise_conv_b");
        assert!(Red::desde_pesos(&p).is_err());
        let mut p = pesos_de_prueba();
        p.get_mut("logits_b").unwrap().dims = vec![520];
        assert!(Red::desde_pesos(&p).is_err());
    }

    #[test]
    fn el_producto_rapido_da_lo_mismo_que_el_comun() {
        let (puntos, entrada, salida) = (5, 37, 70);
        let x: Vec<f32> = (0..puntos * entrada).map(|i| ((i * 31) % 17) as f32 - 8.0).collect();
        let w: Vec<f32> = (0..entrada * salida).map(|i| ((i * 7) % 11) as f32 / 10.0 - 0.5).collect();
        let mut a = vec![0.25f32; puntos * salida];
        let mut b = a.clone();
        matmul(&x, puntos, entrada, &w, &mut a);
        matmul_comun(&x, puntos, entrada, &w, &mut b);
        for (u, v) in a.iter().zip(&b) {
            assert!((u - v).abs() < 1e-3, "{u} vs {v}");
        }
    }
}
