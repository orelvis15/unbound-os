//! Transportes conectables en proceso: `libunboundpt.so` (Go, lyrebird).
//!
//! Arti los usa como transportes *no gestionados*: un SOCKS5 en 127.0.0.1 que
//! la biblioteca abre dentro del proceso del túnel (no hay binarios externos).
//! Las líneas de puente se reescriben para Arti: los argumentos reales
//! (`cert`, `iat-mode`…) viajan a la biblioteca por la llamada de arranque, y
//! Arti solo envía `unbound=<secreto>.<id>`. La línea que ve Arti no cambia
//! nunca para un mismo puente (secreto estable, ver [`persistent_token`], e
//! id derivado del puente, no de su posición): Arti guarda los puentes con
//! sus argumentos, y si cambian hay que descartar su muestra de guardias
//! (`guards.rs`). Así el SOCKS local no sirve a
//! otras apps del teléfono (no conocen el secreto) ni conecta con destinos
//! que no sean los puentes configurados.
//!
//! Los sockets que abre la biblioteca pasan por [`Protector`] antes de
//! conectar, igual que los de Arti (ver `runtime.rs`). Un puente webtunnel es
//! una web y uno snowflake empieza en otra y usa servidores STUN: sus nombres
//! se resuelven con el DNS de la red física ([`Protector::resolve`]), las
//! únicas consultas que salen fuera del túnel, salvo que la línea de webtunnel
//! traiga `addr=IP:puerto`. La biblioteca se carga con `dlopen` solo cuando hay
//! puentes con transporte: en los demás modos no arranca el runtime de Go.

use std::ffi::{c_char, c_int, CStr, CString};
use std::net::SocketAddr;
use std::sync::{Mutex, OnceLock};

use serde_json::{json, Map, Value};

use super::Protector;
use crate::config::{BridgeLine, TorConfig};

/// Transportes que la biblioteca ejecuta en proceso.
pub const SUPPORTED: &[&str] = &["obfs4", "webtunnel", "snowflake"];

/// Argumento PT con el secreto (igual que `shim.TokenArg` en Go).
const TOKEN_ARG: &str = "unbound";

/// Transporte no gestionado que Arti debe usar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PtProxy {
    /// SOCKS5 local de la biblioteca.
    pub addr: SocketAddr,
    /// Nombres de transporte que atiende.
    pub protocols: Vec<String>,
}

/// Puente con transporte, separado en campos.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PtBridge {
    transport: String,
    addr: SocketAddr,
    fingerprint: Option<String>,
    args: Vec<(String, String)>,
}

/// `transporte IP:puerto [huella] [clave=valor ...]`. Solo direcciones IP:
/// un nombre obligaría a resolverlo fuera del túnel.
fn split_line(line: &BridgeLine) -> Option<PtBridge> {
    let transport = line.transport.clone()?;
    let mut it = line.line.split_whitespace();
    if !it.next()?.eq_ignore_ascii_case(&transport) {
        return None;
    }
    let addr: SocketAddr = it.next()?.parse().ok()?;
    if addr.port() == 0 {
        return None;
    }
    let mut fingerprint = None;
    let mut args = Vec::new();
    for tok in it {
        if let Some((k, v)) = tok.split_once('=') {
            if k.is_empty() || k == TOKEN_ARG || args.iter().any(|(a, _): &(String, String)| a == k)
            {
                return None;
            }
            args.push((k.to_string(), v.to_string()));
        } else if fingerprint.is_none()
            && args.is_empty()
            && tok.len() == 40
            && tok.bytes().all(|c| c.is_ascii_hexdigit())
        {
            fingerprint = Some(tok.to_ascii_uppercase());
        } else {
            return None;
        }
    }
    Some(PtBridge {
        transport,
        addr,
        fingerprint,
        args,
    })
}

/// Identificador estable de un puente: FNV-1a de 64 bits de transporte,
/// dirección y huella. No es secreto; solo tiene que no depender del orden de
/// la lista ni de los argumentos (un `cert` renovado no cambia la línea de Arti).
fn bridge_id(pb: &PtBridge) -> String {
    let key = format!(
        "{}|{}|{}",
        pb.transport,
        pb.addr,
        pb.fingerprint.as_deref().unwrap_or("")
    );
    format!("{:016x}", super::guards::fnv64(key.as_bytes()))
}

