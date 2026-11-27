//! Servidor HTTP falso para las pruebas: escucha en 127.0.0.1, guarda cada pedido y contesta
//! lo que diga la prueba. Así se prueban los pedidos a Microsoft y a la consola sin red.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

/// Un pedido que llegó al servidor.
#[derive(Debug, Clone)]
pub struct Pedido {
    pub metodo: String,
    /// Ruta con la consulta, como `/opStatus` o `/v5/sessions/home/play`.
    pub ruta: String,
    cabeceras: Vec<(String, String)>,
    pub cuerpo: String,
}

impl Pedido {
    /// Una cabecera, sin importar mayúsculas.
    pub fn cabecera(&self, nombre: &str) -> Option<&str> {
        self.cabeceras
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(nombre))
            .map(|(_, v)| v.as_str())
    }

    /// El cuerpo como JSON (`Null` si no lo es).
    pub fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.cuerpo).unwrap_or_default()
    }
}

type Responder = Box<dyn FnMut(&Pedido) -> (u16, String) + Send>;

pub struct Servidor {
    /// `http://127.0.0.1:<puerto>`, sin `/` al final.
    pub url: String,
    pedidos: Arc<Mutex<Vec<Pedido>>>,
    parar: Arc<AtomicBool>,
    hilo: Option<JoinHandle<()>>,
}

impl Servidor {
    /// Arranca el servidor; `responder` decide el código y el cuerpo de cada respuesta.
    pub fn nuevo(responder: impl FnMut(&Pedido) -> (u16, String) + Send + 'static) -> Self {
        let escucha = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", escucha.local_addr().unwrap());
        let pedidos = Arc::new(Mutex::new(Vec::new()));
        let parar = Arc::new(AtomicBool::new(false));
        let mut responder: Responder = Box::new(responder);
        let hilo = {
            let pedidos = Arc::clone(&pedidos);
            let parar = Arc::clone(&parar);
            std::thread::spawn(move || {
                for conexion in escucha.incoming() {
                    if parar.load(Ordering::SeqCst) {
                        break;
                    }
                    let Ok(conexion) = conexion else { continue };
                    if let Some(pedido) = leer(&conexion) {
                        let (codigo, cuerpo) = responder(&pedido);
                        pedidos.lock().unwrap().push(pedido);
                        contestar(conexion, codigo, &cuerpo);
                    }
                }
            })
        };
        Servidor {
            url,
            pedidos,
            parar,
            hilo: Some(hilo),
        }
    }

    /// Los pedidos que llegaron hasta ahora, en orden.
    pub fn pedidos(&self) -> Vec<Pedido> {
        self.pedidos.lock().unwrap().clone()
    }
}

impl Drop for Servidor {
    fn drop(&mut self) {
        self.parar.store(true, Ordering::SeqCst);
        // Despierta el `accept` para que el hilo vea `parar`.
        let _ = TcpStream::connect(self.url.trim_start_matches("http://"));
        if let Some(hilo) = self.hilo.take() {
            let _ = hilo.join();
        }
    }
}

fn leer(conexion: &TcpStream) -> Option<Pedido> {
    conexion
        .set_read_timeout(Some(Duration::from_secs(5)))
        .ok()?;
    let mut lector = BufReader::new(conexion);
    let mut linea = String::new();
    lector.read_line(&mut linea).ok()?;
    let mut partes = linea.split_whitespace();
    let metodo = partes.next()?.to_owned();
    let ruta = partes.next()?.to_owned();
    let mut cabeceras = Vec::new();
    loop {
        let mut l = String::new();
        lector.read_line(&mut l).ok()?;
        let l = l.trim_end();
        if l.is_empty() {
            break;
        }
        if let Some((n, v)) = l.split_once(':') {
            cabeceras.push((n.trim().to_owned(), v.trim().to_owned()));
        }
    }
    let largo = cabeceras
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.parse().ok())
        .unwrap_or(0);
    let mut cuerpo = vec![0u8; largo];
    lector.read_exact(&mut cuerpo).ok()?;
    Some(Pedido {
        metodo,
        ruta,
        cabeceras,
        cuerpo: String::from_utf8_lossy(&cuerpo).into_owned(),
    })
}

fn contestar(mut conexion: TcpStream, codigo: u16, cuerpo: &str) {
    let respuesta = format!(
        "HTTP/1.1 {codigo} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{cuerpo}",
        cuerpo.len()
    );
    let _ = conexion.write_all(respuesta.as_bytes());
    let _ = conexion.flush();
}
