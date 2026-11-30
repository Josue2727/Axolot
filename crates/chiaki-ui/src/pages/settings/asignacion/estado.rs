//! Estado de la pantalla «Configurar controles…», sin gpui (se prueba aparte).
//!
//! Lo que se toca aquí es una copia de trabajo de la asignación del dispositivo elegido
//! ([`Mapa`]); quien llama ([`super`]) la guarda en los ajustes después de cada cambio, así
//! que todo vale enseguida, como el resto de Ajustes.

use std::collections::{HashSet, VecDeque};
use std::time::{Duration, Instant};

use chiaki_core::controller::{
    ControllerState, BUTTON_CROSS, BUTTON_DPAD_DOWN, BUTTON_DPAD_LEFT, BUTTON_DPAD_RIGHT,
    BUTTON_DPAD_UP, BUTTON_MOON,
};
use chiaki_input::asignacion::{
    self as a, Captura, Capturado, Espera, Fuente, MapaMando, MapaTeclado, NombreInvalido, Palanca,
    Resolver,
};
use chiaki_input::keyboard::Key;
use chiaki_input::{DeviceId, GamepadDeviceInfo};
use chiaki_settings::settings::{PerfilEntrada, TIPO_MANDO, TIPO_TECLADO};

/// Tiempo para apretar algo al capturar (se ve la cuenta atrás).
pub(crate) const CUENTA: Duration = Duration::from_secs(5);
/// Con el mando, ○ cierra la pantalla solo si se mantiene este tiempo (apretarlo y soltarlo es
/// probar el botón).
pub(crate) const MANTENER_SALIR: Duration = Duration::from_millis(700);
/// Una tecla que llega con un botón del mando apretado (o recién soltado) viene de la
/// navegación con el mando, no del teclado.
pub(crate) const GUARDA_MANDO: Duration = Duration::from_millis(250);
/// Cuánto vibra la prueba.
pub(crate) const VIBRACION: Duration = Duration::from_millis(600);
/// Cuánto se ve un aviso.
pub(crate) const AVISO: Duration = Duration::from_secs(4);
/// Paso de los ajustes de palanca con el teclado o la cruceta.
pub(crate) const PASO_ZONA: u8 = 1;
pub(crate) const PASO_RANGO: u8 = 5;
/// Cuánto hay que torcer la palanca izquierda para moverse por la pantalla (de 32 767).
const UMBRAL_NAVEGAR: i16 = 16_000;

/// Lo que pide el mando para moverse por la pantalla (como las flechas y Enter).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Paso {
    Arriba,
    Abajo,
    Izquierda,
    Derecha,
    Aceptar,
}

const BOTONES_NAVEGAR: [(u32, Paso); 5] = [
    (BUTTON_DPAD_UP, Paso::Arriba),
    (BUTTON_DPAD_DOWN, Paso::Abajo),
    (BUTTON_DPAD_LEFT, Paso::Izquierda),
    (BUTTON_DPAD_RIGHT, Paso::Derecha),
    (BUTTON_CROSS, Paso::Aceptar),
];

/// Hacia dónde apunta la palanca izquierda (`None` cerca del centro).
fn direccion_palanca(s: &ControllerState) -> Option<Paso> {
    let (x, y) = (s.left_x, s.left_y);
    if x.unsigned_abs() < UMBRAL_NAVEGAR.unsigned_abs()
        && y.unsigned_abs() < UMBRAL_NAVEGAR.unsigned_abs()
    {
        return None;
    }
    Some(if x.unsigned_abs() >= y.unsigned_abs() {
        if x < 0 {
            Paso::Izquierda
        } else {
            Paso::Derecha
        }
    } else if y < 0 {
        // Como en SDL: arriba es negativo.
        Paso::Arriba
    } else {
        Paso::Abajo
    })
}

/// El dispositivo elegido.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Sel {
    Teclado,
    Mando(DeviceId),
}

/// Lo que se le asigna a un destino.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Entrada {
    Tecla(Key),
    Fuente(Fuente),
}

/// La asignación del dispositivo elegido.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Mapa {
    Teclado(MapaTeclado),
    Mando { clave: String, mapa: MapaMando },
}