/// Configuración de la biblioteca y líneas reescritas para Arti.
#[derive(Debug)]
pub(crate) struct Plan {
    /// JSON para `UnboundPtStart`.
    pub config_json: String,
    /// Puentes para Arti: los directos sin cambios, los de transporte con el secreto.
    pub arti_bridges: Vec<BridgeLine>,
    /// Transportes distintos en uso.
    pub protocols: Vec<String>,
}

/// Prepara la ejecución. `pt-unsupported` si algún transporte no se ejecuta
/// en proceso; `invalid-config:tor.bridges` si una línea no se puede separar.
pub(crate) fn plan(
    bridges: &[BridgeLine],
    token_hex: &str,
    low_memory: bool,
) -> Result<Plan, &'static str> {
    let mut lib_bridges = Vec::new();
    let mut ids: Vec<String> = Vec::new();
    let mut arti_bridges = Vec::new();
    let mut protocols: Vec<String> = Vec::new();
    for b in bridges {
        let Some(name) = &b.transport else {
            arti_bridges.push(b.clone());
            continue;
        };
        if !SUPPORTED.contains(&name.as_str()) {
            return Err("pt-unsupported");
        }
        let pb = split_line(b).ok_or("invalid-config:tor.bridges")?;
        let id = bridge_id(&pb);
        if ids.contains(&id) {
            // Puente repetido (las listas públicas los traen): basta uno.
            continue;
        }
        ids.push(id.clone());
        let mut args = Map::new();
        for (k, v) in &pb.args {
            args.insert(k.clone(), Value::String(v.clone()));
        }
        lib_bridges.push(json!({
            "id": id,
            "transport": pb.transport,
            "addr": pb.addr.to_string(),
            "args": args,
        }));
        let mut line = format!("{} {}", pb.transport, pb.addr);
        if let Some(fp) = &pb.fingerprint {
            line.push(' ');
            line.push_str(fp);
        }
        line.push_str(&format!(" {TOKEN_ARG}={token_hex}.{id}"));
        arti_bridges.push(BridgeLine {
            line,
            transport: Some(pb.transport.clone()),
        });
        if !protocols.contains(&pb.transport) {
            protocols.push(pb.transport);
        }
    }
    let config_json = json!({
        "token": token_hex,
        "bridges": lib_bridges,
        "low_memory": low_memory,
    })
    .to_string();
    Ok(Plan {
        config_json,
        arti_bridges,
        protocols,
    })
}

/// 32 octetos aleatorios en hexadecimal.
fn new_token() -> Result<String, &'static str> {
    let mut buf = [0u8; 32];
    getrandom::fill(&mut buf).map_err(|_| "pt-random")?;
    Ok(buf.iter().map(|b| format!("{b:02x}")).collect())
}

/// Fichero del secreto, dentro del estado de Arti.
const TOKEN_FILE: &str = "unbound-pt-secret";

/// Secreto del SOCKS local, estable entre arranques.
///
/// Arti guarda en su estado los puentes con sus argumentos PT (y por tanto
/// el secreto): un secreto nuevo en cada arranque cambiaría el conjunto de
/// puentes cada vez y obligaría a descartar su muestra de guardias. Se genera
/// una vez y se guarda junto al estado de Arti, en el almacenamiento privado
/// de la app (otras apps no pueden leerlo), con permisos 0600. Si se pierde o
/// se corrompe se crea otro; el conjunto de líneas cambia y `guards.rs`
/// descarta la muestra vieja.
fn persistent_token(state_dir: &std::path::Path) -> Result<String, &'static str> {
    let path = state_dir.join(TOKEN_FILE);
    if let Ok(t) = std::fs::read_to_string(&path) {
        let t = t.trim();
        if t.len() == 64
            && t.bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        {
            return Ok(t.to_string());
        }
    }
    let token = new_token()?;
    super::guards::write_private(state_dir, TOKEN_FILE, token.as_bytes())?;
    Ok(token)
}

