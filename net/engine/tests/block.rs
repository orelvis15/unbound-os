//! Modo BLOCK, configuración inválida, generaciones y descriptor TUN.

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::*;
use unboundnet::{jni_api, start, GenerationGate, MemoryIo, Mode, StartOptions, State, TunFd};

fn opts() -> StartOptions {
    StartOptions {
        gate: Arc::new(GenerationGate::new()),
        ..StartOptions::default()
    }
}

fn mixed_packets() -> Vec<Vec<u8>> {
    vec![
        tcp4(
            "10.111.0.2:40000".parse().unwrap(),
            "93.184.216.34:443".parse().unwrap(),
            1,
            0,
            SYN,
            b"",
        ),
        dns_query("10.111.0.2:5353", "10.111.0.53:53", 1, "example.com", 1),
        udp("10.111.0.2:5000", "1.1.1.1:443", b"quic"),
        udp("10.111.0.2:5000", "1.1.1.1:3478", b"stun"),
        icmp_echo(TUN_V4, "8.8.8.8".parse().unwrap()),
        vec![0xde, 0xad, 0xbe, 0xef],
        vec![],
    ]
}

#[test]
fn block_mode_drops_everything() {
    let rec = Recorder::new();
    let (io, peer) = MemoryIo::pair();
    let h = start(
        io,
        r#"{"generation":1,"mode":"BLOCK"}"#,
        callbacks(&rec),
        opts(),
    )
    .unwrap();
    assert!(rec.wait_cause(State::Blocked, "mode-block", Duration::from_secs(2)));

    let pkts = mixed_packets();
    let n = pkts.len() as u64 * 10;
    for _ in 0..10 {
        for p in &pkts {
            peer.send(p.clone());
        }
    }
    assert!(wait_until(Duration::from_secs(3), || {
        let c = h.counters();
        c.dropped_by_policy + c.dropped_udp + c.dropped_icmp == n
    }));
    assert!(
        peer.drain_for(Duration::from_millis(300)).is_empty(),
        "BLOCK no escribe nada"
    );
    let c = h.counters();
    assert_eq!(c.packets_in, n);
    assert_eq!(c.packets_out, 0);
    assert_eq!(c.dropped_icmp, 10);
    assert_eq!(c.dropped_udp, 20);
    assert_eq!(c.dropped_by_policy, n - 30);
    assert_eq!(h.state(), State::Blocked);
    assert_eq!(h.mode(), Mode::Block);
    assert!(
        rec.protects.lock().unwrap().is_empty(),
        "BLOCK no crea sockets"
    );
    h.stop();
}

#[test]
fn stats_json_has_counters_and_no_identifiers() {
    let rec = Recorder::new();
    let (io, peer) = MemoryIo::pair();
    let h = start(
        io,
        r#"{"generation":7,"mode":"BLOCK"}"#,
        callbacks(&rec),
        opts(),
    )
    .unwrap();
    peer.send(dns_query(
        "10.111.0.2:5353",
        "10.111.0.53:53",
        1,
        "secreto.example",
        1,
    ));
    assert!(wait_until(Duration::from_secs(2), || h
        .counters()
        .packets_in
        == 1));
    let json = h.stats_json();
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    for key in [
        "mode",
        "state",
        "generation",
        "packets_in",
        "packets_out",
        "bytes_in",
        "bytes_out",
        "dropped_by_policy",
        "dropped_udp",
        "dropped_icmp",
        "dns_queries",
        "flows_active",
        "per_app_isolation",
        "last_cause",
    ] {
        assert!(v.get(key).is_some(), "falta {key}");
    }
    assert_eq!(v["mode"], "BLOCK");
    assert_eq!(v["state"], "BLOCKED");
    assert_eq!(v["generation"], 7);
    assert_eq!(v["per_app_isolation"], false);
    assert!(!json.contains("10.111") && !json.contains("secreto"));
    h.stop();
}