impl Mapa {
    pub(crate) fn tipo(&self) -> &'static str {
        match self {
            Mapa::Teclado(_) => TIPO_TECLADO,
            Mapa::Mando { .. } => TIPO_MANDO,
        }
    }

    pub(crate) fn entrada(&self, destino: u32) -> Option<Entrada> {
        match self {
            Mapa::Teclado(m) => m.entrada(destino).map(Entrada::Tecla),
            Mapa::Mando { mapa, .. } => mapa.fuentes.entrada(destino).map(Entrada::Fuente),
        }
    }

    /// Otros destinos que ya usan `entrada`.
    pub(crate) fn conflictos(&self, destino: u32, entrada: Entrada) -> Vec<u32> {
        match (self, entrada) {
            (Mapa::Teclado(m), Entrada::Tecla(k)) => m.conflictos(destino, k),
            (Mapa::Mando { mapa, .. }, Entrada::Fuente(f)) => mapa.fuentes.conflictos(destino, f),
            _ => Vec::new(),
        }
    }

    /// Asigna (o quita con `None`). Una entrada del otro tipo no hace nada.
    pub(crate) fn asignar(&mut self, destino: u32, entrada: Option<Entrada>, r: Resolver) {
        match (self, entrada) {
            (Mapa::Teclado(m), None) => {
                m.asignar(destino, None, r);
            }
            (Mapa::Teclado(m), Some(Entrada::Tecla(k))) => {
                m.asignar(destino, Some(k), r);
            }
            (Mapa::Mando { mapa, .. }, None) => {
                mapa.fuentes.asignar(destino, None, r);
            }
            (Mapa::Mando { mapa, .. }, Some(Entrada::Fuente(f))) => {
                mapa.fuentes.asignar(destino, Some(f), r);
            }
            _ => {}
        }
    }

    /// Todo como viene de fábrica.
    pub(crate) fn de_fabrica(&mut self) {
        match self {
            Mapa::Teclado(m) => *m = MapaTeclado::de_fabrica(),
            Mapa::Mando { mapa, .. } => *mapa = MapaMando::default(),
        }
    }

    pub(crate) fn es_de_fabrica(&self) -> bool {
        match self {
            Mapa::Teclado(m) => *m == MapaTeclado::de_fabrica(),
            Mapa::Mando { mapa, .. } => mapa.es_por_defecto(),
        }
    }

    /// Para guardar en un perfil.
    pub(crate) fn a_pares(&self) -> Vec<(String, String)> {
        match self {
            Mapa::Teclado(m) => a::DESTINOS
                .iter()
                .filter_map(|d| Some((a::nombre_ini(*d)?.to_owned(), m.valor_ini(*d))))
                .collect(),
            Mapa::Mando { mapa, .. } => mapa.a_pares(),
        }
    }

    /// Lo de un perfil (lo que no trae queda de fábrica).
    pub(crate) fn desde_pares(&mut self, pares: &[(String, String)]) {
        match self {
            Mapa::Teclado(m) => {
                let mut nuevo = MapaTeclado::de_fabrica();
                for (nombre, valor) in pares {
                    if let Some(d) = a::destino_de_nombre(nombre) {
                        nuevo.asignar(d, Key::from_qt_name(valor), Resolver::Mover);
                    }
                }
                *m = nuevo;
            }
            Mapa::Mando { mapa, .. } => *mapa = MapaMando::desde_pares(pares),
        }
    }

    pub(crate) fn mando(&self) -> Option<&MapaMando> {
        match self {
            Mapa::Mando { mapa, .. } => Some(mapa),
            Mapa::Teclado(_) => None,
        }
    }

    pub(crate) fn mando_mut(&mut self) -> Option<&mut MapaMando> {
        match self {
            Mapa::Mando { mapa, .. } => Some(mapa),
            Mapa::Teclado(_) => None,
        }
    }
}

/// Una captura en curso.
#[derive(Clone, Debug)]
pub(crate) struct EnCaptura {
    /// El destino que se está asignando (con `palanca`, la dirección de arriba de esa palanca).
    pub destino: u32,
    /// Los que siguen después (una palanca con el teclado: arriba, abajo, izquierda, derecha).
    pub cola: VecDeque<u32>,
    /// `Some`: se espera una palanca entera del mando para esta.
    pub palanca: Option<Palanca>,
    pub desde: Instant,
    /// `None` con el teclado.
    pub mando: Option<Captura>,
}

impl EnCaptura {
    /// Lo que falta de la cuenta, de 0 a 1.
    pub(crate) fn resto(&self, ahora: Instant) -> f32 {
        let pasado = ahora.saturating_duration_since(self.desde).as_secs_f32();
        (1.0 - pasado / CUENTA.as_secs_f32()).clamp(0.0, 1.0)
    }

    /// Segundos que faltan, redondeados hacia arriba.
    pub(crate) fn segundos(&self, ahora: Instant) -> u64 {
        let pasado = ahora.saturating_duration_since(self.desde);
        CUENTA.saturating_sub(pasado).as_secs_f32().ceil() as u64
    }
}

/// Una entrada que ya usaba otro destino: se pregunta qué hacer.
#[derive(Clone, Debug)]
pub(crate) struct Conflicto {
    pub destino: u32,
    pub entrada: Entrada,
    pub otros: Vec<u32>,
    /// La captura seguía con estos (se retoma al decidir).
    pub cola: VecDeque<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Confirmar {
    Borrar,
    Restablecer,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Nombrando {
    pub texto: String,
    pub error: Option<NombreInvalido>,
}

#[derive(Clone, Debug)]
pub(crate) struct Aviso {
    pub texto: String,
    pub desde: Instant,
    pub malo: bool,
}

/// Lo que se puede elegir con el teclado (o la cruceta).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Foco {
    Cerrar,
    Dispositivo(usize),
    /// 0 = sin perfil; `i + 1` = el perfil `i` de este tipo.
    Perfil(usize),
    Nuevo,
    Guardar,
    Borrar,
    Restablecer,
    Fila(u32),
    Quitar(u32),
    Zona(Palanca),
    Rango(Palanca),
    Invertir(Palanca),
    Vibrar,
    // Las preguntas (tapan lo demás mientras están abiertas).
    Intercambiar,
    Mover,
    Si,
    No,
    NombreListo,
}

/// Qué tiene que hacer quien llama después de [`Pantalla::cuadro`] o de una acción.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Efectos {
    /// La asignación cambió: guardarla y ponerla en uso.
    pub guardar: bool,
    /// Los perfiles cambiaron: guardarlos.
    pub perfiles: bool,
    pub cerrar: bool,
    pub parar_vibracion: bool,
    /// La captura se acabó sin que llegara nada.
    pub vencida: bool,
}

