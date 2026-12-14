// SPDX-License-Identifier: GPL-3.0-or-later
//! Nodo de malla de laboratorio en el anfitrión, para las pruebas de extremo
//! a extremo con un solo emulador: habla con `tests/lab/mesh_linksim.py` como
//! el adaptador `LabTcpTransport` de la app (solo 127.0.0.1) y se maneja con
//! órdenes por la entrada estándar. Cada respuesta y cada evento es una línea
//! JSON en la salida estándar.
//!
//! ```text
//! cargo run -p unbound-mesh --example lab_peer -- --name B --dir /tmp/peer
//! url | fingerprint | contacts | add URL | addnew URL | confirm ID
//! send ID TTL_MS TEXTO | state MSG_ID | quit
//! ```
//!
//! Solo laboratorio: imprime el texto de los mensajes que recibe.

use std::io::{BufRead, BufReader, BufWriter, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use unbound_mesh::crypto::OsRandom;
use unbound_mesh::store::FileStore;
use unbound_mesh::transport::{LengthPrefixedFraming, Link};
use unbound_mesh::util::SystemClock;
use unbound_mesh::{MeshConfig, MeshListener, MeshNode};

/// Tope de trama de `LabTcpTransport`.
const MAX_FRAME: usize = 509;

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn emit(line: String) {
    let out = std::io::stdout();
    let mut l = out.lock();
    let _ = writeln!(l, "{line}");
    let _ = l.flush();
}

struct Events;

impl MeshListener for Events {
    fn on_message(&self, contact_id: &str, message_id: &str, body: &[u8], sent_at: i64) {
        emit(format!(
            r#"{{"event":"message","contact":{},"id":{},"text":{},"sentAt":{sent_at}}}"#,
            esc(contact_id),
            esc(message_id),
            esc(&String::from_utf8_lossy(body))
        ));
    }

    fn on_message_state(&self, message_id: &str, state: i32) {
        emit(format!(
            r#"{{"event":"state","id":{},"state":{state}}}"#,
            esc(message_id)
        ));
    }

    fn on_identity_changed(&self, contact_id: &str) {
        emit(format!(
            r#"{{"event":"identity","contact":{}}}"#,
            esc(contact_id)
        ));
    }
}

type Out = Arc<Mutex<Option<BufWriter<TcpStream>>>>;

fn write_frame(out: &Out, frame: &[u8]) -> bool {
    let mut g = out.lock().expect("cerrojo");
    let Some(w) = g.as_mut() else {
        return false;
    };
    LengthPrefixedFraming::write(w, frame).is_ok() && w.flush().is_ok()
}

struct LabLink {
    peer: String,
    out: Out,
}

impl Link for LabLink {
    fn id(&self) -> String {
        format!("lab:{}", self.peer)
    }

    fn max_frame_size(&self) -> i32 {
        MAX_FRAME as i32
    }

    fn send(&self, frame: &[u8]) -> bool {
        if frame.len() > MAX_FRAME {
            return false;
        }
        let name = self.peer.as_bytes();
        let mut f = Vec::with_capacity(2 + name.len() + frame.len());
        f.push(b'F');
        f.push(name.len() as u8);
        f.extend_from_slice(name);
        f.extend_from_slice(frame);
        write_frame(&self.out, &f)
    }
}

/// Bucle del adaptador: conecta, saluda y entrega al nodo; si el simulador
/// se va, tira los enlaces y reintenta cada 2 s, como la app.
fn transport(node: Arc<MeshNode>, name: String, port: u16, running: Arc<AtomicBool>) {
    let out: Out = Arc::new(Mutex::new(None));
    while running.load(Ordering::SeqCst) {
        let addr = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
        if let Ok(s) = TcpStream::connect_timeout(&addr.into(), Duration::from_secs(3)) {
            let _ = s.set_nodelay(true);
            let reader = s.try_clone().expect("socket");
            *out.lock().expect("cerrojo") = Some(BufWriter::new(s));
            let mut hello = vec![b'H'];
            hello.extend_from_slice(name.as_bytes());
            write_frame(&out, &hello);
            emit(r#"{"event":"connected"}"#.to_string());
            let mut up: Vec<String> = Vec::new();
            let mut input = BufReader::new(reader);
            while let Ok(Some(f)) = LengthPrefixedFraming::read(&mut input) {
                if f.len() < 2 {
                    continue;
                }
                match f[0] {
                    b'U' | b'D' => {
                        let peer = String::from_utf8_lossy(&f[1..]).into_owned();
                        if f[0] == b'U' && !up.contains(&peer) {
                            up.push(peer.clone());
                            let _ = node.handle_link_up(Arc::new(LabLink {
                                peer: peer.clone(),
                                out: out.clone(),
                            }));
                            emit(format!(
                                r#"{{"event":"link","up":true,"peer":{}}}"#,
                                esc(&peer)
                            ));
                        } else if f[0] == b'D' && up.contains(&peer) {
                            up.retain(|p| p != &peer);
                            let _ = node.handle_link_down(&format!("lab:{peer}"));
                            emit(format!(
                                r#"{{"event":"link","up":false,"peer":{}}}"#,
                                esc(&peer)
                            ));
                        }
                    }
                    b'F' => {
                        let n = f[1] as usize;
                        if f.len() < 2 + n {
                            continue;
                        }
                        let peer = String::from_utf8_lossy(&f[2..2 + n]).into_owned();
                        if up.contains(&peer) {
                            let _ = node.handle_frame(&format!("lab:{peer}"), &f[2 + n..]);
                        }
                    }
                    _ => {}
                }
            }
            *out.lock().expect("cerrojo") = None;
            for peer in up.drain(..) {
                let _ = node.handle_link_down(&format!("lab:{peer}"));
            }
            emit(r#"{"event":"disconnected"}"#.to_string());
        }
        thread::sleep(Duration::from_secs(2));
    }
}

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1).cloned())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let name = arg(&args, "--name").unwrap_or_else(|| "B".into());
    let dir = arg(&args, "--dir").expect("--dir DIRECTORIO");
    let port: u16 = arg(&args, "--port")
        .and_then(|p| p.parse().ok())
        .unwrap_or(7701);
    let store = Arc::new(FileStore::open(&dir).expect("almacén"));
    let cfg = MeshConfig {
        nickname: Some(name.clone()),
        ..MeshConfig::default()
    };
    let node = Arc::new(
        MeshNode::new(cfg, store, Arc::new(SystemClock), Arc::new(OsRandom)).expect("nodo"),
    );
    node.add_listener(Arc::new(Events));
    let running = Arc::new(AtomicBool::new(true));
    {
        let (node, running) = (node.clone(), running.clone());
        thread::spawn(move || transport(node, name, port, running));
    }
    {
        let (node, running) = (node.clone(), running.clone());
        thread::spawn(move || {
            while running.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_secs(2));
                let _ = node.tick();
            }
        });
    }
    emit(r#"{"event":"ready"}"#.to_string());
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let mut parts = line.splitn(2, ' ');
        let cmd = parts.next().unwrap_or("");
        let rest = parts.next().unwrap_or("").trim_end();
        let reply = match cmd {
            "url" => format!(r#"{{"url":{}}}"#, esc(&node.get_identity_url())),
            "fingerprint" => format!(r#"{{"fingerprint":{}}}"#, esc(&node.fingerprint())),
            "contacts" => match node.list_contacts_json() {
                Ok(j) => format!(r#"{{"contacts":{j}}}"#),
                Err(e) => format!(r#"{{"error":{}}}"#, esc(&format!("{e:?}"))),
            },
            "add" | "addnew" => {
                let r = if cmd == "add" {
                    node.add_contact(rest)
                } else {
                    node.add_contact_as_new(rest)
                };
                match r {
                    Ok(code) => format!(r#"{{"add":{code}}}"#),
                    Err(e) => format!(r#"{{"error":{}}}"#, esc(&format!("{e:?}"))),
                }
            }
            "confirm" => match node.confirm_identity_change(rest) {
                Ok(ok) => format!(r#"{{"confirmed":{ok}}}"#),
                Err(e) => format!(r#"{{"error":{}}}"#, esc(&format!("{e:?}"))),
            },
            "send" => {
                let mut p = rest.splitn(3, ' ');
                let (id, ttl, text) = (p.next(), p.next(), p.next());
                match (id, ttl.and_then(|t| t.parse::<i64>().ok()), text) {
                    (Some(id), Some(ttl), Some(text)) => {
                        match node.send_local(id, Some(text.as_bytes()), ttl) {
                            Ok(mid) => format!(r#"{{"sent":{}}}"#, esc(&mid)),
                            Err(e) => format!(r#"{{"error":{}}}"#, esc(&format!("{e:?}"))),
                        }
                    }
                    _ => r#"{"error":"uso: send ID TTL_MS TEXTO"}"#.to_string(),
                }
            }
            "state" => match node.get_message_state(rest) {
                Ok(s) => format!(r#"{{"state":{s}}}"#),
                Err(e) => format!(r#"{{"error":{}}}"#, esc(&format!("{e:?}"))),
            },
            "quit" => break,
            "" => continue,
            other => format!(
                r#"{{"error":{}}}"#,
                esc(&format!("orden desconocida: {other}"))
            ),
        };
        emit(reply);
    }
    running.store(false, Ordering::SeqCst);
    let _ = node.shutdown();
}