type ProtectFn = extern "C" fn(c_int) -> c_int;
type ResolveFn = extern "C" fn(*const c_char, *mut c_char, c_int) -> c_int;
type StartFn = unsafe extern "C" fn(*const c_char, ProtectFn, ResolveFn) -> *mut c_char;

struct Api {
    start: StartFn,
    stop: unsafe extern "C" fn(),
    free: unsafe extern "C" fn(*mut c_char),
}

fn library_name() -> CString {
    #[cfg(test)]
    if let Ok(path) = std::env::var("UNBOUND_PT_LIB") {
        return CString::new(path).expect("ruta sin NUL");
    }
    CString::new("libunboundpt.so").expect("literal sin NUL")
}

/// Carga la biblioteca una sola vez. No se descarga nunca: el runtime de Go
/// no admite `dlclose`.
fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| {
        let name = library_name();
        // SAFETY: dlopen/dlsym con cadenas terminadas en NUL; los símbolos se
        // convierten a las firmas que exporta main.go (cgo) y el manejador
        // queda abierto durante toda la vida del proceso.
        unsafe {
            let h = libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
            if h.is_null() {
                return None;
            }
            let sym = |n: &CStr| {
                let p = libc::dlsym(h, n.as_ptr());
                (!p.is_null()).then_some(p)
            };
            Some(Api {
                start: std::mem::transmute::<*mut libc::c_void, StartFn>(sym(c"UnboundPtStart")?),
                stop: std::mem::transmute::<*mut libc::c_void, unsafe extern "C" fn()>(sym(
                    c"UnboundPtStop",
                )?),
                free: std::mem::transmute::<*mut libc::c_void, unsafe extern "C" fn(*mut c_char)>(
                    sym(c"UnboundPtFree")?,
                ),
            })
        }
    })
    .as_ref()
}

/// Protector de la ejecución en curso; la biblioteca lo llama desde sus hilos.
static PROTECTOR: Mutex<Option<Protector>> = Mutex::new(None);

extern "C" fn pt_protect(fd: c_int) -> c_int {
    let p = PROTECTOR.lock().unwrap_or_else(|e| e.into_inner()).clone();
    match p {
        Some(p) if p.protect(fd) => 1,
        _ => 0,
    }
}

/// Contrato en `net/pt/main.go`: escribe en `buf` las direcciones separadas
/// por espacios y devuelve cuántos octetos, o -1.
extern "C" fn pt_resolve(host: *const c_char, buf: *mut c_char, cap: c_int) -> c_int {
    let p = PROTECTOR.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let Some(p) = p else { return -1 };
    if host.is_null() || buf.is_null() {
        return -1;
    }
    // SAFETY: Go pasa una cadena terminada en NUL que vive durante la llamada.
    let Ok(host) = unsafe { CStr::from_ptr(host) }.to_str() else {
        return -1;
    };
    let mut text = String::new();
    for a in p.resolve(host) {
        let a = a.to_string();
        if text.len() + 1 + a.len() > usize::try_from(cap).unwrap_or(0) {
            break;
        }
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(&a);
    }
    // SAFETY: `buf` tiene `cap` octetos y el texto cabe (comprobado arriba).
    unsafe { std::ptr::copy_nonoverlapping(text.as_ptr().cast::<c_char>(), buf, text.len()) };
    c_int::try_from(text.len()).unwrap_or(-1)
}

fn set_protector(p: Option<Protector>) {
    *PROTECTOR.lock().unwrap_or_else(|e| e.into_inner()) = p;
}

/// Número de la última ejecución. La biblioteca solo tiene una a la vez: quien
/// arranca o para lo hace con este candado.
static LATEST: Mutex<u64> = Mutex::new(0);

fn latest() -> std::sync::MutexGuard<'static, u64> {
    LATEST.lock().unwrap_or_else(|e| e.into_inner())
}

/// Ejecución activa; al soltarla se cierran el SOCKS local y sus conexiones.
pub(crate) struct Running {
    api: &'static Api,
    id: u64,
}