impl Efectos {
    pub(crate) fn sumar(&mut self, o: Efectos) {
        self.guardar |= o.guardar;
        self.perfiles |= o.perfiles;
        self.cerrar |= o.cerrar;
        self.parar_vibracion |= o.parar_vibracion;
        self.vencida |= o.vencida;
    }
}

/// Lo que pasó con una entrada capturada.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Recibido {
    /// Se asignó; `cambiados` son los otros destinos que la soltaron (al intercambiar).
    Asignado { destino: u32 },
    /// Ya era de otro destino: falta decidir.
    Conflicto,
    /// Era la que ya tenía.
    Igual,
}

pub(crate) struct Pantalla {
    pub sel: Sel,
    pub info: Option<GamepadDeviceInfo>,
    pub mapa: Mapa,
    /// Todos los perfiles guardados (de los dos tipos).
    pub perfiles: Vec<PerfilEntrada>,
    /// El perfil elegido para este dispositivo.
    pub perfil: Option<String>,
    pub captura: Option<EnCaptura>,
    pub conflicto: Option<Conflicto>,
    pub confirmar: Option<Confirmar>,
    pub nombrando: Option<Nombrando>,
    pub aviso: Option<Aviso>,
    pub foco: Foco,
    /// Teclas apretadas (vista en vivo del teclado).
    pub teclas: HashSet<Key>,
    /// Lo que lee el mando elegido en este cuadro.
    pub crudo: ControllerState,
    /// La última vez que algún mando tenía un botón apretado.
    pub ultimo_mando: Option<Instant>,
    /// ○ del mando apretado para salir (se cierra si se mantiene).
    pub salir_desde: Option<Instant>,
    pub vibrar_hasta: Option<Instant>,
    /// Zona muerta general de Ajustes (para las palancas sin una propia).
    pub zona_general: u8,
    /// Lo que tenían apretado los mandos en el cuadro anterior (botones y palanca izquierda),
    /// para moverse solo con lo recién apretado. `None` hasta el primer cuadro: lo que ya estaba
    /// apretado al abrir no cuenta.
    pub navegar_antes: Option<(u32, Option<Paso>)>,
}

impl Pantalla {
    pub(crate) fn nueva(sel: Sel, info: Option<GamepadDeviceInfo>, mapa: Mapa) -> Self {
        Self {
            sel,
            info,
            mapa,
            perfiles: Vec::new(),
            perfil: None,
            captura: None,
            conflicto: None,
            confirmar: None,
            nombrando: None,
            aviso: None,
            foco: Foco::Fila(a::DESTINOS[0]),
            teclas: HashSet::new(),
            crudo: ControllerState::default(),
            ultimo_mando: None,
            salir_desde: None,
            vibrar_hasta: None,
            zona_general: 0,
            navegar_antes: None,
        }
    }

    pub(crate) fn es_teclado(&self) -> bool {
        self.sel == Sel::Teclado
    }

    /// Hay una pregunta abierta (conflicto, confirmación o nombre).
    pub(crate) fn pregunta(&self) -> bool {
        self.conflicto.is_some() || self.confirmar.is_some() || self.nombrando.is_some()
    }

    pub(crate) fn avisar(&mut self, texto: impl Into<String>, malo: bool, ahora: Instant) {
        self.aviso = Some(Aviso {
            texto: texto.into(),
            desde: ahora,
            malo,
        });
    }

    // -- Perfiles ------------------------------------------------------------------------

    /// Los perfiles del tipo del dispositivo elegido, en orden.
    pub(crate) fn perfiles_del_tipo(&self) -> Vec<&PerfilEntrada> {
        let tipo = self.mapa.tipo();
        self.perfiles.iter().filter(|p| p.tipo == tipo).collect()
    }

    fn perfil_elegido(&self) -> Option<&PerfilEntrada> {
        let nombre = self.perfil.as_deref()?;
        let tipo = self.mapa.tipo();
        self.perfiles
            .iter()
            .find(|p| p.tipo == tipo && p.nombre == nombre)
    }

    /// La asignación de ahora es distinta de la del perfil elegido.
    pub(crate) fn perfil_modificado(&self) -> bool {
        let Some(p) = self.perfil_elegido() else {
            return false;
        };
        let mut guardado = self.mapa.clone();
        guardado.desde_pares(&p.pares);
        guardado != self.mapa
    }

    /// Elige el perfil `i` de [`Self::perfiles_del_tipo`] (o ninguno) y carga su asignación.
    pub(crate) fn elegir_perfil(&mut self, i: Option<usize>) -> Efectos {
        let Some(i) = i else {
            self.perfil = None;
            return Efectos {
                guardar: true,
                ..Efectos::default()
            };
        };
        let Some(p) = self.perfiles_del_tipo().get(i).map(|p| (*p).clone()) else {
            return Efectos::default();
        };
        self.mapa.desde_pares(&p.pares);
        self.perfil = Some(p.nombre);
        Efectos {
            guardar: true,
            ..Efectos::default()
        }
    }

