//! El instalador con los diálogos de Windows (TaskDialog): con `--clasico`, con un lector de
//! pantalla (los lee bien) o si la ventana no puede abrirse.

use std::path::Path;

use chiaki_i18n::t;
use windows::Win32::UI::WindowsAndMessaging::IDCANCEL;

use crate::dialogo::{self, Dialogo, Icono};
use crate::flujo::{self, ComoAdministrador, Eleccion, Plan};
use crate::sistema::{self, Alcance};
use crate::{instalar as archivos, obs, titulo};

const BOTON_SI: i32 = 100;
const BOTON_ABRIR: i32 = 101;
const BOTON_CON_OBS: i32 = 102;
const BOTON_DESCARGA: i32 = 103;
const BOTON_YO: i32 = 104;
const BOTON_TODOS: i32 = 105;

/// Para quién (solo si no está instalado ya en un modo). `None`: se canceló.
fn elegir_alcance(titulo: &str, plan: &Plan) -> Option<Alcance> {
    if plan.alcance_fijo {
        return Some(plan.alcance);
    }
    let yo = format!("{}\n{}", t!("setup.scope_me"), t!("setup.scope_me_note"));
    let todos = format!("{}\n{}", t!("setup.scope_all"), t!("setup.scope_all_note"));
    let r = dialogo::mostrar(&Dialogo {
        titulo,
        encabezado: t!("setup.install_heading"),
        cuerpo: t!("setup.scope_heading"),
        icono: Icono::App,
        botones: &[(BOTON_YO, yo.as_str()), (BOTON_TODOS, todos.as_str())],
        enlaces: true,
        cancelar: true,
        por_defecto: if plan.alcance == Alcance::Todos {
            BOTON_TODOS
        } else {
            BOTON_YO
        },
        casilla: None,
    });
    match r.boton {
        BOTON_YO => Some(Alcance::Usuario),
        BOTON_TODOS => Some(Alcance::Todos),
        _ => None,
    }
}

/// El texto del diálogo de instalar: la carpeta, el modo y los avisos.
pub fn cuerpo_instalar(plan: &Plan, alcance: Alcance, carpeta: &str) -> String {
    let mut c = match (&plan.anterior, alcance) {
        (Some(v), _) => format!(
            "{}\n\n{}:\n{carpeta}",
            t!("setup.update_body", old = v, new = crate::VERSION),
            t!("setup.folder_label")
        ),
        (None, Alcance::Usuario) => t!("setup.install_body", folder = carpeta),
        (None, Alcance::Todos) => format!(
            "{}:\n{carpeta}\n\n{}",
            t!("setup.folder_label"),
            t!("setup.scope_all_note")
        ),
    };
    if plan.msi.is_some() {
        c.push_str("\n\n");
        c.push_str(t!("setup.msi_note"));
    }
    if plan.abierto {
        c.push_str("\n\n");
        c.push_str(t!("setup.running_note"));
    }
    c
}

/// Instala con diálogos. Devuelve el código de salida.
pub fn instalar(exe: &Path, plan: Plan, sin_accesos: bool, sin_registro: bool) -> i32 {
    let titulo = titulo();
    loop {
        let Some(alcance) = elegir_alcance(&titulo, &plan) else {
            return 1;
        };
        let destino = plan.destino_para(alcance);
        let carpeta = destino.display().to_string();
        // Sin OBS: dos enlaces grandes, «Instalar Axolot» y «Instalar Axolot y OBS Studio».
        let ofrecer_obs = !obs::instalado();
        let con_obs_texto = format!(
            "{}\n{}",
            t!("setup.install_with_obs"),
            t!("setup.install_with_obs_note")
        );
        let con_obs_botones = [
            (BOTON_SI, t!("setup.install_only")),
            (BOTON_CON_OBS, con_obs_texto.as_str()),
        ];
        let boton = if plan.anterior.is_some() {
            t!("setup.update")
        } else {
            t!("setup.install")
        };
        let solo_boton = [(BOTON_SI, boton)];
        let r = dialogo::mostrar(&Dialogo {
            titulo: &titulo,
            encabezado: if plan.anterior.is_some() {
                t!("setup.update_heading")
            } else {
                t!("setup.install_heading")
            },
            cuerpo: &cuerpo_instalar(&plan, alcance, &carpeta),
            icono: Icono::App,
            botones: if ofrecer_obs {
                &con_obs_botones
            } else {
                &solo_boton
            },
            enlaces: ofrecer_obs,
            cancelar: true,
            por_defecto: BOTON_SI,
            casilla: Some((t!("setup.desktop"), plan.escritorio)),
        });
        if r.boton != BOTON_SI && r.boton != BOTON_CON_OBS {
            return 1;
        }
        let con_obs = r.boton == BOTON_CON_OBS;
        let eleccion = Eleccion {
            alcance,
            destino: destino.clone(),
            escritorio: Some(r.casilla),
            sin_accesos,
            sin_registro,
        };
        let (exe2, e2, msi) = (exe.to_path_buf(), eleccion.clone(), plan.msi.clone());
        let resultado = dialogo::con_avance(
            &titulo,
            t!("setup.installing_heading"),
            &t!("setup.installing_body", folder = carpeta),
            false,
            move |a| {
                if e2.alcance == Alcance::Todos && !sistema::elevado() {
                    flujo::instalar_como_administrador(&e2, &a.trabajo, None)
                } else {
                    flujo::instalar_todo(&exe2, &e2, msi.as_ref(), &a.trabajo)
                        .map(ComoAdministrador::Hecho)
                }
            },
        );
        let en_uso = match resultado {
            Ok(ComoAdministrador::Hecho(en_uso)) => en_uso,
            Ok(ComoAdministrador::SinPermiso) => {
                dialogo::avisar(
                    &titulo,
                    t!("setup.no_permission_heading"),
                    t!("setup.no_permission_body"),
                    Icono::Aviso,
                    t!("setup.close"),
                );
                continue;
            }
            Err(e) => return fallo(t!("setup.failed_heading"), &e),
        };
        let obs_listo = con_obs && instalar_obs(&titulo);
        let mut cuerpo = if r.casilla && !sin_accesos {
            t!("setup.done_body_desktop").to_owned()
        } else {
            t!("setup.done_body").to_owned()
        };
        if obs_listo {
            cuerpo.push_str("\n\n");
            cuerpo.push_str(t!("setup.obs_done"));
        }
        if en_uso {
            cuerpo.push_str("\n\n");
            cuerpo.push_str(t!("setup.was_open"));
        }
        let r = dialogo::mostrar(&Dialogo {
            titulo: &titulo,
            encabezado: t!("setup.done_heading"),
            cuerpo: &cuerpo,
            icono: Icono::App,
            botones: &[
                (BOTON_ABRIR, t!("setup.open")),
                (IDCANCEL.0, t!("setup.close")),
            ],
            enlaces: false,
            cancelar: false,
            por_defecto: BOTON_ABRIR,
            casilla: None,
        });
        if r.boton == BOTON_ABRIR && !en_uso {
            let _ = sistema::abrir_axolot(&destino);
        }
        return 0;
    }
}