impl Drop for Running {
    fn drop(&mut self) {
        let last = latest();
        if *last != self.id {
            // Un motor que tardó en parar: el siguiente ya cerró esta ejecución
            // al arrancar la suya, y no se la puede quitar.
            return;
        }
        // SAFETY: función exportada por la biblioteca cargada; idempotente.
        unsafe { (self.api.stop)() };
        set_protector(None);
    }
}

/// Arranca los transportes y devuelve la configuración Tor que Arti debe usar.
pub(crate) fn launch(
    cfg: &TorConfig,
    protector: Protector,
) -> Result<(Running, TorConfig), &'static str> {
    let token = persistent_token(&cfg.state_dir)?;
    let plan = plan(&cfg.bridges, &token, cfg.low_memory)?;
    let api = api().ok_or("pt-unavailable")?;
    let config = CString::new(plan.config_json).map_err(|_| "pt-config")?;
    let mut last = latest();
    *last += 1;
    let id = *last;
    set_protector(Some(protector));
    // SAFETY: `config` vive durante la llamada; el resultado lo reserva Go con
    // C.CString y se libera con su propia función.
    let text = unsafe {
        let raw = (api.start)(config.as_ptr(), pt_protect, pt_resolve);
        if raw.is_null() {
            String::new()
        } else {
            let text = CStr::from_ptr(raw).to_string_lossy().into_owned();
            (api.free)(raw);
            text
        }
    };
    drop(last);
    // Desde aquí, cualquier error para lo que haya arrancado.
    let running = Running { api, id };
    let v: Value = serde_json::from_str(&text).map_err(|_| "pt-start")?;
    let addr: SocketAddr = v
        .get("addr")
        .and_then(Value::as_str)
        .and_then(|a| a.parse().ok())
        .ok_or("pt-start")?;
    if !addr.ip().is_loopback() {
        return Err("pt-start");
    }
    let mut tcfg = cfg.clone();
    tcfg.bridges = plan.arti_bridges;
    tcfg.pt_proxy = Some(PtProxy {
        addr,
        protocols: plan.protocols,
    });
    Ok((running, tcfg))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::parse_bridge_line;

    const TOKEN: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
    const FP: &str = "4352E58420E68F5E40BF7C74FADDCCD9D1349413";

    fn lines(ls: &[&str]) -> Vec<BridgeLine> {
        ls.iter()
            .map(|l| parse_bridge_line(l).expect("línea válida"))
            .collect()
    }

    /// Lo que la regla acepta de la persona (unbound_policy::bridges) lo
    /// entienden el motor y Arti: guardar un puente que luego diera
    /// `invalid-config` dejaría a la persona bloqueada sin saber por qué.
    #[test]
    fn lines_accepted_from_the_person_reach_arti() {
        let cert = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8gISIjJCUmJygpKissLS4vMDEyMw";
        let fp = FP.to_lowercase();
        let mut text = String::new();
        for addr in [
            "192.0.2.4:80",
            "255.255.255.255:65535",
            "[2001:db8::7]:9001",
            "[::1.2.3.4]:5",
            "[1:2:3:4:5:6:7::]:9",
        ] {
            text += &format!("Bridge {addr} {fp}\nOBFS4\u{a0}{addr}  {fp} cert={cert}==\n");
            text += &format!("obfs4 {addr} {FP} iat-mode=2 cert={cert}\n");
        }
        let hash = format!("{}=", &cert[..43]);
        for (i, args) in [
            "url=https://sitio.example/Ruta%20x/a=b ver=0.0.3".to_string(),
            "url=https://192.0.2.1:8443".to_string(),
            format!("sni-imitation=c.example servername=a.example,b.example cert-domain=d.example cert={hash} addr=[2001:db8::9]:443 url=https://sitio.example"),
        ]
        .iter()
        .enumerate()
        {
            text += &format!("WebTunnel [2001:db8::{i}]:443 {fp} {args}\n");
        }
        let utf16: Vec<u16> = text.encode_utf16().collect();
        let own = unbound_policy::bridges::parse(&utf16).expect("aceptados");
        assert_eq!(own.len(), 13);
        let parsed = lines(&own.iter().map(String::as_str).collect::<Vec<_>>());
        let p = plan(&parsed, TOKEN, false).expect("el motor los separa");
        assert_eq!(p.arti_bridges.len(), 13);
        assert_eq!(p.protocols, ["obfs4", "webtunnel"]);
        // Arti no ve la web del puente: solo su dirección de relleno.
        assert!(p.arti_bridges.iter().all(|b| !b.line.contains("example")));
        let cfg: Value = serde_json::from_str(&p.config_json).unwrap();
        assert_eq!(cfg["bridges"][7]["args"]["url"], "https://sitio.example");
        for b in &p.arti_bridges {
            let bb: arti_client::config::BridgeConfigBuilder =
                b.line.parse().unwrap_or_else(|e| panic!("{}: {e}", b.line));
            bb.build().unwrap_or_else(|e| panic!("{}: {e}", b.line));
        }
    }

    #[test]
    fn plan_rewrites_transport_bridges_and_keeps_direct_ones() {
        let bs = lines(&[
            &format!("Bridge 192.0.2.3:443 {FP}"),
            &format!(
                "obfs4 192.0.2.4:80 {} cert=abc+/= iat-mode=0",
                FP.to_lowercase()
            ),
            "obfs4 [2001:db8::7]:9001 cert=xyz iat-mode=1",
        ]);
        let p = plan(&bs, TOKEN, true).unwrap();
        assert_eq!(p.protocols, vec!["obfs4".to_string()]);
        assert_eq!(p.arti_bridges[0], bs[0]);
        let id1 = bridge_id(&split_line(&bs[1]).unwrap());
        let id2 = bridge_id(&split_line(&bs[2]).unwrap());
        assert_ne!(id1, id2);
        assert_eq!(
            p.arti_bridges[1].line,
            format!("obfs4 192.0.2.4:80 {FP} unbound={TOKEN}.{id1}")
        );
        assert_eq!(
            p.arti_bridges[2].line,
            format!("obfs4 [2001:db8::7]:9001 unbound={TOKEN}.{id2}")
        );
        // Los argumentos reales no llegan a Arti; van a la biblioteca.
        assert!(!p.arti_bridges.iter().any(|b| b.line.contains("cert=")));
        let v: Value = serde_json::from_str(&p.config_json).unwrap();
        assert_eq!(v["token"], TOKEN);
        assert_eq!(v["low_memory"], true);
        assert_eq!(v["bridges"][0]["addr"], "192.0.2.4:80");
        assert_eq!(v["bridges"][0]["args"]["cert"], "abc+/=");
        assert_eq!(v["bridges"][1]["addr"], "[2001:db8::7]:9001");
        assert_eq!(v["bridges"][1]["args"]["iat-mode"], "1");
        assert_eq!(v["bridges"][0]["id"], id1.as_str());
        // Cabe en el usuario SOCKS (255 octetos) que Arti envía.
        assert!(format!("unbound={TOKEN}.{id1}").len() < 255);
    }

    #[test]
    fn arti_lines_do_not_depend_on_order_args_or_duplicates() {
        let a = format!("obfs4 192.0.2.4:80 {FP} cert=abc iat-mode=0");
        let b = format!("obfs4 192.0.2.5:443 {FP} cert=def iat-mode=1");
        let a_renewed = format!("obfs4 192.0.2.4:80 {FP} cert=nuevo iat-mode=2");
        let p1 = plan(&lines(&[&a, &b]), TOKEN, false).unwrap();
        let p2 = plan(&lines(&[&b, &a, &b]), TOKEN, false).unwrap();
        let p3 = plan(&lines(&[&a_renewed]), TOKEN, false).unwrap();
        let mut l1: Vec<_> = p1.arti_bridges.iter().map(|x| x.line.clone()).collect();
        let mut l2: Vec<_> = p2.arti_bridges.iter().map(|x| x.line.clone()).collect();
        l1.sort();
        l2.sort();
        assert_eq!(l1, l2, "mismo conjunto, sin el repetido");
        assert_eq!(
            p3.arti_bridges[0].line, p1.arti_bridges[0].line,
            "cert renovado: misma línea para Arti"
        );
        let v: Value = serde_json::from_str(&p3.config_json).unwrap();
        assert_eq!(v["bridges"][0]["args"]["cert"], "nuevo");
    }

    #[test]
    fn plan_rejects_unsupported_transports_and_unsplittable_lines() {
        let meek = lines(&[&format!("meek_lite 192.0.2.3:80 {FP} url=https://x/")]);
        assert_eq!(plan(&meek, TOKEN, false).unwrap_err(), "pt-unsupported");
        for bad in [
            format!("obfs4 bridge.example:443 {FP} cert=a"),
            format!("obfs4 192.0.2.4:0 {FP} cert=a"),
            format!("obfs4 192.0.2.4:80 {FP} cert=a cert=b"),
            format!("obfs4 192.0.2.4:80 {FP} unbound=ff.0"),
            format!("obfs4 192.0.2.4:80 cert=a {FP}"),
            "obfs4 192.0.2.4:80 nothex cert=a".to_string(),
        ] {
            assert_eq!(
                plan(&lines(&[&bad]), TOKEN, false).unwrap_err(),
                "invalid-config:tor.bridges",
                "{bad}"
            );
        }
    }

    #[test]
    fn token_is_stable_private_and_replaced_if_corrupt() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("unbound-pt-token-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let a = persistent_token(&dir).unwrap();
        assert_eq!(
            persistent_token(&dir).unwrap(),
            a,
            "estable entre arranques"
        );
        let mode = std::fs::metadata(dir.join(TOKEN_FILE))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
        std::fs::write(dir.join(TOKEN_FILE), "no-es-un-secreto").unwrap();
        let b = persistent_token(&dir).unwrap();
        assert_ne!(b, a);
        assert_eq!(b.len(), 64);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tokens_are_random_lowercase_hex() {
        let a = new_token().unwrap();
        let b = new_token().unwrap();
        assert_eq!(a.len(), 64);
        assert!(a
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)));
        assert_ne!(a, b);
    }

    /// Con `UNBOUND_PT_LIB` apuntando a la biblioteca compilada para el
    /// anfitrión (`go build -buildmode=c-shared` en net/pt) prueba la
    /// llamada real: arranque, protect desde los hilos de Go y parada.
    #[test]
    fn library_round_trip_when_available() {
        use std::io::{Read, Write};
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        if std::env::var("UNBOUND_PT_LIB").is_err() {
            eprintln!("UNBOUND_PT_LIB sin definir: se omite");
            return;
        }
        struct Count(AtomicUsize, Mutex<Vec<String>>);
        impl crate::callbacks::Callbacks for Count {
            fn protect(&self, _fd: std::os::fd::RawFd) -> bool {
                self.0.fetch_add(1, Ordering::SeqCst);
                // Tras preguntar por un nombre nada debe salir de verdad.
                self.1.lock().unwrap().is_empty()
            }
            fn resolve(&self, host: &str) -> Vec<std::net::IpAddr> {
                self.1.lock().unwrap().push(host.to_string());
                ["127.0.0.1", "192.0.2.1", "2001:db8::5"]
                    .iter()
                    .map(|a| a.parse().unwrap())
                    .collect()
            }
            fn owner_uid(&self, _: u8, _: SocketAddr, _: SocketAddr) -> i32 {
                -1
            }
            fn on_state(&self, _: u64, _: unbound_policy::State, _: &str) {}
        }
        let count = Arc::new(Count(AtomicUsize::new(0), Mutex::new(Vec::new())));
        // Un "puente" local que acepta TCP: el apretón obfs4 fallará, pero la
        // conexión tiene que llegar y pasar antes por protect.
        let bridge = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let baddr = bridge.local_addr().unwrap();
        let cert = "A".repeat(70);
        let tmp = std::env::temp_dir().join(format!("unbound-pt-ffi-{}", std::process::id()));
        let cfg = TorConfig {
            state_dir: tmp.join("state"),
            cache_dir: tmp.join("cache"),
            bridges: lines(&[&format!("obfs4 {baddr} cert={cert} iat-mode=0")]),
            isolate_by_uid: true,
            verify_host: "check.torproject.org".into(),
            verify_port: 443,
            low_memory: false,
            pt_proxy: None,
            egress: Default::default(),
        };
        let (running, tcfg) = launch(&cfg, Protector::new(count.clone())).expect("arranque");
        let proxy = tcfg.pt_proxy.clone().unwrap();
        assert!(proxy.addr.ip().is_loopback());
        let line = &tcfg.bridges[0].line;
        let settings = line.split_whitespace().last().unwrap().to_string();

        let mut s = socks(proxy.addr, &settings);
        let std::net::SocketAddr::V4(v4) = baddr else {
            panic!()
        };
        let mut req = vec![5, 1, 0, 1];
        req.extend_from_slice(&v4.ip().octets());
        req.extend_from_slice(&v4.port().to_be_bytes());
        s.write_all(&req).unwrap();
        let (_conn, _) = bridge.accept().expect("la conexión llega al puente");
        assert!(count.0.load(Ordering::SeqCst) >= 1, "protect desde Go");
        // Un motor anterior que termina tarde no para el nuevo ni le quita
        // `protect`.
        let (newer, newer_cfg) =
            launch(&cfg, Protector::new(count.clone())).expect("segundo arranque");
        let newer_proxy = newer_cfg.pt_proxy.unwrap().addr;
        assert!(
            std::net::TcpStream::connect(proxy.addr).is_err(),
            "arrancar cierra la anterior"
        );
        drop(running);
        socks(newer_proxy, &settings);
        assert!(PROTECTOR.lock().unwrap().is_some());
        drop(newer);
        assert!(
            std::net::TcpStream::connect(newer_proxy).is_err(),
            "el SOCKS se cierra al parar"
        );
        assert!(PROTECTOR.lock().unwrap().is_none());
        assert!(count.1.lock().unwrap().is_empty(), "obfs4 no resuelve nada");

        // webtunnel: pregunta por el nombre de la URL y marca sus direcciones.
        let mut web = cfg.clone();
        web.bridges = lines(&[&format!(
            "webtunnel [2001:db8::7]:443 {FP} url=https://sitio.example/x ver=0.0.3"
        )]);
        count.0.store(0, Ordering::SeqCst);
        let (running, tcfg) = launch(&web, Protector::new(count.clone())).expect("arranque");
        let line = &tcfg.bridges[0].line;
        let settings = line.split_whitespace().last().unwrap().to_string();
        let mut s = socks(tcfg.pt_proxy.clone().unwrap().addr, &settings);
        let mut req = vec![5, 1, 0, 4];
        req.extend_from_slice(
            &"2001:db8::7"
                .parse::<std::net::Ipv6Addr>()
                .unwrap()
                .octets(),
        );
        req.extend_from_slice(&443u16.to_be_bytes());
        s.write_all(&req).unwrap();
        let mut rep = [0u8; 10];
        s.read_exact(&mut rep).unwrap();
        assert_eq!(rep[1], 4, "sin protect no hay conexión");
        assert_eq!(*count.1.lock().unwrap(), ["sitio.example"]);
        assert_eq!(
            count.0.load(Ordering::SeqCst),
            2,
            "marca las dos direcciones útiles y no la de loopback"
        );
        drop(running);
    }

    /// Saludo SOCKS5 con los argumentos que envía Arti.
    fn socks(proxy: SocketAddr, settings: &str) -> std::net::TcpStream {
        use std::io::{Read, Write};
        let mut s = std::net::TcpStream::connect(proxy).unwrap();
        s.set_read_timeout(Some(std::time::Duration::from_secs(10)))
            .unwrap();
        s.write_all(&[5, 1, 2]).unwrap();
        let mut sel = [0u8; 2];
        s.read_exact(&mut sel).unwrap();
        assert_eq!(sel, [5, 2]);
        let mut auth = vec![1, settings.len() as u8];
        auth.extend_from_slice(settings.as_bytes());
        auth.extend_from_slice(&[1, 0]);
        s.write_all(&auth).unwrap();
        let mut st = [0u8; 2];
        s.read_exact(&mut st).unwrap();
        assert_eq!(st, [1, 0]);
        s
    }
}