    /// Un nombre que todavía no se usa («Perfil 1», «Perfil 2»…).
    pub(crate) fn nombre_sugerido(&self, base: &str) -> String {
        (1..)
            .map(|n| format!("{base} {n}"))
            .find(|s| {
                !self
                    .perfiles
                    .iter()
                    .any(|p| p.nombre.to_lowercase() == s.to_lowercase())
            })
            .unwrap_or_else(|| base.to_owned())
    }

    /// Guarda la asignación de ahora como un perfil nuevo con el nombre que se está
    /// escribiendo. Si el nombre no sirve, queda el error y no se cierra.
    pub(crate) fn crear_perfil(&mut self) -> Efectos {
        let Some(n) = self.nombrando.as_mut() else {
            return Efectos::default();
        };
        let existentes: Vec<&str> = self.perfiles.iter().map(|p| p.nombre.as_str()).collect();
        match a::validar_nombre(&n.texto, existentes) {
            Ok(nombre) => {
                self.perfiles.push(PerfilEntrada {
                    nombre: nombre.clone(),
                    tipo: self.mapa.tipo().to_owned(),
                    pares: self.mapa.a_pares(),
                });
                self.perfil = Some(nombre);
                self.nombrando = None;
                Efectos {
                    perfiles: true,
                    guardar: true,
                    ..Efectos::default()
                }
            }
            Err(e) => {
                n.error = Some(e);
                Efectos::default()
            }
        }
    }

    /// Guarda la asignación de ahora en el perfil elegido.
    pub(crate) fn guardar_perfil(&mut self) -> Efectos {
        let pares = self.mapa.a_pares();
        let tipo = self.mapa.tipo();
        let Some(nombre) = self.perfil.clone() else {
            return Efectos::default();
        };
        match self
            .perfiles
            .iter_mut()
            .find(|p| p.tipo == tipo && p.nombre == nombre)
        {
            Some(p) => {
                p.pares = pares;
                Efectos {
                    perfiles: true,
                    ..Efectos::default()
                }
            }
            None => Efectos::default(),
        }
    }

    /// Borra el perfil elegido (la asignación de ahora se queda).
    pub(crate) fn borrar_perfil(&mut self) -> Efectos {
        let tipo = self.mapa.tipo();
        let Some(nombre) = self.perfil.take() else {
            return Efectos::default();
        };
        self.perfiles
            .retain(|p| !(p.tipo == tipo && p.nombre == nombre));
        self.foco = Foco::Perfil(0);
        Efectos {
            perfiles: true,
            guardar: true,
            ..Efectos::default()
        }
    }

    // -- Asignar ---------------------------------------------------------------------------

    /// Empieza a capturar `destino` (o la palanca entera, con `palanca`). Con el teclado, una
    /// palanca se pide dirección por dirección.
    pub(crate) fn capturar(&mut self, destino: u32, palanca: Option<Palanca>, ahora: Instant) {
        self.conflicto = None;
        self.confirmar = None;
        self.nombrando = None;
        let (destino, cola, palanca) = match (palanca, self.es_teclado()) {
            (Some(p), true) => {
                let [arriba, resto @ ..] = p.direcciones();
                (arriba, resto.into_iter().collect(), None)
            }
            (Some(p), false) => (p.direcciones()[0], VecDeque::new(), Some(p)),
            (None, _) => (destino, VecDeque::new(), None),
        };
        self.empezar(destino, cola, palanca, ahora);
    }

    fn empezar(
        &mut self,
        destino: u32,
        cola: VecDeque<u32>,
        palanca: Option<Palanca>,
        ahora: Instant,
    ) {
        let mando = (!self.es_teclado()).then(|| {
            let espera = if palanca.is_some() {
                Espera::Palanca
            } else {
                Espera::Entrada
            };
            Captura::nueva(&self.crudo, espera)
        });
        self.captura = Some(EnCaptura {
            destino,
            cola,
            palanca,
            desde: ahora,
            mando,
        });
        self.foco = Foco::Fila(destino);
    }

    pub(crate) fn cancelar_captura(&mut self) {
        self.captura = None;
    }

    /// Una entrada para la captura en curso.
    pub(crate) fn recibir(&mut self, entrada: Entrada, ahora: Instant) -> (Recibido, Efectos) {
        let Some(c) = self.captura.take() else {
            return (Recibido::Igual, Efectos::default());
        };
        let destino = c.destino;
        if self.mapa.entrada(destino) == Some(entrada) {
            self.seguir(c.cola, ahora);
            return (Recibido::Igual, Efectos::default());
        }
        let otros = self.mapa.conflictos(destino, entrada);
        if !otros.is_empty() {
            self.conflicto = Some(Conflicto {
                destino,
                entrada,
                otros,
                cola: c.cola,
            });
            self.foco = Foco::Intercambiar;
            return (Recibido::Conflicto, Efectos::default());
        }
        self.mapa.asignar(destino, Some(entrada), Resolver::Mover);
        self.seguir(c.cola, ahora);
        (
            Recibido::Asignado { destino },
            Efectos {
                guardar: true,
                ..Efectos::default()
            },
        )
    }

    /// Decide un conflicto (`None` = cancelar: no se asigna).
    pub(crate) fn resolver(&mut self, r: Option<Resolver>, ahora: Instant) -> Efectos {
        let Some(c) = self.conflicto.take() else {
            return Efectos::default();
        };
        self.foco = Foco::Fila(c.destino);
        let Some(r) = r else {
            return Efectos::default();
        };
        self.mapa.asignar(c.destino, Some(c.entrada), r);
        self.seguir(c.cola, ahora);
        Efectos {
            guardar: true,
            ..Efectos::default()
        }
    }

