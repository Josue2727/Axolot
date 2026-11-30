//! Lo que una extensión muestra en el stream (fase 3): el estado de sus comandos del menú y los
//! valores de sus widgets del HUD. Lo que se ve (el nombre, el ícono, el tipo) lo declara el
//! manifiesto y lo dibuja la app; la extensión solo cambia esto, con las funciones de `menu` y
//! `hud` del mundo 0.2, y siempre dentro de los límites de aquí.

use std::time::Duration;

/// Largo del texto a la derecha de la fila de un comando (`menu.poner-valor`).
pub const MAX_VALOR_COMANDO: usize = 24;
/// Largo del texto de un widget `texto` (`hud.poner-texto`).
pub const MAX_TEXTO_WIDGET: usize = 32;
/// Cada cuánto vuelve a leer la app los valores de los widgets, como mucho (4 veces por segundo:
/// si cambian más rápido, se ve el último).
pub const REFRESCO_HUD: Duration = Duration::from_millis(250);
/// Cuántos widgets se ven a la vez en el HUD, entre todas las extensiones (los de más se
/// ignoran, en el orden de la lista de extensiones).
pub const MAX_WIDGETS_HUD: usize = 8;
/// Cuántos comandos de extensiones salen en el menú del stream, entre todas.
pub const MAX_COMANDOS_MENU: usize = 16;

/// Cómo está un comando. Lo de entrada: sin valor y se puede usar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EstadoComando {
    pub valor: String,
    pub activo: bool,
}

impl Default for EstadoComando {
    fn default() -> Self {
        EstadoComando { valor: String::new(), activo: true }
    }
}

/// El valor de un widget visible.
#[derive(Debug, Clone, PartialEq)]
pub enum ValorWidget {
    Texto(String),
    /// Ya acotado a lo que puede mostrar su widget.
    Numero(f64),
}

/// Lo que muestra una extensión: solo los comandos que no están como de entrada y los widgets
/// visibles.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Panel {
    pub comandos: std::collections::BTreeMap<String, EstadoComando>,
    pub widgets: std::collections::BTreeMap<String, ValorWidget>,
}

impl Panel {
    /// Cómo está el comando `id`.
    pub fn comando(&self, id: &str) -> EstadoComando {
        self.comandos.get(id).cloned().unwrap_or_default()
    }

    /// Sin los comandos que quedaron como de entrada (así dos paneles que muestran lo mismo son
    /// iguales).
    pub(crate) fn sin_lo_de_entrada(&mut self) {
        self.comandos.retain(|_, e| *e != EstadoComando::default());
    }
}

/// Un número como lo muestra un widget: con `decimales` y su `unidad` (`3 clips`, `12.5 %`).
pub fn formatear(n: f64, decimales: u8, unidad: &str) -> String {
    let n = if n == 0.0 { 0.0 } else { n }; // sin «-0»
    let numero = format!("{n:.*}", usize::from(decimales));
    // `-0` también al redondear (-0.4 con 0 decimales).
    let numero = match numero.strip_prefix('-') {
        Some(resto) if resto.chars().all(|c| c == '0' || c == '.') => resto.to_owned(),
        _ => numero,
    };
    if unidad.is_empty() {
        numero
    } else {
        format!("{numero} {unidad}")
    }
}

/// Qué parte de una barra de `min` a `max` llena `v` (de 0 a 1).
pub fn fraccion(v: f64, min: f64, max: f64) -> f32 {
    if !(v.is_finite() && min.is_finite() && max.is_finite()) || max <= min {
        return 0.0;
    }
    (((v - min) / (max - min)).clamp(0.0, 1.0)) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeros_del_hud() {
        assert_eq!(formatear(3.0, 0, "clips"), "3 clips");
        assert_eq!(formatear(12.345, 1, "%"), "12.3 %");
        assert_eq!(formatear(-0.4, 0, ""), "0");
        assert_eq!(formatear(-0.0, 2, ""), "0.00");
        assert_eq!(formatear(-2.0, 0, ""), "-2");
        assert_eq!(formatear(1e12, 0, "").len(), 13);
        assert_eq!(fraccion(5.0, 0.0, 10.0), 0.5);
        assert_eq!(fraccion(50.0, 0.0, 10.0), 1.0);
        assert_eq!(fraccion(-5.0, 0.0, 10.0), 0.0);
        assert_eq!(fraccion(f64::NAN, 0.0, 10.0), 0.0);
        assert_eq!(fraccion(1.0, 1.0, 1.0), 0.0);
    }

    #[test]
    fn comandos_de_entrada() {
        let p = Panel::default();
        assert_eq!(p.comando("x"), EstadoComando { valor: String::new(), activo: true });
    }
}
