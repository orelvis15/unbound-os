//! Runtime de Arti con sockets protegidos.
//!
//! Todo socket TCP que abre Arti (guardias, puentes, directorios) se crea
//! aquí con `socket2`, se pasa a `protect(fd)` **antes** de `connect`, y solo
//! entonces se conecta de forma asíncrona. Si `protect` falla, el socket se
//! cierra sin haber enviado nada. UDP se deniega (Arti no lo necesita).
//! El resto del runtime es el de tokio + rustls.
//!
//! Con salida por la malla ([`Egress::Mesh`]) no se abre ningún socket de red:
//! cada conexión es un socket local que el servicio de malla une con una
//! pasarela ([`Protector::egress_dial`]). Si no hay pasarela, falla.

use std::io;
use std::net::SocketAddr;
use std::os::fd::AsRawFd;
use std::pin::Pin;
use std::task::{Context, Poll};

use async_trait::async_trait;
use futures::io::{AsyncRead, AsyncWrite};
use futures::stream;
use socket2::{Domain, Protocol, Socket, Type};
use tokio_util::compat::{Compat, TokioAsyncReadCompatExt};
use tor_rtcompat::tokio::TokioRustlsRuntime;
use tor_rtcompat::{
    CompoundRuntime, NetStreamListener, NetStreamProvider, StreamOps, TcpConnectOptions,
    TcpListenOptions, UdpProvider,
};

use super::Protector;
use crate::config::Egress;

/// Runtime de Arti: tokio + rustls, TCP protegido y UDP denegado.
pub type ProtectedRuntime = CompoundRuntime<
    TokioRustlsRuntime,
    TokioRustlsRuntime,
    TokioRustlsRuntime,
    ProtectedTcp,
    TokioRustlsRuntime,
    TokioRustlsRuntime,
    DenyUdp,
>;

/// Construye el runtime sobre el runtime tokio actual.
pub fn protected_runtime(protector: Protector, egress: Egress) -> io::Result<ProtectedRuntime> {
    let base = TokioRustlsRuntime::current()?;
    Ok(CompoundRuntime::new(
        base.clone(),
        base.clone(),
        base.clone(),
        ProtectedTcp { protector, egress },
        base.clone(),
        base,
        DenyUdp,
    ))
}

/// Proveedor TCP que protege cada socket antes de conectarlo.
#[derive(Clone)]
pub struct ProtectedTcp {
    protector: Protector,
    egress: Egress,
}

/// Flujo TCP conectado y protegido, o socket local hacia una pasarela de la malla.
pub struct ProtectedStream {
    inner: Inner,
}

enum Inner {
    Tcp(Compat<tokio::net::TcpStream>),
    Mesh(Compat<tokio::net::UnixStream>),
}

impl AsyncRead for ProtectedStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut [u8],
    ) -> Poll<io::Result<usize>> {
        match &mut self.inner {
            Inner::Tcp(s) => Pin::new(s).poll_read(cx, buf),
            Inner::Mesh(s) => Pin::new(s).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for ProtectedStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match &mut self.inner {
            Inner::Tcp(s) => Pin::new(s).poll_write(cx, buf),
            Inner::Mesh(s) => Pin::new(s).poll_write(cx, buf),
        }
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match &mut self.inner {
            Inner::Tcp(s) => Pin::new(s).poll_flush(cx),
            Inner::Mesh(s) => Pin::new(s).poll_flush(cx),
        }
    }

    fn poll_close(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match &mut self.inner {
            Inner::Tcp(s) => Pin::new(s).poll_close(cx),
            Inner::Mesh(s) => Pin::new(s).poll_close(cx),
        }
    }
}

impl StreamOps for ProtectedStream {}

/// Escucha nunca construida: el motor no acepta conexiones entrantes.
pub struct NoListener(());

impl NetStreamListener<SocketAddr> for NoListener {
    type Stream = ProtectedStream;
    type Incoming = stream::Empty<io::Result<(ProtectedStream, SocketAddr)>>;

    fn incoming(self) -> Self::Incoming {
        stream::empty()
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// Crea, protege y conecta un socket TCP.
pub(crate) async fn connect_protected(
    protector: &Protector,
    addr: SocketAddr,
) -> io::Result<tokio::net::TcpStream> {
    let sock = Socket::new(Domain::for_address(addr), Type::STREAM, Some(Protocol::TCP))?;
    sock.set_nonblocking(true)?;
    let fd = sock.as_raw_fd();
    let p = protector.clone();
    let (sock, ok) = tokio::task::spawn_blocking(move || {
        let ok = p.protect(fd);
        (sock, ok)
    })
    .await
    .map_err(|_| io::Error::other("protect task"))?;
    if !ok {
        drop(sock); // cerrado sin conectar ni enviar
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "protect-failed",
        ));
    }
    let std_stream = std::net::TcpStream::from(sock);
    let tcp = tokio::net::TcpSocket::from_std_stream(std_stream);
    let stream = tcp.connect(addr).await?;
    let _ = stream.set_nodelay(true);
    Ok(stream)
}

/// Pide al servicio de malla una conexión con `addr` a través de una pasarela.
pub(crate) async fn connect_mesh(
    protector: &Protector,
    addr: SocketAddr,
) -> io::Result<tokio::net::UnixStream> {
    let p = protector.clone();
    let fd = tokio::task::spawn_blocking(move || p.egress_dial(addr))
        .await
        .map_err(|_| io::Error::other("egress task"))?
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "no-mesh-gateway"))?;
    let std_stream = std::os::unix::net::UnixStream::from(fd);
    std_stream.set_nonblocking(true)?;
    tokio::net::UnixStream::from_std(std_stream)
}