    fn seguir(&mut self, mut cola: VecDeque<u32>, ahora: Instant) {
        if let Some(siguiente) = cola.pop_front() {
            self.empezar(siguiente, cola, None, ahora);
        }
    }

    /// Deja `destino` sin entrada.
    pub(crate) fn quitar(&mut self, destino: u32) -> Efectos {
        if self.mapa.entrada(destino).is_none() {
            return Efectos::default();
        }
        self.mapa.asignar(destino, None, Resolver::Mover);
        Efectos {
            guardar: true,
            ..Efectos::default()
        }
    }

    pub(crate) fn restablecer(&mut self) -> Efectos {
        self.confirmar = None;
        self.mapa.de_fabrica();
        Efectos {
            guardar: true,
            ..Efectos::default()
        }
    }

    // -- Palancas --------------------------------------------------------------------------

    /// Sube o baja la zona muerta propia de una palanca (desde la general si no tenía).
    pub(crate) fn cambiar_zona(&mut self, p: Palanca, subir: bool) -> Efectos {
        let general = self.zona_general;
        let Some(m) = self.mapa.mando_mut() else {
            return Efectos::default();
        };
        let i = p.indice();
        let actual = m.zona_muerta[i].unwrap_or(general);
        let nueva = if subir {
            actual.saturating_add(PASO_ZONA).min(a::ZONA_MAX)
        } else {
            actual.saturating_sub(PASO_ZONA)
        };
        m.zona_muerta[i] = Some(nueva);
        Efectos {
            guardar: true,
            ..Efectos::default()
        }
    }

    /// Pone la zona muerta propia (`None` = la general).
    pub(crate) fn poner_zona(&mut self, p: Palanca, valor: Option<u8>) -> Efectos {
        let Some(m) = self.mapa.mando_mut() else {
            return Efectos::default();
        };
        m.zona_muerta[p.indice()] = valor.map(|v| v.min(a::ZONA_MAX));
        Efectos {
            guardar: true,
            ..Efectos::default()
        }
    }

    pub(crate) fn cambiar_rango(&mut self, p: Palanca, subir: bool) -> Efectos {
        let actual = self
            .mapa
            .mando()
            .map_or(a::RANGO_DEFECTO, |m| m.rango[p.indice()]);
        let nuevo = if subir {
            actual.saturating_add(PASO_RANGO)
        } else {
            actual.saturating_sub(PASO_RANGO)
        };
        self.poner_rango(p, nuevo)
    }

    pub(crate) fn poner_rango(&mut self, p: Palanca, valor: u8) -> Efectos {
        let Some(m) = self.mapa.mando_mut() else {
            return Efectos::default();
        };
        m.rango[p.indice()] = valor.clamp(a::RANGO_MIN, a::RANGO_MAX);
        Efectos {
            guardar: true,
            ..Efectos::default()
        }
    }

    pub(crate) fn invertir(&mut self, p: Palanca) -> Efectos {
        let Some(m) = self.mapa.mando_mut() else {
            return Efectos::default();
        };
        m.invertir_vertical(p);
        Efectos {
            guardar: true,
            ..Efectos::default()
        }
    }

    // -- Cada cuadro -----------------------------------------------------------------------

    /// Lo de cada cuadro: el estado del mando elegido (`crudo`), si algún mando tiene un botón
    /// apretado, la cuenta de la captura, salir manteniendo ○ y el fin de la vibración.
    pub(crate) fn cuadro(
        &mut self,
        crudo: ControllerState,
        algun_boton: bool,
        ahora: Instant,
    ) -> Efectos {
        let mut ef = Efectos::default();
        self.crudo = crudo;
        if algun_boton {
            self.ultimo_mando = Some(ahora);
        }
        if self
            .aviso
            .as_ref()
            .is_some_and(|a| ahora.saturating_duration_since(a.desde) >= AVISO)
        {
            self.aviso = None;
        }
        if let Some(t) = self.vibrar_hasta {
            if ahora >= t {
                self.vibrar_hasta = None;
                ef.parar_vibracion = true;
            }
        }
        if let Some(t) = self.salir_desde {
            if !algun_boton {
                self.salir_desde = None;
            } else if ahora.saturating_duration_since(t) >= MANTENER_SALIR {
                self.salir_desde = None;
                ef.cerrar = true;
            }
        }
        let Some(c) = self.captura.as_mut() else {
            return ef;
        };
        let vencida = ahora.saturating_duration_since(c.desde) >= CUENTA;
        let palanca = c.palanca;
        let hallado = match c.mando.as_mut() {
            Some(m) => m.mirar(&crudo).or_else(|| {
                // Se acabó el tiempo con un botón apretado: vale ese.
                vencida
                    .then(|| m.pendiente())
                    .flatten()
                    .map(Capturado::Fuente)
            }),
            None => None,
        };
        match hallado {
            Some(Capturado::Fuente(f)) => {
                let (_, e) = self.recibir(Entrada::Fuente(f), ahora);
                ef.sumar(e);
            }
            Some(Capturado::Palanca(fuente)) => {
                if let (Some(destino), Some(m)) = (palanca, self.mapa.mando_mut()) {
                    m.asignar_palanca(destino, fuente);
                    ef.guardar = true;
                }
                self.captura = None;
            }
            None if vencida => {
                self.captura = None;
                ef.vencida = true;
            }
            None => {}
        }
        ef
    }

