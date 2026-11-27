//! Cuenta Microsoft → token de Xbox Remote Play, como `xal-node/src/msal.ts` (Greenlight):
//!
//! 1. código de dispositivo: la persona lo confirma en microsoft.com/link ([`pedir_codigo`],
//!    [`sondear`]); su contraseña nunca pasa por Axolot;
//! 2. token de usuario de Xbox Live con el token de Microsoft ([`token_xbl`]);
//! 3. XSTS para `http://gssv.xboxlive.com/` ([`xsts`]);
//! 4. token de streaming `xhome` con la región de la cuenta ([`token_stream`]);
//! 5. al abrir una sesión, el token de transferencia que pide la consola
//!    ([`token_transferencia`], `login.live.com` como xal-node `getMsalToken`).
//!
//! Microsoft entrega un refresh token nuevo cada vez: hay que guardar siempre el último
//! ([`crate::guardado`]).

use std::fmt;

use serde::Deserialize;
use serde_json::json;

use crate::http::{self, Respuesta, codificar};
use crate::{Error, Result};

/// Id de cliente de la app de Xbox, el mismo que usa Greenlight.
pub const CLIENT_ID: &str = "1f907974-e22b-4810-a9de-d9647380c97e";
const ALCANCE: &str = "xboxlive.signin openid profile offline_access";
const URL_CODIGO: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode";
const URL_TOKEN: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";
const URL_USUARIO: &str = "https://user.auth.xboxlive.com/user/authenticate";
const URL_XSTS: &str = "https://xsts.auth.xboxlive.com/xsts/authorize";
const URL_LIVE: &str = "https://login.live.com/oauth20_token.srf";
const ALCANCE_TRANSFERENCIA: &str =
    "service::http://Passport.NET/purpose::PURPOSE_XBOX_CLOUD_CONSOLE_TRANSFER_TOKEN";
const URL_STREAM_XHOME: &str = "https://xhome.gssv-play-prod.xboxlive.com/v2/login/user";

/// Para el gamertag (`DisplayClaims.xui[0].gtg`).
pub const RP_XBOXLIVE: &str = "http://xboxlive.com";
/// Para el token de streaming.
pub const RP_GSSV: &str = "http://gssv.xboxlive.com/";

/// Cabeceras que manda la web de Xbox a XSTS (copiadas de xal-node).
const CABECERAS_XBL: &[(&str, &str)] = &[
    ("x-xbl-contract-version", "1"),
    ("Cache-Control", "no-cache"),
    ("Origin", "https://www.xbox.com"),
    ("Referer", "https://www.xbox.com/"),
    ("ms-cv", "0"),
    (
        "User-Agent",
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) \
         Chrome/131.0.0.0 Safari/537.36",
    ),
];

/// Código que la persona escribe (o ya trae puesto) en microsoft.com/link. `Debug` no muestra
/// el `device_code`, que sirve para sacar los tokens.
#[derive(Clone, Deserialize)]
pub struct CodigoDispositivo {
    pub user_code: String,
    device_code: String,
    pub verification_uri: String,
    /// Segundos que dura el código.
    pub expires_in: u64,
    /// Segundos entre sondeos.
    #[serde(default = "cinco")]
    pub interval: u64,
}

fn cinco() -> u64 {
    5
}

impl fmt::Debug for CodigoDispositivo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CodigoDispositivo")
            .field("user_code", &self.user_code)
            .field("expires_in", &self.expires_in)
            .finish_non_exhaustive()
    }
}

impl CodigoDispositivo {
    /// microsoft.com/link con el código ya escrito.
    pub fn url_con_codigo(&self) -> String {
        format!(
            "https://www.microsoft.com/link?otc={}",
            codificar(&self.user_code)
        )
    }
}

/// Token de la cuenta Microsoft. `Debug` no muestra los tokens.
#[derive(Clone, Deserialize)]
pub struct TokenUsuario {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: String,
    #[serde(default)]
    pub expires_in: u64,
}

