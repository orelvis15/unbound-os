//! Arranque real de Arti contra la red Tor pública, a través del runtime con
//! sockets protegidos. Solo contacta con la red Tor (directorios, guardias)
//! y con `check.torproject.org:443` a través de Tor.
//!
//! ```sh
//! cargo test -p unbound-net --test tor_live -- --ignored --nocapture
//! ```

mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::*;
use unboundnet::config::{parse, Parsed, Transport};
use unboundnet::tor::arti::ArtiBackend;
use unboundnet::tor::{IsolationKey, Protector, TorBackend, TorTarget};

#[test]
#[ignore = "contacta con la red Tor pública"]
fn real_tor_bootstrap_verify_and_connect() {
    let dir = std::env::temp_dir().join(format!("unbound-tor-live-{}", std::process::id()));
    let cfg = format!(
        r#"{{"generation":1,"mode":"TOR","tun":{},"state_dir":"{}","cache_dir":"{}",
        "tor":{{"bridges":[],"isolate_by_uid":true,"verify_target":"check.torproject.org:443"}}}}"#,
        tun_json(),
        dir.join("state").display(),
        dir.join("cache").display()
    );
    let Parsed::Ok(cfg) = parse(&cfg) else {
        panic!("config")
    };
    let Transport::Tor(tor) = cfg.transport else {
        panic!("tor")
    };

    let rec = Recorder::new();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let started = Instant::now();
    rt.block_on(async {
        let backend =
            ArtiBackend::new(&tor, Protector::new(callbacks(&rec))).expect("cliente Arti");
        let last = Arc::new(AtomicUsize::new(0));
        let l = last.clone();
        let boot = backend.bootstrap(Box::new(move |p| {
            if usize::from(p) != l.swap(usize::from(p), Ordering::SeqCst) {
                eprintln!("bootstrap {p}%");
            }
        }));
        tokio::time::timeout(Duration::from_secs(300), boot)
            .await
            .expect("bootstrap dentro de 300 s")
            .expect("bootstrap correcto");
        eprintln!("arranque: {:?}", started.elapsed());
        backend
            .verify("check.torproject.org", 443)
            .await
            .expect("flujo de verificación");
        eprintln!("verificación: {:?}", started.elapsed());
        let s = backend
            .connect(
                TorTarget::Host("check.torproject.org".into(), 443),
                IsolationKey::Uid(10_001),
            )
            .await;
        assert!(s.is_ok(), "flujo de aplicación");
    });
    let protects = rec.protects.lock().unwrap().len();
    eprintln!("sockets protegidos: {protects}");
    assert!(
        protects >= 1,
        "todos los sockets de Arti pasan por protect()"
    );
    drop(rt);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "contacta con la red Tor pública"]
fn real_tor_refuses_to_connect_when_protect_fails() {
    let dir = std::env::temp_dir().join(format!("unbound-tor-deny-{}", std::process::id()));
    let cfg = format!(
        r#"{{"generation":1,"mode":"TOR","tun":{},"state_dir":"{}","cache_dir":"{}",
        "tor":{{"bridges":[],"verify_target":"check.torproject.org:443"}}}}"#,
        tun_json(),
        dir.join("state").display(),
        dir.join("cache").display()
    );
    let Parsed::Ok(cfg) = parse(&cfg) else {
        panic!("config")
    };
    let Transport::Tor(tor) = cfg.transport else {
        panic!("tor")
    };
    let rec = Recorder::new();
    rec.protect_ok.store(false, Ordering::SeqCst);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let backend = ArtiBackend::new(&tor, Protector::new(callbacks(&rec))).unwrap();
        let r = tokio::time::timeout(Duration::from_secs(20), backend.bootstrap(Box::new(|_| {})))
            .await;
        assert!(!matches!(r, Ok(Ok(()))), "sin protect no hay arranque");
    });
    assert!(
        !rec.protects.lock().unwrap().is_empty(),
        "Arti intentó conectar y se le negó"
    );
    drop(rt);
    let _ = std::fs::remove_dir_all(&dir);
}