    /// Lo que se acaba de apretar en algún mando para moverse (cruceta, palanca izquierda y ✕).
    /// Con `atender` en falso (en una captura, justo al acabar una o con la ventana detrás) solo
    /// se anota. ○ no es un paso: mantenerlo cierra la pregunta o la pantalla (ver
    /// [`Pantalla::cuadro`]).
    pub(crate) fn pasos_del_mando(
        &mut self,
        mandos: &[ControllerState],
        atender: bool,
        ahora: Instant,
    ) -> Vec<Paso> {
        let botones = mandos.iter().fold(0, |b, s| b | s.buttons);
        let palanca = mandos.iter().find_map(direccion_palanca);
        let antes = self.navegar_antes.replace((botones, palanca));
        if botones & BUTTON_MOON == 0 {
            self.salir_desde = None;
        }
        let Some((botones_antes, palanca_antes)) = antes else {
            return Vec::new();
        };
        if !atender || self.captura.is_some() {
            return Vec::new();
        }
        let nuevos = botones & !botones_antes;
        if nuevos & BUTTON_MOON != 0 {
            self.salir_desde.get_or_insert(ahora);
        }
        let mut pasos: Vec<Paso> = BOTONES_NAVEGAR
            .iter()
            .filter(|(b, _)| nuevos & b != 0)
            .map(|(_, p)| *p)
            .collect();
        if let Some(p) = palanca.filter(|p| Some(*p) != palanca_antes) {
            pasos.push(p);
        }
        pasos
    }

    /// Una tecla viene de la navegación con el mando (hay o hubo hace nada un botón apretado).
    pub(crate) fn tecla_del_mando(&self, ahora: Instant) -> bool {
        self.ultimo_mando
            .is_some_and(|t| ahora.saturating_duration_since(t) <= GUARDA_MANDO)
    }
}

/// El orden de [`Foco`] de la pantalla (Tab, flechas y cruceta): arriba lo general, después la
/// lista y al final los ajustes de las palancas.
pub(crate) fn orden(p: &Pantalla, dispositivos: usize) -> Vec<Foco> {
    if p.conflicto.is_some() {
        return vec![Foco::Intercambiar, Foco::Mover, Foco::No];
    }
    if p.confirmar.is_some() {
        return vec![Foco::No, Foco::Si];
    }
    if p.nombrando.is_some() {
        return vec![Foco::NombreListo, Foco::No];
    }
    let mut v = vec![Foco::Cerrar];
    v.extend((0..dispositivos).map(Foco::Dispositivo));
    v.extend((0..=p.perfiles_del_tipo().len()).map(Foco::Perfil));
    v.extend([Foco::Nuevo, Foco::Guardar, Foco::Borrar, Foco::Restablecer]);
    for d in a::DESTINOS {
        v.push(Foco::Fila(d));
    }
    if !p.es_teclado() {
        for pal in [Palanca::Izq, Palanca::Der] {
            v.extend([Foco::Zona(pal), Foco::Rango(pal), Foco::Invertir(pal)]);
        }
        v.push(Foco::Vibrar);
    }
    v
}

/// El foco siguiente (`paso` = 1) o anterior (`-1`) en `orden`, dando la vuelta. `Quitar(d)`
/// cuenta como su fila.
pub(crate) fn mover(orden: &[Foco], actual: Foco, paso: isize) -> Foco {
    if orden.is_empty() {
        return actual;
    }
    let actual = match actual {
        Foco::Quitar(d) => Foco::Fila(d),
        f => f,
    };
    let n = orden.len() as isize;
    let i = orden
        .iter()
        .position(|f| *f == actual)
        .map_or(-1, |i| i as isize);
    let j = if i < 0 {
        if paso > 0 {
            0
        } else {
            n - 1
        }
    } else {
        (i + paso).rem_euclid(n)
    };
    orden[j as usize]
}

#[cfg(test)]
mod tests {
    use super::*;
    use chiaki_core::controller::{BUTTON_CROSS, BUTTON_DPAD_UP, BUTTON_MOON};
    use chiaki_settings::settings::buttons as ext;

    fn mando() -> Pantalla {
        Pantalla::nueva(
            Sel::Mando(DeviceId::Sdl(1)),
            None,
            Mapa::Mando {
                clave: "045e-028e".into(),
                mapa: MapaMando::default(),
            },
        )
    }

    fn teclado() -> Pantalla {
        Pantalla::nueva(Sel::Teclado, None, Mapa::Teclado(MapaTeclado::de_fabrica()))
    }