impl fmt::Debug for TokenUsuario {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TokenUsuario")
            .field("expires_in", &self.expires_in)
            .finish_non_exhaustive()
    }
}

/// Resultado de un sondeo del código de dispositivo.
#[derive(Debug)]
pub enum Sondeo {
    /// La persona confirmó el código.
    Listo(TokenUsuario),
    /// Todavía no: volver a preguntar después de `interval` segundos.
    Esperar,
    /// Microsoft pide preguntar más despacio (sumar 5 s al intervalo).
    MasLento,
}

/// Token de Xbox Live (de usuario o XSTS). `Debug` no muestra el token.
#[derive(Clone, Deserialize)]
pub struct Xsts {
    #[serde(rename = "Token")]
    pub token: String,
    #[serde(rename = "NotAfter", default)]
    pub vence: String,
    #[serde(rename = "DisplayClaims", default)]
    reclamos: Reclamos,
}

#[derive(Clone, Default, Deserialize)]
struct Reclamos {
    #[serde(default)]
    xui: Vec<Usuario>,
}

#[derive(Clone, Default, Deserialize)]
struct Usuario {
    #[serde(default)]
    uhs: String,
    #[serde(default)]
    gtg: String,
}

impl Xsts {
    /// El gamertag, si este token lo trae (solo el de [`RP_XBOXLIVE`]).
    pub fn gamertag(&self) -> Option<&str> {
        self.reclamos
            .xui
            .first()
            .map(|u| u.gtg.as_str())
            .filter(|g| !g.is_empty())
    }

    /// El hash de usuario (`uhs`), para cabeceras `XBL3.0 x=<uhs>;<token>`.
    pub fn uhs(&self) -> Option<&str> {
        self.reclamos
            .xui
            .first()
            .map(|u| u.uhs.as_str())
            .filter(|u| !u.is_empty())
    }
}

impl fmt::Debug for Xsts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Xsts")
            .field("vence", &self.vence)
            .finish_non_exhaustive()
    }
}

/// Token de Xbox Remote Play y el servidor de la región. `Debug` no muestra el token.
#[derive(Clone)]
pub struct TokenStream {
    pub gs_token: String,
    /// `https://<región>.core.gssv-play-prodxhome.xboxlive.com`, sin `/` al final.
    pub base_uri: String,
    pub region: String,
    pub segundos: u64,
}

impl fmt::Debug for TokenStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TokenStream")
            .field("region", &self.region)
            .field("segundos", &self.segundos)
            .finish_non_exhaustive()
    }
}

/// Paso 1: pide un código de dispositivo.
pub fn pedir_codigo() -> Result<CodigoDispositivo> {
    let cuerpo = format!("client_id={CLIENT_ID}&scope={}", codificar(ALCANCE));
    let r = http::post_form(URL_CODIGO, &cuerpo, "device code")?;
    if !r.ok() {
        return Err(r.error());
    }
    r.json()
}

/// Pregunta una vez si la persona ya confirmó el código.
pub fn sondear(codigo: &CodigoDispositivo) -> Result<Sondeo> {
    let cuerpo = format!(
        "grant_type={}&client_id={CLIENT_ID}&device_code={}",
        codificar("urn:ietf:params:oauth:grant-type:device_code"),
        codificar(&codigo.device_code)
    );
    let r = http::post_form(URL_TOKEN, &cuerpo, "device code poll")?;
    leer_sondeo(&r)
}

/// Cambia el refresh token guardado por tokens nuevos (incluye un refresh token nuevo).
pub fn refrescar(refresh_token: &str) -> Result<TokenUsuario> {
    let cuerpo = format!(
        "client_id={CLIENT_ID}&grant_type=refresh_token&refresh_token={}&scope={}",
        codificar(refresh_token),
        codificar(ALCANCE)
    );
    let r = http::post_form(URL_TOKEN, &cuerpo, "account refresh")?;
    if r.ok() {
        return leer_token(&r);
    }
    match error_oauth(&r).as_deref() {
        Some("invalid_grant" | "interaction_required") => Err(Error::Vencido),
        _ => Err(r.error()),
    }
}

