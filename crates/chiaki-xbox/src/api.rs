//! API de Xbox Remote Play (`xhome`), como `xbox-xcloud-player/src/apiclient.ts`.
//!
//! Por ahora solo la lista de consolas (`GET /v6/servers/home`). Abrir una sesión
//! (`/v5/sessions/home/play`, `/sdp`, `/ice`, `/keepalive`) llega en la fase 2.

use serde::Deserialize;

use crate::cuenta::TokenStream;
use crate::http;
use crate::{Error, Result};

/// Cabecera `X-MS-Device-Info` de la web de Xbox en Windows. Con `windows` el servidor ofrece
/// 1080p; con `android`, 720p (xbox-xcloud-player `force_1080p`).
pub(crate) const INFO_DISPOSITIVO: &str = concat!(
    r#"{"appInfo":{"env":{"clientAppId":"www.xbox.com","clientAppType":"browser","#,
    r#""clientAppVersion":"21.1.98","clientSdkVersion":"8.5.3","httpEnvironment":"prod","#,
    r#""sdkInstallId":""}},"dev":{"hw":{"make":"Microsoft","model":"unknown","sdktype":"web"},"#,
    r#""os":{"name":"windows","ver":"22631.2715","platform":"desktop"},"#,
    r#""displayInfo":{"dimensions":{"widthInPixels":1920,"heightInPixels":1080},"#,
    r#""pixelDensity":{"dpiX":2,"dpiY":2}},"browser":{"browserName":"chrome","#,
    r#""browserVersion":"119.0"}}}"#
);

/// Si la consola está lista para Remote Play.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Encendido {
    Encendida,
    /// Modo de espera con inicio rápido: Remote Play la puede despertar.
    Reposo,
    Apagada,
    Otro(String),
}

impl Encendido {
    pub(crate) fn de(texto: &str) -> Self {
        match texto {
            "On" => Encendido::Encendida,
            "ConnectedStandby" => Encendido::Reposo,
            "Off" => Encendido::Apagada,
            otro => Encendido::Otro(otro.to_owned()),
        }
    }

    /// El nombre que usa la API (`On`, `ConnectedStandby`, `Off`…), para el log.
    pub fn nombre(&self) -> &str {
        match self {
            Encendido::Encendida => "On",
            Encendido::Reposo => "ConnectedStandby",
            Encendido::Apagada => "Off",
            Encendido::Otro(otro) => otro,
        }
    }
}

/// Una consola de la cuenta.
#[derive(Debug, Clone)]
pub struct Consola {
    pub nombre: String,
    /// `serverId`: con él se abre la sesión.
    pub id: String,
    pub estado: Encendido,
    /// `XboxSeriesX`, `XboxSeriesS`, `XboxOne`, `XboxOneS`, `XboxOneX`…
    pub tipo: String,
    /// La consola avisa que su conexión es por Wi-Fi.
    pub wifi: bool,
}

impl Consola {
    /// Nombre del modelo para mostrar.
    pub fn modelo(&self) -> &str {
        match self.tipo.as_str() {
            "XboxSeriesX" => "Xbox Series X",
            "XboxSeriesS" => "Xbox Series S",
            "XboxOne" => "Xbox One",
            "XboxOneS" => "Xbox One S",
            "XboxOneX" => "Xbox One X",
            otro => otro,
        }
    }
}

/// Las consolas de la cuenta con Remote Play activado.
pub fn consolas(token: &TokenStream) -> Result<Vec<Consola>> {
    let url = format!("{}/v6/servers/home", token.base_uri);
    let autorizacion = format!("Bearer {}", token.gs_token);
    let cabeceras = [
        ("Content-Type", "application/json"),
        ("X-Gssv-Client", "XboxComBrowser"),
        ("X-MS-Device-Info", INFO_DISPOSITIVO),
        ("Authorization", autorizacion.as_str()),
    ];
    let r = http::get(&url, &cabeceras, "console list")?;
    match r.codigo {
        200..=299 => leer_consolas(&r.cuerpo),
        401 | 403 => Err(Error::Vencido),
        _ => Err(r.error()),
    }
}

fn leer_consolas(cuerpo: &str) -> Result<Vec<Consola>> {
    #[derive(Deserialize)]
    struct Lista {
        #[serde(default)]
        results: Vec<Item>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Item {
        device_name: String,
        server_id: String,
        #[serde(default)]
        power_state: String,
        #[serde(default)]
        console_type: String,
        #[serde(default)]
        wireless_warning: bool,
    }

    let lista: Lista = serde_json::from_str(cuerpo).map_err(|e| Error::Formato(e.to_string()))?;
    Ok(lista
        .results
        .into_iter()
        .map(|i| Consola {
            nombre: i.device_name,
            id: i.server_id,
            estado: Encendido::de(&i.power_state),
            tipo: i.console_type,
            wifi: i.wireless_warning,
        })
        .collect())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn lee_la_lista_de_consolas() {
        let lista = leer_consolas(
            r#"{"totalItems":2,"results":[
                {"deviceName":"Sala","serverId":"F4000000000000A1","powerState":"ConnectedStandby","consoleType":"XboxSeriesX","playPath":"","outOfHomeWarning":false,"wirelessWarning":false,"isDevKit":false},
                {"deviceName":"Cuarto","serverId":"F4000000000000B2","powerState":"On","consoleType":"XboxOneS","wirelessWarning":true}
            ],"continuationToken":null}"#,
        )
        .unwrap();
        assert_eq!(lista.len(), 2);
        assert_eq!(lista[0].nombre, "Sala");
        assert_eq!(lista[0].estado, Encendido::Reposo);
        assert_eq!(lista[0].modelo(), "Xbox Series X");
        assert_eq!(lista[1].estado, Encendido::Encendida);
        assert!(lista[1].wifi);
        assert!(
            leer_consolas(r#"{"totalItems":0,"results":[]}"#)
                .unwrap()
                .is_empty()
        );
        assert!(leer_consolas("<html>").is_err());
    }

    #[test]
    fn la_info_de_dispositivo_es_json_valido() {
        let v: serde_json::Value = serde_json::from_str(INFO_DISPOSITIVO).unwrap();
        assert_eq!(v["dev"]["os"]["name"], "windows");
        assert_eq!(v["appInfo"]["env"]["clientAppId"], "www.xbox.com");
    }
}
