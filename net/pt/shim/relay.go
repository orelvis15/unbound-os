package shim

import (
	"bufio"
	"context"
	"crypto/rand"
	"crypto/subtle"
	"encoding/binary"
	"encoding/hex"
	"io"
	"net"
	"net/netip"
	"net/url"
	"os"
	"runtime"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"
	"syscall"
	"time"

	"golang.org/x/net/dns/dnsmessage"
)

// relay es el SOCKS5 por el que sale todo lo de snowflake.
//
// snowflake no usa la función de conexión que recibe un transporte: abre sus
// propios sockets y fuera de la VPN no pasarían por protect. Lo único que se
// le puede indicar es un SOCKS5, y este es el suyo:
//
//   - Escucha en 127.0.0.1 con una contraseña de esta ejecución, y los
//     datagramas tienen que salir de un socket de este mismo proceso: otra app
//     del teléfono no puede usarlo para saltarse la VPN.
//   - TCP: solo a los servidores HTTPS de los puentes configurados.
//   - UDP: los voluntarios de snowflake pueden estar en cualquier dirección
//     pública. Nunca en la red local: una respuesta maliciosa haría que el
//     teléfono sondeara el router o los equipos de casa.
//   - DNS: snowflake pregunta en claro a 1.1.1.1 por sus servidores STUN. No
//     sale: se contesta aquí con el DNS del sistema y solo para esos nombres.
type relay struct {
	s          *Server
	ln         net.Listener
	user, pass string
	// hosts: destinos TCP, "nombre:puerto" en minúsculas.
	hosts map[string]bool
	// stun: nombres por los que se puede preguntar.
	stun map[string]bool

	mu    sync.Mutex
	names map[string]answer
}

type answer struct {
	addrs []netip.Addr
	until time.Time
}

const (
	cmdAssociate = 3
	// Los paquetes de WebRTC no llegan a la MTU; uno que llene el búfer sobra.
	maxDatagram = 2048
	nameTTL     = 10 * time.Minute
	// snowflake solo espera un segundo a su DNS: los nombres se piden antes.
	primeTimeout = 5 * time.Second
	dnsPort      = 53
)

// associateCheck es cada cuánto se mira si el cliente de una asociación UDP
// sigue abierto: snowflake cierra su socket UDP, pero nunca la conexión de
// control. Variable solo para las pruebas.
var associateCheck = 10 * time.Second

// PacketListener abre un socket UDP de salida, ya protegido.
type PacketListener func(ctx context.Context) (*net.UDPConn, error)

func (s *Server) startRelay() error {
	var secret [32]byte
	if _, err := rand.Read(secret[:]); err != nil {
		return err
	}
	ln, err := net.Listen("tcp4", "127.0.0.1:0")
	if err != nil {
		return err
	}
	s.relay.ln = ln
	s.relay.user = hex.EncodeToString(secret[:16])
	s.relay.pass = hex.EncodeToString(secret[16:])
	s.wg.Add(1)
	go func() {
		defer s.wg.Done()
		s.accept(ln, s.relay.handle)
	}()
	return nil
}

func (r *relay) url() *url.URL {
	return &url.URL{Scheme: "socks5", User: url.UserPassword(r.user, r.pass), Host: r.ln.Addr().String()}
}

func (r *relay) handle(c net.Conn) {
	_ = c.SetDeadline(time.Now().Add(handshakeTimeout))
	br := bufio.NewReader(c)
	user, pass, ok := readAuth(c, br)
	if !ok {
		return
	}
	if subtle.ConstantTimeCompare(user, []byte(r.user))&subtle.ConstantTimeCompare(pass, []byte(r.pass)) != 1 {
		_, _ = c.Write([]byte{1, 1})
		return
	}
	if _, err := c.Write([]byte{1, 0}); err != nil {
		return
	}
	var req [4]byte
	if _, err := io.ReadFull(br, req[:]); err != nil || req[0] != socksVer {
		return
	}
	host, port, ok := readTarget(br, req[3])
	if !ok {
		_ = reply(c, repAtypUnsup)
		return
	}
	switch req[1] {
	case cmdConnect:
		r.connect(c, br, net.JoinHostPort(strings.ToLower(host), strconv.Itoa(int(port))))
	case cmdAssociate:
		r.associate(c)
	default:
		_ = reply(c, repCmdUnsup)
	}
}

func (r *relay) connect(c net.Conn, br *bufio.Reader, target string) {
	if !r.hosts[target] {
		_ = reply(c, repNotAllowed)
		return
	}
	_ = c.SetDeadline(time.Now().Add(bridgeTimeout))
	remote, err := r.s.dialRemote("tcp", target)
	if err != nil {
		_ = reply(c, repHostUnr)
		return
	}
	defer remote.Close()
	if !r.s.track(remote) {
		return
	}
	defer r.s.untrack(remote)
	if err := reply(c, repSucceeded); err != nil {
		return
	}
	_ = c.SetDeadline(time.Time{})
	splice(c, br, remote)
}

