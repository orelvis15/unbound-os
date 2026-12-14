//! Runtime de Arti con sockets protegidos.
//!
//! Todo socket TCP que abre Arti (guardias, puentes, directorios) se crea
//! aquí con `socket2`, se pasa a `protect(fd)` **antes** de `connect`, y solo
//! entonces se conecta de forma asíncrona. Si `protect` falla, el socket se
//! cierra sin haber enviado nada. UDP se deniega (Arti no lo necesita).
//! El resto del runtime es el de tokio + rustls.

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
pub fn protected_runtime(protector: Protector) -> io::Result<ProtectedRuntime> {
    let base = TokioRustlsRuntime::current()?;
    Ok(CompoundRuntime::new(
        base.clone(),
        base.clone(),
        base.clone(),
        ProtectedTcp { protector },
        base.clone(),
        base,
        DenyUdp,
    ))
}

/// Proveedor TCP que protege cada socket antes de conectarlo.
#[derive(Clone)]
pub struct ProtectedTcp {
    protector: Protector,
}

/// Flujo TCP conectado y protegido.
pub struct ProtectedStream {
    inner: Compat<tokio::net::TcpStream>,
}

impl AsyncRead for ProtectedStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut [u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl AsyncWrite for ProtectedStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_close(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_close(cx)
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
        let stream = connect_protected(&self.protector, *addr).await?;
        Ok(ProtectedStream {
            inner: stream.compat(),
        })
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