    #[test]
    fn captura_de_mando_con_conflicto_e_intercambio() {
        let t0 = Instant::now();
        let mut p = mando();
        p.capturar(ext::CROSS, None, t0);
        // Apretar y soltar ○ (que ya es de ○): pregunta.
        let mut s = ControllerState {
            buttons: BUTTON_MOON,
            ..ControllerState::default()
        };
        assert_eq!(p.cuadro(s, true, t0), Efectos::default());
        s.buttons = 0;
        assert!(!p.cuadro(s, false, t0).guardar);
        assert!(p.conflicto.is_some());
        assert_eq!(p.foco, Foco::Intercambiar);
        assert_eq!(orden(&p, 1), [Foco::Intercambiar, Foco::Mover, Foco::No]);
        let ef = p.resolver(Some(Resolver::Intercambiar), t0);
        assert!(ef.guardar);
        assert_eq!(
            p.mapa.entrada(ext::CROSS),
            Some(Entrada::Fuente(Fuente::Boton(BUTTON_MOON)))
        );
        assert_eq!(
            p.mapa.entrada(ext::MOON),
            Some(Entrada::Fuente(Fuente::Boton(BUTTON_CROSS)))
        );
        assert_eq!(p.foco, Foco::Fila(ext::CROSS));
    }

    #[test]
    fn la_cuenta_se_acaba_sin_cambiar_nada() {
        let t0 = Instant::now();
        let mut p = mando();
        p.capturar(ext::CROSS, None, t0);
        let c = p.captura.as_ref().unwrap();
        assert_eq!(c.segundos(t0), 5);
        assert_eq!(c.segundos(t0 + Duration::from_millis(4100)), 1);
        let ef = p.cuadro(ControllerState::default(), false, t0 + CUENTA);
        assert_eq!(
            ef,
            Efectos {
                vencida: true,
                ..Efectos::default()
            }
        );
        assert!(p.captura.is_none());
        assert!(p.mapa.es_de_fabrica());
    }

    #[test]
    fn al_acabarse_vale_el_boton_que_se_mantiene() {
        let t0 = Instant::now();
        let mut p = mando();
        p.capturar(ext::PYRAMID, None, t0);
        let s = ControllerState {
            buttons: BUTTON_DPAD_UP,
            ..ControllerState::default()
        };
        p.cuadro(s, true, t0);
        // Sigue apretada al acabarse la cuenta: vale. Es de la cruceta arriba, así que pregunta.
        p.cuadro(s, true, t0 + CUENTA);
        assert!(p.captura.is_none());
        assert_eq!(
            p.conflicto.as_ref().map(|c| c.otros.clone()),
            Some(vec![ext::DPAD_UP])
        );
        p.resolver(Some(Resolver::Mover), t0 + CUENTA);
        assert_eq!(
            p.mapa.entrada(ext::PYRAMID),
            Some(Entrada::Fuente(Fuente::Boton(BUTTON_DPAD_UP)))
        );
        assert_eq!(p.mapa.entrada(ext::DPAD_UP), None);
    }

    #[test]
    fn palanca_con_teclado_va_por_direcciones() {
        let t0 = Instant::now();
        let mut p = teclado();
        p.capturar(0, Some(Palanca::Izq), t0);
        let [arriba, abajo, izq, der] = Palanca::Izq.direcciones();
        assert_eq!(p.captura.as_ref().map(|c| c.destino), Some(arriba));
        for (d, k) in [
            (arriba, Key::I),
            (abajo, Key::K),
            (izq, Key::J),
            (der, Key::L),
        ] {
            assert_eq!(p.captura.as_ref().map(|c| c.destino), Some(d));
            let (r, _) = p.recibir(Entrada::Tecla(k), t0);
            assert_eq!(r, Recibido::Asignado { destino: d });
        }
        assert!(p.captura.is_none());
        assert_eq!(p.mapa.entrada(izq), Some(Entrada::Tecla(Key::J)));
    }

    #[test]
    fn palanca_entera_con_el_mando() {
        let t0 = Instant::now();
        let mut p = mando();
        p.capturar(0, Some(Palanca::Izq), t0);
        let s = ControllerState {
            right_x: 30000,
            ..ControllerState::default()
        };
        let ef = p.cuadro(s, false, t0);
        assert!(ef.guardar);
        assert!(p.captura.is_none());
        let [arriba, ..] = Palanca::Izq.direcciones();
        assert_eq!(
            p.mapa.entrada(arriba),
            Fuente::por_defecto(Palanca::Der.direcciones()[0]).map(Entrada::Fuente)
        );
    }

    #[test]
    fn perfiles_nuevo_modificado_guardar_y_borrar() {
        let t0 = Instant::now();
        let mut p = teclado();
        p.nombrando = Some(Nombrando {
            texto: "  ".into(),
            error: None,
        });
        assert_eq!(p.crear_perfil(), Efectos::default());
        assert_eq!(
            p.nombrando.as_ref().unwrap().error,
            Some(NombreInvalido::Vacio)
        );
        p.nombrando = Some(Nombrando {
            texto: p.nombre_sugerido("Perfil"),
            error: None,
        });
        assert!(p.crear_perfil().perfiles);
        assert_eq!(p.perfil.as_deref(), Some("Perfil 1"));
        assert_eq!(p.nombre_sugerido("Perfil"), "Perfil 2");
        assert!(!p.perfil_modificado());
        p.capturar(ext::CROSS, None, t0);
        p.recibir(Entrada::Tecla(Key::Space), t0);
        assert!(p.perfil_modificado());
        assert!(p.guardar_perfil().perfiles);
        assert!(!p.perfil_modificado());
        // Otro tipo no ve los perfiles del teclado.
        let mut m = mando();
        m.perfiles = p.perfiles.clone();
        assert!(m.perfiles_del_tipo().is_empty());
        // Volver a fábrica y cargar el perfil.
        p.restablecer();
        assert!(p.perfil_modificado());
        p.elegir_perfil(Some(0));
        assert_eq!(p.mapa.entrada(ext::CROSS), Some(Entrada::Tecla(Key::Space)));
        assert!(p.borrar_perfil().perfiles);
        assert!(p.perfiles.is_empty());
        assert_eq!(p.perfil, None);
    }