// associate atiende UDP ASSOCIATE (RFC 1928, apartado 7): un socket local para
// snowflake y otro de salida, hasta que se cierre uno de los extremos.
func (r *relay) associate(c net.Conn) {
	in, err := net.ListenUDP("udp4", &net.UDPAddr{IP: net.IPv4(127, 0, 0, 1)})
	if err != nil {
		_ = reply(c, repFailure)
		return
	}
	defer in.Close()
	if r.s.listen == nil {
		_ = reply(c, repFailure)
		return
	}
	out, err := r.s.listen(r.s.ctx)
	if err != nil {
		_ = reply(c, repFailure)
		return
	}
	defer out.Close()
	if !r.s.track(in) || !r.s.track(out) {
		return
	}
	defer r.s.untrack(in)
	defer r.s.untrack(out)
	local := in.LocalAddr().(*net.UDPAddr).AddrPort()
	msg := append([]byte{socksVer, repSucceeded, 0}, encodeAddr(local)...)
	if _, err := c.Write(msg); err != nil {
		return
	}
	_ = c.SetDeadline(time.Time{})

	var client atomic.Pointer[netip.AddrPort]
	var wg sync.WaitGroup
	end := make(chan struct{})
	var once sync.Once
	run := func(f func()) {
		wg.Add(1)
		go func() {
			defer wg.Done()
			defer once.Do(func() { close(end) })
			defer func() { _ = recover() }()
			f()
		}()
	}
	run(func() { _, _ = io.Copy(io.Discard, c) })
	run(func() { r.outbound(in, out, local.Port(), &client) })
	run(func() { inbound(in, out, &client) })
	tick := time.NewTicker(associateCheck)
	defer tick.Stop()
	for alive := true; alive; {
		select {
		case <-end:
			alive = false
		case <-r.s.ctx.Done():
			alive = false
		case <-tick.C:
			alive = ownPeer(local.Port()) != 0
		}
	}
	c.Close()
	in.Close()
	out.Close()
	wg.Wait()
}

// outbound lleva los datagramas de snowflake a la red.
func (r *relay) outbound(in, out *net.UDPConn, port uint16, client *atomic.Pointer[netip.AddrPort]) {
	buf := make([]byte, maxDatagram)
	for {
		n, from, err := in.ReadFromUDPAddrPort(buf)
		if err != nil {
			return
		}
		switch known := client.Load(); {
		case known != nil && from != *known:
			continue
		case known == nil:
			if ownPeer(port) != from.Port() {
				continue
			}
			client.Store(&from)
		}
		dst, data, ok := splitDatagram(buf[:n])
		if !ok || n == len(buf) {
			continue
		}
		if dst.Port() == dnsPort {
			q := append([]byte(nil), data...)
			// Resolver puede tardar y por este socket pueden ir más paquetes.
			r.s.wg.Add(1)
			go func() {
				defer r.s.wg.Done()
				defer func() { _ = recover() }()
				if a := r.resolve(q); a != nil {
					_, _ = in.WriteToUDPAddrPort(joinDatagram(dst, a), from)
				}
			}()
			continue
		}
		if peerAllowed(dst.Addr()) {
			_, _ = out.WriteToUDPAddrPort(data, dst)
		}
	}
}

// inbound devuelve a snowflake lo que llega de la red. No se filtra por
// remitente: WebRTC autentica cada paquete y medir el tipo de NAT consiste en
// recibir de una dirección a la que no se ha escrito.
func inbound(in, out *net.UDPConn, client *atomic.Pointer[netip.AddrPort]) {
	buf := make([]byte, maxDatagram)
	for {
		n, from, err := out.ReadFromUDPAddrPort(buf)
		if err != nil {
			return
		}
		to := client.Load()
		if to == nil || n == len(buf) {
			continue
		}
		_, _ = in.WriteToUDPAddrPort(joinDatagram(netip.AddrPortFrom(from.Addr().Unmap(), from.Port()), buf[:n]), *to)
	}
}

// peerAllowed es una variable solo para que las pruebas usen 127.0.0.1.
var peerAllowed = publicAddr

var reserved = []netip.Prefix{
	netip.MustParsePrefix("0.0.0.0/8"),
	netip.MustParsePrefix("100.64.0.0/10"), // NAT del operador
	netip.MustParsePrefix("192.0.0.0/24"),
	netip.MustParsePrefix("198.18.0.0/15"), // direcciones ficticias del túnel
	netip.MustParsePrefix("240.0.0.0/4"),
}

// publicAddr descarta la red local, el propio teléfono y los rangos reservados.
func publicAddr(a netip.Addr) bool {
	a = a.Unmap()
	if !a.IsGlobalUnicast() || a.IsPrivate() || a.Zone() != "" {
		return false
	}
	for _, p := range reserved {
		if p.Contains(a) {
			return false
		}
	}
	return true
}

// prime pide los nombres antes de que snowflake pregunte por ellos.
func (r *relay) prime(names []string) {
	done := make(chan struct{})
	go func() {
		defer close(done)
		var wg sync.WaitGroup
		for _, n := range names {
			wg.Add(1)
			go func() {
				defer wg.Done()
				r.lookup(n)
			}()
		}
		wg.Wait()
	}()
	select {
	case <-done:
	case <-r.s.ctx.Done():
	case <-time.After(primeTimeout):
	}
}