/// Instala OBS Studio con su diálogo de espera. Si no se puede, lo explica y ofrece la página
/// oficial. Devuelve si quedó instalado.
fn instalar_obs(titulo: &str) -> bool {
    let r = dialogo::con_avance(
        titulo,
        t!("setup.installing_obs_heading"),
        t!("setup.installing_obs_body"),
        true,
        |_| obs::instalar(),
    );
    let Err(detalle) = r else {
        return true;
    };
    let r = dialogo::mostrar(&Dialogo {
        titulo,
        encabezado: t!("setup.obs_failed_heading"),
        cuerpo: &t!("setup.obs_failed_body", detail = detalle),
        icono: Icono::Aviso,
        botones: &[
            (BOTON_DESCARGA, t!("setup.obs_download")),
            (IDCANCEL.0, t!("setup.obs_skip")),
        ],
        enlaces: false,
        cancelar: false,
        por_defecto: BOTON_DESCARGA,
        casilla: None,
    });
    if r.boton == BOTON_DESCARGA {
        obs::abrir_descarga();
    }
    false
}

/// Error con su diálogo. Devuelve el código de salida.
pub fn fallo(encabezado: &str, detalle: &str) -> i32 {
    dialogo::avisar(
        &titulo(),
        encabezado,
        detalle,
        Icono::Error,
        t!("setup.close"),
    );
    1
}

/// Desinstala con diálogos (para todos ya corre como administrador, ver `main.rs`).
pub fn desinstalar(
    exe: &Path,
    destino: &Path,
    alcance: Alcance,
    sin_accesos: bool,
    sin_registro: bool,
) -> i32 {
    let titulo = titulo();
    let carpeta = destino.display().to_string();
    let para_usuario = alcance == Alcance::Usuario;
    let r = dialogo::mostrar(&Dialogo {
        titulo: &titulo,
        encabezado: t!("setup.uninstall_heading"),
        cuerpo: &t!("setup.uninstall_body", folder = carpeta),
        icono: Icono::Aviso,
        botones: &[(BOTON_SI, t!("setup.uninstall"))],
        enlaces: false,
        cancelar: true,
        por_defecto: IDCANCEL.0,
        // Para todos, los datos son de cada usuario y se quedan.
        casilla: para_usuario.then(|| (t!("setup.delete_data"), false)),
    });
    if r.boton != BOTON_SI {
        return 1;
    }
    let borrar_datos = para_usuario && r.casilla;
    while archivos::axolot_abierto(destino) {
        let r = dialogo::mostrar(&Dialogo {
            titulo: &titulo,
            encabezado: t!("setup.close_axolot_heading"),
            cuerpo: t!("setup.close_axolot_body"),
            icono: Icono::Aviso,
            botones: &[(BOTON_SI, t!("setup.retry"))],
            enlaces: false,
            cancelar: true,
            por_defecto: BOTON_SI,
            casilla: None,
        });
        if r.boton != BOTON_SI {
            return 1;
        }
    }
    let quedan = match flujo::desinstalar_todo(
        destino,
        alcance,
        borrar_datos,
        exe,
        sin_accesos,
        sin_registro,
    ) {
        Ok(q) => q,
        Err(e) => return fallo(t!("setup.uninstall_failed_heading"), &e),
    };
    if quedan.is_empty() {
        dialogo::avisar(
            &titulo,
            t!("setup.uninstalled_heading"),
            &texto_desinstalado(alcance, borrar_datos, destino),
            Icono::Info,
            t!("setup.close"),
        );
        0
    } else {
        let lista: Vec<String> = quedan.iter().map(|q| q.display().to_string()).collect();
        let detalle = format!("could not delete:\n{}", lista.join("\n"));
        fallo(t!("setup.uninstall_failed_heading"), &detalle)
    }
}

/// Lo que se dice al terminar de desinstalar.
pub fn texto_desinstalado(alcance: Alcance, borrar_datos: bool, destino: &Path) -> String {
    match alcance {
        Alcance::Todos => t!(
            "setup.uninstalled_kept",
            folder = flujo::DATOS_DE_CADA_USUARIO
        ),
        Alcance::Usuario if borrar_datos => t!("setup.uninstalled_all").to_owned(),
        Alcance::Usuario => t!(
            "setup.uninstalled_kept",
            folder = destino.join("data").display().to_string()
        ),
    }
}