/// Paso 2: token de usuario de Xbox Live.
pub fn token_xbl(access_token: &str) -> Result<Xsts> {
    let cuerpo = json!({
        "Properties": {
            "AuthMethod": "RPS",
            "RpsTicket": format!("d={access_token}"),
            "SiteName": "user.auth.xboxlive.com",
        },
        "RelyingParty": "http://auth.xboxlive.com",
        "TokenType": "JWT",
    });
    let r = http::post_json(URL_USUARIO, CABECERAS_XBL, &cuerpo, "Xbox Live token")?;
    leer_xsts(&r)
}

/// Paso 3: XSTS para `relying_party` ([`RP_GSSV`] o [`RP_XBOXLIVE`]).
pub fn xsts(token_usuario: &Xsts, relying_party: &str) -> Result<Xsts> {
    let cuerpo = json!({
        "Properties": {
            "SandboxId": "RETAIL",
            "UserTokens": [token_usuario.token],
        },
        "RelyingParty": relying_party,
        "TokenType": "JWT",
    });
    let r = http::post_json(URL_XSTS, CABECERAS_XBL, &cuerpo, "XSTS")?;
    leer_xsts(&r)
}

/// Paso 4: token de Xbox Remote Play (`xhome`) con el XSTS de [`RP_GSSV`].
pub fn token_stream(gssv: &Xsts) -> Result<TokenStream> {
    let cuerpo = json!({ "token": gssv.token, "offeringId": "xhome" });
    let cabeceras = [
        ("Cache-Control", "no-store, must-revalidate, no-cache"),
        ("x-gssv-client", "XboxComBrowser"),
    ];
    let r = http::post_json(URL_STREAM_XHOME, &cabeceras, &cuerpo, "Remote Play token")?;
    if !r.ok() {
        return Err(r.error());
    }
    leer_stream(&r.cuerpo)
}

/// Pasos 2–4 juntos, con el token de Microsoft ya refrescado.
pub fn token_stream_de(usuario: &TokenUsuario) -> Result<TokenStream> {
    let xbl = token_xbl(&usuario.access_token)?;
    let gssv = xsts(&xbl, RP_GSSV)?;
    token_stream(&gssv)
}

/// El gamertag de la cuenta (pasos 2 y 3 con [`RP_XBOXLIVE`]).
pub fn gamertag_de(usuario: &TokenUsuario) -> Result<String> {
    let xbl = token_xbl(&usuario.access_token)?;
    let live = xsts(&xbl, RP_XBOXLIVE)?;
    live.gamertag()
        .map(str::to_owned)
        .ok_or_else(|| Error::Formato("XSTS without gamertag".into()))
}

/// Paso 5: token de transferencia (`lpt`) para [`crate::Sesion::conectar`]. Usa el refresh token
/// recién refrescado; el que devuelve `login.live.com` no hace falta guardarlo.
pub fn token_transferencia(refresh_token: &str) -> Result<String> {
    let cuerpo = format!(
        "client_id={CLIENT_ID}&scope={}&grant_type=refresh_token&refresh_token={}",
        codificar(ALCANCE_TRANSFERENCIA),
        codificar(refresh_token)
    );
    let r = http::post_form(URL_LIVE, &cuerpo, "transfer token")?;
    if !r.ok() {
        return match error_oauth(&r).as_deref() {
            Some("invalid_grant" | "interaction_required") => Err(Error::Vencido),
            _ => Err(r.error()),
        };
    }
    #[derive(Deserialize)]
    struct Transferencia {
        access_token: String,
    }
    let t: Transferencia = r.json()?;
    if t.access_token.is_empty() {
        return Err(Error::Formato("transfer token is empty".into()));
    }
    Ok(t.access_token)
}

fn error_oauth(r: &Respuesta) -> Option<String> {
    #[derive(Deserialize)]
    struct ErrorOauth {
        error: String,
    }
    serde_json::from_str::<ErrorOauth>(&r.cuerpo)
        .ok()
        .map(|e| e.error)
}