func (r *relay) lookup(name string) []netip.Addr {
	r.mu.Lock()
	a, ok := r.names[name]
	r.mu.Unlock()
	if ok && time.Now().Before(a.until) {
		return a.addrs
	}
	addrs := r.s.lookup(name)
	if len(addrs) > 0 {
		r.mu.Lock()
		r.names[name] = answer{addrs, time.Now().Add(nameTTL)}
		r.mu.Unlock()
	}
	return addrs
}

// resolve contesta una consulta DNS de snowflake. nil si no es una consulta.
func (r *relay) resolve(query []byte) []byte {
	var p dnsmessage.Parser
	h, err := p.Start(query)
	if err != nil || h.Response {
		return nil
	}
	q, err := p.Question()
	if err != nil {
		return nil
	}
	m := dnsmessage.Message{
		Header:    dnsmessage.Header{ID: h.ID, Response: true, RecursionDesired: h.RecursionDesired, RecursionAvailable: true},
		Questions: []dnsmessage.Question{q},
	}
	name := strings.ToLower(strings.TrimSuffix(q.Name.String(), "."))
	var addrs []netip.Addr
	if ip, err := netip.ParseAddr(name); err == nil {
		// snowflake también pregunta por las IP, como si fueran nombres.
		addrs = []netip.Addr{ip}
	} else if r.stun[name] {
		addrs = r.lookup(name)
	} else {
		m.RCode = dnsmessage.RCodeNameError
	}
	for _, a := range addrs {
		rh := dnsmessage.ResourceHeader{Name: q.Name, Type: q.Type, Class: dnsmessage.ClassINET, TTL: 60}
		switch {
		case a.Is4() && q.Type == dnsmessage.TypeA:
			m.Answers = append(m.Answers, dnsmessage.Resource{Header: rh, Body: &dnsmessage.AResource{A: a.As4()}})
		case a.Is6() && q.Type == dnsmessage.TypeAAAA:
			m.Answers = append(m.Answers, dnsmessage.Resource{Header: rh, Body: &dnsmessage.AAAAResource{AAAA: a.As16()}})
		}
	}
	out, err := m.Pack()
	if err != nil {
		return nil
	}
	return out
}

// splitDatagram separa la cabecera SOCKS5 de un datagrama. Sin fragmentos ni
// nombres: snowflake no los usa.
func splitDatagram(b []byte) (netip.AddrPort, []byte, bool) {
	if len(b) < 4 || b[0] != 0 || b[1] != 0 || b[2] != 0 {
		return netip.AddrPort{}, nil, false
	}
	size := map[byte]int{atypIPv4: 4, atypIPv6: 16}[b[3]]
	rest := b[4:]
	if size == 0 || len(rest) < size+2 {
		return netip.AddrPort{}, nil, false
	}
	ip, _ := netip.AddrFromSlice(rest[:size])
	port := binary.BigEndian.Uint16(rest[size:])
	if port == 0 {
		return netip.AddrPort{}, nil, false
	}
	return netip.AddrPortFrom(ip.Unmap(), port), rest[size+2:], true
}

func joinDatagram(from netip.AddrPort, data []byte) []byte {
	return append(append([]byte{0, 0, 0}, encodeAddr(from)...), data...)
}

func encodeAddr(a netip.AddrPort) []byte {
	atyp := byte(atypIPv4)
	if a.Addr().Is6() {
		atyp = atypIPv6
	}
	return binary.BigEndian.AppendUint16(append([]byte{atyp}, a.Addr().AsSlice()...), a.Port())
}

// ownPeer devuelve el puerto del socket UDP de este proceso conectado a
// 127.0.0.1:port, o 0 si no hay ninguno. Los sockets de otra app no están
// entre los descriptores de este proceso.
func ownPeer(port uint16) uint16 {
	dir := "/proc/self/fd"
	if runtime.GOOS == "darwin" {
		dir = "/dev/fd"
	}
	d, err := os.Open(dir)
	if err != nil {
		return 0
	}
	// Solo los nombres: os.ReadDir consulta cada entrada, y un descriptor que
	// se cierra entretanto (o, en macOS, uno que no lo admite) lo haría fallar.
	names, _ := d.Readdirnames(-1)
	d.Close()
	for _, name := range names {
		fd, err := strconv.Atoi(name)
		if err != nil {
			continue
		}
		peer, err := syscall.Getpeername(fd)
		if err != nil || !isLoopback(peer, port) {
			continue
		}
		if t, err := syscall.GetsockoptInt(fd, syscall.SOL_SOCKET, syscall.SO_TYPE); err != nil || t != syscall.SOCK_DGRAM {
			continue
		}
		if own, err := syscall.Getsockname(fd); err == nil {
			if a, ok := own.(*syscall.SockaddrInet4); ok {
				return uint16(a.Port)
			}
		}
	}
	return 0
}

func isLoopback(sa syscall.Sockaddr, port uint16) bool {
	a, ok := sa.(*syscall.SockaddrInet4)
	return ok && a.Port == int(port) && a.Addr == [4]byte{127, 0, 0, 1}
}