#[test]
fn invalid_config_reports_blocked_with_cause_and_drops() {
    let cases = [
        (
            r#"{"generation":4,"mode":"DIRECT"}"#,
            4,
            "invalid-config:mode",
        ),
        (r#"{"generation":5,"mode":"VPN"}"#, 5, "invalid-config:tun"),
        (
            r#"{"generation":6,"mode":"BLOCK","bypass":["com.app"]}"#,
            6,
            "invalid-config:json",
        ),
        ("{roto", 0, "invalid-config:json"),
    ];
    for (json, generation, cause) in cases {
        let rec = Recorder::new();
        let (io, peer) = MemoryIo::pair();
        let h = start(io, json, callbacks(&rec), opts()).unwrap();
        assert!(
            rec.wait_cause(State::Blocked, cause, Duration::from_secs(2)),
            "{cause}"
        );
        assert_eq!(rec.states()[0].0, generation);
        assert_eq!(h.mode(), Mode::Block);
        peer.send(udp("10.111.0.2:1", "10.111.0.53:53", b"x"));
        peer.send(tcp4(
            "10.111.0.2:1".parse().unwrap(),
            "1.2.3.4:80".parse().unwrap(),
            1,
            0,
            SYN,
            b"",
        ));
        assert!(wait_until(Duration::from_secs(2), || h
            .counters()
            .packets_in
            == 2));
        assert!(peer.drain_for(Duration::from_millis(200)).is_empty());
        let c = h.counters();
        assert_eq!(c.dropped_by_policy + c.dropped_udp, 2);
        assert!(rec.states().iter().all(|(_, s, _)| *s == State::Blocked));
        h.stop();
    }
}

#[test]
fn older_generation_never_starts_a_transport() {
    let gate = Arc::new(GenerationGate::new());
    let o = StartOptions {
        gate: gate.clone(),
        ..StartOptions::default()
    };
    let rec_new = Recorder::new();
    let (io, _p1) = MemoryIo::pair();
    let newer = start(
        io,
        r#"{"generation":10,"mode":"BLOCK"}"#,
        callbacks(&rec_new),
        o.clone(),
    )
    .unwrap();
    // Llega tarde el arranque de una generación anterior en modo VPN.
    let rec_old = Recorder::new();
    let (io, _p2) = MemoryIo::pair();
    let cfg = format!(
        r#"{{"generation":9,"mode":"VPN","tun":{},"wireguard":{{"private_key":"YH5kUE2tdfAbPDgsXdtFuW5XLqvTVfdIfm7wCcHPimI=","addresses":["10.66.0.2/32"],"dns":["10.66.0.1"],"peers":[{{"public_key":"x5ccaBNKx8o7tk9/rrBgQD8YkRn0pnzbQJEFKIGmtUE=","endpoint":"127.0.0.1:9","allowed_ips":["0.0.0.0/0"]}}],"verify_dns_name":"example.com"}}}}"#,
        tun_json()
    );
    let older = start(io, &cfg, callbacks(&rec_old), o).unwrap();
    assert!(rec_old.wait_cause(State::Blocked, "stale-generation", Duration::from_secs(2)));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(older.mode(), Mode::Block);
    assert!(
        rec_old.protects.lock().unwrap().is_empty(),
        "no se abrió ningún socket"
    );
    assert!(rec_old
        .states()
        .iter()
        .all(|(_, s, _)| *s == State::Blocked));
    older.stop();
    newer.stop();
}

#[test]
fn tun_fd_is_not_closed_and_stop_releases_it() {
    let mut fds = [0i32; 2];
    // SAFETY: socketpair escribe dos descriptores en `fds`.
    assert_eq!(
        unsafe { libc::socketpair(libc::AF_UNIX, libc::SOCK_DGRAM, 0, fds.as_mut_ptr()) },
        0
    );
    let (engine_fd, app_fd) = (fds[0], fds[1]);
    // SAFETY: fcntl sobre un descriptor válido.
    let flags_before = unsafe { libc::fcntl(engine_fd, libc::F_GETFL) };

    let rec = Recorder::new();
    let io = TunFd::new(engine_fd).unwrap();
    let h = start(
        io,
        r#"{"generation":1,"mode":"BLOCK"}"#,
        callbacks(&rec),
        opts(),
    )
    .unwrap();
    let pkt = udp("10.111.0.2:1", "1.1.1.1:2", b"hola");
    for _ in 0..5 {
        // SAFETY: búfer válido.
        let n = unsafe { libc::write(app_fd, pkt.as_ptr().cast(), pkt.len()) };
        assert_eq!(n as usize, pkt.len());
    }
    assert!(wait_until(Duration::from_secs(2), || h
        .counters()
        .packets_in
        == 5));
    assert_eq!(h.counters().bytes_in, 5 * pkt.len() as u64);

    let t0 = Instant::now();
    h.stop();
    let took = t0.elapsed();
    assert!(took < Duration::from_secs(5), "stop tardó {took:?}");

    // El descriptor sigue abierto, con sus indicadores originales, y ya
    // nadie lo lee: lo que escribe la aplicación queda en la cola.
    // SAFETY: fcntl sobre un entero.
    assert_ne!(
        unsafe { libc::fcntl(engine_fd, libc::F_GETFD) },
        -1,
        "el motor cerró el descriptor"
    );
    assert_eq!(
        unsafe { libc::fcntl(engine_fd, libc::F_GETFL) },
        flags_before
    );
    // SAFETY: búfer válido.
    unsafe { libc::write(app_fd, pkt.as_ptr().cast(), pkt.len()) };
    std::thread::sleep(Duration::from_millis(200));
    let mut buf = [0u8; 2048];
    // SAFETY: búfer válido; MSG_DONTWAIT para no bloquear.
    let n = unsafe {
        libc::recv(
            engine_fd,
            buf.as_mut_ptr().cast(),
            buf.len(),
            libc::MSG_DONTWAIT,
        )
    };
    assert_eq!(
        n as usize,
        pkt.len(),
        "el paquete posterior a stop no lo consumió el motor"
    );
    // SAFETY: cerramos nosotros, como haría el servicio VPN.
    unsafe {
        libc::close(engine_fd);
        libc::close(app_fd);
    }
}

#[test]
fn invalid_fd_is_rejected() {
    assert!(TunFd::new(-1).is_err());
    assert!(TunFd::new(987_654).is_err());
}

#[test]
fn jni_helpers_tolerate_unknown_handles() {
    assert_eq!(jni_api::stats_handle(123_456_789), "{}");
    jni_api::stop_handle(123_456_789);
    jni_api::stop_handle(-5);
    jni_api::network_changed_handle(0);
    let v: serde_json::Value = serde_json::from_str(&jni_api::version_json()).unwrap();
    assert!(v.get("engine").is_some());
}

#[test]
fn route_codes_match_contract() {
    // NativeEngine.route(requested, active, verified, proto)
    assert_eq!(unbound_policy::route_codes(1, 1, true, 0), 1);
    assert_eq!(unbound_policy::route_codes(1, 1, true, 1), 0);
    assert_eq!(unbound_policy::route_codes(2, 2, true, 1), 2);
    assert_eq!(unbound_policy::route_codes(2, 2, false, 0), 0);
    assert_eq!(unbound_policy::route_codes(1, 2, true, 0), 0);
}