    #[test]
    fn zona_y_recorrido_por_palanca() {
        let mut p = mando();
        p.zona_general = 10;
        p.cambiar_zona(Palanca::Izq, true);
        assert_eq!(p.mapa.mando().unwrap().zona_muerta, [Some(11), None]);
        for _ in 0..120 {
            p.cambiar_zona(Palanca::Izq, true);
        }
        assert_eq!(p.mapa.mando().unwrap().zona_muerta[0], Some(a::ZONA_MAX));
        p.poner_zona(Palanca::Izq, None);
        for _ in 0..40 {
            p.cambiar_rango(Palanca::Der, false);
        }
        assert_eq!(p.mapa.mando().unwrap().rango[1], a::RANGO_MIN);
        // Con el teclado no hay palancas que ajustar.
        let mut t = teclado();
        assert_eq!(t.cambiar_zona(Palanca::Izq, true), Efectos::default());
    }

    #[test]
    fn salir_manteniendo_y_guarda_del_mando() {
        let t0 = Instant::now();
        let mut p = mando();
        p.cuadro(ControllerState::default(), true, t0);
        assert!(p.tecla_del_mando(t0 + Duration::from_millis(100)));
        assert!(!p.tecla_del_mando(t0 + Duration::from_secs(1)));
        // Apretar y soltar ○ no cierra.
        p.salir_desde = Some(t0);
        assert!(!p.cuadro(ControllerState::default(), false, t0).cerrar);
        assert_eq!(p.salir_desde, None);
        // Mantenerlo sí.
        p.salir_desde = Some(t0);
        assert!(!p.cuadro(ControllerState::default(), true, t0).cerrar);
        assert!(
            p.cuadro(ControllerState::default(), true, t0 + MANTENER_SALIR)
                .cerrar
        );
    }

    /// Con el mando: solo cuenta lo recién apretado, lo que ya estaba al abrir no, y en una
    /// captura el mando es para asignar.
    #[test]
    fn moverse_con_el_mando() {
        let t0 = Instant::now();
        let con = |botones: u32, left_y: i16| ControllerState {
            buttons: botones,
            left_y,
            ..ControllerState::default()
        };
        let mut p = mando();
        // ✕ apretado al abrir (el que abrió la pantalla): no cuenta.
        assert!(p
            .pasos_del_mando(&[con(BUTTON_CROSS, 0)], true, t0)
            .is_empty());
        assert!(p
            .pasos_del_mando(&[con(BUTTON_CROSS, 0)], true, t0)
            .is_empty());
        assert!(p.pasos_del_mando(&[con(0, 0)], true, t0).is_empty());
        // Cruceta en un mando, palanca en otro.
        assert_eq!(
            p.pasos_del_mando(&[con(BUTTON_DPAD_UP, 0)], true, t0),
            vec![Paso::Arriba]
        );
        assert!(p
            .pasos_del_mando(&[con(BUTTON_DPAD_UP, 0)], true, t0)
            .is_empty());
        assert_eq!(
            p.pasos_del_mando(&[con(0, 0), con(0, 30_000)], true, t0),
            vec![Paso::Abajo]
        );
        assert!(p
            .pasos_del_mando(&[con(0, 0), con(0, 30_000)], true, t0)
            .is_empty());
        assert_eq!(
            p.pasos_del_mando(&[con(BUTTON_CROSS, 0)], true, t0),
            vec![Paso::Aceptar]
        );
        // ○ empieza a contar para salir; al soltarlo se olvida.
        assert!(p
            .pasos_del_mando(&[con(BUTTON_MOON, 0)], true, t0)
            .is_empty());
        assert_eq!(p.salir_desde, Some(t0));
        p.pasos_del_mando(&[con(0, 0)], true, t0);
        assert_eq!(p.salir_desde, None);
        // En una captura (o con la ventana detrás) no se mueve nada.
        p.capturar(ext::CROSS, None, t0);
        assert!(p
            .pasos_del_mando(&[con(BUTTON_DPAD_UP, 0)], true, t0)
            .is_empty());
        p.cancelar_captura();
        assert!(p.pasos_del_mando(&[con(0, 0)], true, t0).is_empty());
        assert!(p
            .pasos_del_mando(&[con(BUTTON_DPAD_UP, 0)], false, t0)
            .is_empty());
    }

    #[test]
    fn orden_y_movimiento() {
        let p = mando();
        let o = orden(&p, 2);
        assert_eq!(o[0], Foco::Cerrar);
        assert_eq!(o[1], Foco::Dispositivo(0));
        assert_eq!(*o.last().unwrap(), Foco::Vibrar);
        assert_eq!(mover(&o, Foco::Cerrar, -1), Foco::Vibrar);
        assert_eq!(
            mover(&o, Foco::Quitar(a::DESTINOS[0]), 1),
            Foco::Fila(a::DESTINOS[1])
        );
        assert_eq!(mover(&o, Foco::Si, 1), Foco::Cerrar);
        let t = teclado();
        assert!(!orden(&t, 0).contains(&Foco::Vibrar));
    }
}