#[async_trait]
impl NetStreamProvider<SocketAddr> for ProtectedTcp {
    type Stream = ProtectedStream;
    type Listener = NoListener;
    type ConnectOptions = TcpConnectOptions;
    type ListenOptions = TcpListenOptions;

    async fn connect(
        &self,
        addr: &SocketAddr,
        _options: &TcpConnectOptions,
    ) -> io::Result<ProtectedStream> {
        let inner = match self.egress {
            Egress::Network => {
                Inner::Tcp(connect_protected(&self.protector, *addr).await?.compat())
            }
            Egress::Mesh => Inner::Mesh(connect_mesh(&self.protector, *addr).await?.compat()),
        };
        Ok(ProtectedStream { inner })
    }

    async fn listen(
        &self,
        _addr: &SocketAddr,
        _options: &TcpListenOptions,
    ) -> io::Result<NoListener> {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// Proveedor UDP que siempre falla: ningún datagrama sin proteger.
#[derive(Clone, Copy, Debug)]
pub struct DenyUdp;

/// Tipo vacío: nunca existe un socket UDP de Arti.
pub enum NoUdpSocket {}

#[async_trait]
impl tor_rtcompat::UdpSocket for NoUdpSocket {
    async fn recv(&self, _buf: &mut [u8]) -> io::Result<(usize, SocketAddr)> {
        match *self {}
    }

    async fn send(&self, _buf: &[u8], _target: &SocketAddr) -> io::Result<usize> {
        match *self {}
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        match *self {}
    }
}

#[async_trait]
impl UdpProvider for DenyUdp {
    type UdpSocket = NoUdpSocket;

    async fn bind(&self, _addr: &SocketAddr) -> io::Result<NoUdpSocket> {
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "udp-denied",
        ))
    }
}

#[cfg(test)]
mod mesh_tests {
    use std::os::fd::{IntoRawFd, RawFd};
    use std::os::unix::net::UnixStream as StdUnix;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use futures::{AsyncReadExt, AsyncWriteExt};

    use super::*;
    use crate::Callbacks;

    /// Callbacks con una «pasarela» de eco local y contadores.
    #[derive(Default)]
    struct Gateway {
        protects: AtomicUsize,
        dials: Mutex<Vec<SocketAddr>>,
        refuse: bool,
    }

    impl Callbacks for Gateway {
        fn protect(&self, _fd: RawFd) -> bool {
            self.protects.fetch_add(1, Ordering::SeqCst);
            true
        }
        fn egress_dial(&self, target: SocketAddr) -> Option<RawFd> {
            self.dials.lock().unwrap().push(target);
            if self.refuse {
                return None;
            }
            let (ours, theirs) = StdUnix::pair().ok()?;
            std::thread::spawn(move || {
                let mut r = theirs.try_clone().unwrap();
                let mut w = theirs;
                let _ = std::io::copy(&mut r, &mut w);
            });
            Some(ours.into_raw_fd())
        }
        fn owner_uid(&self, _p: u8, _s: SocketAddr, _d: SocketAddr) -> i32 {
            -1
        }
        fn on_state(&self, _g: u64, _s: unbound_policy::State, _c: &str) {}
    }

    fn tcp(gw: &Arc<Gateway>, egress: Egress) -> ProtectedTcp {
        ProtectedTcp {
            protector: Protector::new(gw.clone()),
            egress,
        }
    }

    #[tokio::test]
    async fn mesh_egress_goes_through_the_gateway_and_opens_no_socket() {
        let gw = Arc::new(Gateway::default());
        let relay: SocketAddr = "198.51.100.7:9001".parse().unwrap();
        let mut s = tcp(&gw, Egress::Mesh)
            .connect(&relay, &TcpConnectOptions::default())
            .await
            .unwrap();
        s.write_all(b"hola, guardia").await.unwrap();
        let mut back = [0u8; 13];
        s.read_exact(&mut back).await.unwrap();
        assert_eq!(&back, b"hola, guardia");
        assert_eq!(*gw.dials.lock().unwrap(), vec![relay]);
        // Ningún socket de red: nada que proteger.
        assert_eq!(gw.protects.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn without_a_gateway_mesh_egress_fails_instead_of_using_the_network() {
        let gw = Arc::new(Gateway {
            refuse: true,
            ..Default::default()
        });
        // Un destino que aceptaría la conexión por la red.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let err = match tcp(&gw, Egress::Mesh)
            .connect(&addr, &TcpConnectOptions::default())
            .await
        {
            Ok(_) => panic!("conectó sin pasarela"),
            Err(e) => e,
        };
        assert_eq!(err.kind(), io::ErrorKind::NotConnected);
        assert_eq!(gw.protects.load(Ordering::SeqCst), 0);
        listener.set_nonblocking(true).unwrap();
        assert!(listener.accept().is_err(), "llegó algo por la red");
    }

    #[tokio::test]
    async fn network_egress_never_asks_the_mesh() {
        let gw = Arc::new(Gateway::default());
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let _s = tcp(&gw, Egress::Network)
            .connect(&addr, &TcpConnectOptions::default())
            .await
            .unwrap();
        assert!(gw.dials.lock().unwrap().is_empty());
        assert_eq!(gw.protects.load(Ordering::SeqCst), 1);
    }
}