fn leer_token(r: &Respuesta) -> Result<TokenUsuario> {
    let token: TokenUsuario = r.json()?;
    if token.access_token.is_empty() || token.refresh_token.is_empty() {
        return Err(Error::Formato(
            "token without access or refresh token".into(),
        ));
    }
    Ok(token)
}

fn leer_sondeo(r: &Respuesta) -> Result<Sondeo> {
    if r.ok() {
        return leer_token(r).map(Sondeo::Listo);
    }
    match error_oauth(r).as_deref() {
        Some("authorization_pending") => Ok(Sondeo::Esperar),
        Some("slow_down") => Ok(Sondeo::MasLento),
        Some("authorization_declined" | "access_denied") => Err(Error::Rechazado),
        Some("expired_token" | "bad_verification_code" | "code_expired") => Err(Error::Vencido),
        _ => Err(r.error()),
    }
}

fn leer_xsts(r: &Respuesta) -> Result<Xsts> {
    if r.ok() {
        return r.json();
    }
    #[derive(Deserialize)]
    struct ErrorXsts {
        #[serde(rename = "XErr")]
        xerr: u64,
    }
    match serde_json::from_str::<ErrorXsts>(&r.cuerpo) {
        Ok(e) => Err(Error::Xbox(e.xerr)),
        Err(_) => Err(r.error()),
    }
}

fn leer_stream(cuerpo: &str) -> Result<TokenStream> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Respuesta {
        gs_token: String,
        #[serde(default)]
        duration_in_seconds: u64,
        offering_settings: Oferta,
    }
    #[derive(Deserialize)]
    struct Oferta {
        #[serde(default)]
        regions: Vec<Region>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Region {
        name: String,
        base_uri: String,
        #[serde(default)]
        is_default: bool,
    }

    let r: Respuesta = serde_json::from_str(cuerpo).map_err(|e| Error::Formato(e.to_string()))?;
    let region = r
        .offering_settings
        .regions
        .iter()
        .find(|g| g.is_default)
        .or_else(|| r.offering_settings.regions.first())
        .ok_or_else(|| Error::Formato("stream token without regions".into()))?;
    Ok(TokenStream {
        gs_token: r.gs_token,
        base_uri: region.base_uri.trim_end_matches('/').to_owned(),
        region: region.name.clone(),
        segundos: r.duration_in_seconds,
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn resp(codigo: u16, cuerpo: &str) -> Respuesta {
        Respuesta {
            codigo,
            cuerpo: cuerpo.to_owned(),
        }
    }

    #[test]
    fn el_codigo_va_en_el_enlace() {
        let c: CodigoDispositivo = serde_json::from_str(
            r#"{"user_code":"ABCD1234","device_code":"x","verification_uri":"https://www.microsoft.com/link","expires_in":900,"interval":5,"message":"…"}"#,
        )
        .unwrap();
        assert_eq!(
            c.url_con_codigo(),
            "https://www.microsoft.com/link?otc=ABCD1234"
        );
        assert_eq!((c.expires_in, c.interval), (900, 5));
    }

    #[test]
    fn el_sondeo_entiende_las_respuestas_de_microsoft() {
        let listo = leer_sondeo(&resp(
            200,
            r#"{"token_type":"Bearer","access_token":"a","refresh_token":"r","expires_in":3600}"#,
        ))
        .unwrap();
        assert!(matches!(listo, Sondeo::Listo(t) if t.refresh_token == "r"));
        let error = |e: &str| {
            resp(
                400,
                &format!(r#"{{"error":"{e}","error_description":"…"}}"#),
            )
        };
        assert!(matches!(
            leer_sondeo(&error("authorization_pending")),
            Ok(Sondeo::Esperar)
        ));
        assert!(matches!(
            leer_sondeo(&error("slow_down")),
            Ok(Sondeo::MasLento)
        ));
        assert!(matches!(
            leer_sondeo(&error("authorization_declined")),
            Err(Error::Rechazado)
        ));
        assert!(matches!(
            leer_sondeo(&error("expired_token")),
            Err(Error::Vencido)
        ));
        assert!(matches!(
            leer_sondeo(&resp(500, "x")),
            Err(Error::Http { codigo: 500, .. })
        ));
    }

    #[test]
    fn un_token_sin_refresh_no_sirve() {
        assert!(matches!(
            leer_sondeo(&resp(200, r#"{"access_token":"a","expires_in":1}"#)),
            Err(Error::Formato(_))
        ));
    }

    #[test]
    fn xsts_trae_el_gamertag_o_el_motivo_del_rechazo() {
        let ok = leer_xsts(&resp(
            200,
            r#"{"IssueInstant":"2026-01-01T00:00:00Z","NotAfter":"2026-01-02T00:00:00Z","Token":"t","DisplayClaims":{"xui":[{"gtg":"Ajolote","xid":"1","uhs":"123"}]}}"#,
        ))
        .unwrap();
        assert_eq!(ok.gamertag(), Some("Ajolote"));
        assert_eq!(ok.uhs(), Some("123"));
        let sin_gtg = leer_xsts(&resp(
            200,
            r#"{"Token":"t","DisplayClaims":{"xui":[{"uhs":"1"}]}}"#,
        ))
        .unwrap();
        assert_eq!(sin_gtg.gamertag(), None);

        let rechazo = leer_xsts(&resp(
            401,
            r#"{"Identity":"0","XErr":2148916238,"Message":"","Redirect":"https://start.ui.xboxlive.com/AddChildToFamily"}"#,
        ))
        .unwrap_err();
        assert_eq!(rechazo.xerr(), Some(crate::XErr::Infantil));
        assert!(matches!(
            leer_xsts(&resp(401, "")),
            Err(Error::Http { codigo: 401, .. })
        ));
    }

    #[test]
    fn el_token_de_stream_usa_la_region_por_defecto() {
        let t = leer_stream(
            r#"{"offeringSettings":{"allowRegionSelection":false,"regions":[
                {"name":"UKSouth","baseUri":"https://uks.core.example/","networkTestHostname":"","isDefault":false},
                {"name":"EastUS","baseUri":"https://eus.core.example","networkTestHostname":"","isDefault":true}
            ]},"market":"US","gsToken":"g","tokenType":"bearer","durationInSeconds":14400}"#,
        )
        .unwrap();
        assert_eq!(
            (t.region.as_str(), t.base_uri.as_str(), t.segundos),
            ("EastUS", "https://eus.core.example", 14400)
        );
        let sin_default = leer_stream(
            r#"{"offeringSettings":{"regions":[{"name":"A","baseUri":"https://a/"}]},"gsToken":"g"}"#,
        )
        .unwrap();
        assert_eq!(sin_default.base_uri, "https://a");
        assert!(leer_stream(r#"{"offeringSettings":{"regions":[]},"gsToken":"g"}"#).is_err());
    }

    /// Pide un código real a Microsoft (sin cuenta: el código vence solo). Comprueba que el
    /// id de cliente y el alcance siguen sirviendo. `cargo test -p chiaki-xbox -- --ignored`.
    #[test]
    #[ignore = "usa la red"]
    fn microsoft_entrega_un_codigo() {
        let c = pedir_codigo().unwrap();
        assert!(c.user_code.len() >= 8, "{c:?}");
        assert!(c.verification_uri.contains("microsoft.com"), "{c:?}");
        assert!(c.expires_in >= 60 && c.interval >= 1, "{c:?}");
        println!(
            "ok: código de {} caracteres, vence en {} s",
            c.user_code.len(),
            c.expires_in
        );
    }

    #[test]
    fn debug_no_muestra_tokens() {
        let t = TokenUsuario {
            access_token: "secreto-a".into(),
            refresh_token: "secreto-r".into(),
            expires_in: 1,
        };
        let s = TokenStream {
            gs_token: "secreto-g".into(),
            base_uri: "https://x".into(),
            region: "R".into(),
            segundos: 2,
        };
        let texto = format!("{t:?} {s:?}");
        assert!(!texto.contains("secreto"), "{texto}");
    }
}
