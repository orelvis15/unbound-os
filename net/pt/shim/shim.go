// Package shim ejecuta transportes conectables de Tor (lyrebird) dentro del
// proceso del túnel, detrás de un SOCKS5 local que solo atiende a Arti.
//
// Garantías:
//
//   - El SOCKS5 escucha en 127.0.0.1 y exige el secreto de esta ejecución
//     (32 octetos aleatorios que genera el motor) en los argumentos PT, que
//     Arti envía como usuario y contraseña SOCKS (pt-spec). Otra app del
//     teléfono no puede usarlo para salir sin pasar por la VPN.
//   - Solo conecta con las direcciones de los puentes configurados: el
//     destino CONNECT tiene que coincidir con el del puente indicado.
//   - Cada socket saliente pasa por la función de protección (VpnService.protect)
//     antes de conectar; si falla, no se conecta. snowflake abre los suyos: va
//     obligado por un segundo SOCKS5 que cumple esta regla (relay.go).
//   - Solo resuelve los nombres de un puente webtunnel (el de su URL) o
//     snowflake (sus fachadas HTTPS y sus servidores STUN), con la función que
//     le da el motor: el DNS de la red física, como haría un navegador. Los
//     puentes obfs4 van por IP y cualquier otro nombre se rechaza.
//   - No escribe nada en la salida estándar: goptlib anota ahí la dirección de
//     los puentes.
package shim

import (
	"bufio"
	"context"
	"crypto/subtle"
	"encoding/binary"
	"encoding/hex"
	"errors"
	"fmt"
	"io"
	"net"
	"net/netip"
	"net/url"
	"os"
	"regexp"
	"strings"
	"sync"
	"syscall"
	"time"

	pt "gitlab.torproject.org/tpo/anti-censorship/pluggable-transports/goptlib"
	"gitlab.torproject.org/tpo/anti-censorship/pluggable-transports/lyrebird/transports/base"
	"gitlab.torproject.org/tpo/anti-censorship/pluggable-transports/lyrebird/transports/obfs4"
	"gitlab.torproject.org/tpo/anti-censorship/pluggable-transports/lyrebird/transports/webtunnel"
)

func init() {
	// webtunnel registra con pt.Log el nombre del sitio de cada conexión.
	pt.Stdout = io.Discard
}

// TokenArg es el argumento PT que lleva el secreto y el índice del puente.
const TokenArg = "unbound"

const (
	maxBridges       = 64
	handshakeTimeout = 10 * time.Second
	dialTimeout      = 30 * time.Second
	// Una dirección que no contesta no consume todo el tiempo de las demás.
	addrTimeout = 10 * time.Second
	// Resolver y saludar al puente: webtunnel no pone límite propio.
	bridgeTimeout = 60 * time.Second
	// Lo que se espera al otro sentido cuando uno ya terminó.
	lingerTimeout = 5 * time.Second
	maxAddrs      = 8
)

// Dialer abre una conexión; deja de intentarlo si se cancela el contexto.
type Dialer func(ctx context.Context, network, addr string) (net.Conn, error)

// Resolver devuelve las direcciones de un nombre por la red física. Puede
// tardar lo que tarde el DNS del sistema.
type Resolver func(host string) []netip.Addr

// Bridge es un puente con transporte tal como lo configura el motor.
type Bridge struct {
	// ID: 16 caracteres hexadecimales, estable para un mismo puente (el motor
	// lo deriva de transporte, dirección y huella). Arti lo envía tras el
	// secreto; no depende del orden de la lista.
	ID        string            `json:"id"`
	Transport string            `json:"transport"`
	Addr      string            `json:"addr"`
	Args      map[string]string `json:"args"`
}

// Config es la configuración de una ejecución.
type Config struct {
	// Token: 32 octetos en hexadecimal (64 caracteres en minúscula).
	Token   string   `json:"token"`
	Bridges []Bridge `json:"bridges"`
	// LowMemory limita el montón de Go (teléfonos de 2–3 GB).
	LowMemory bool `json:"low_memory"`
}

// Supported indica si el transporte se ejecuta en proceso.
func Supported(name string) bool {
	_, ok := factories()[name]
	return ok || name == snowflakeName
}

func factories() map[string]base.Transport {
	return map[string]base.Transport{
		"obfs4":     &obfs4.Transport{},
		"webtunnel": webtunnel.Transport,
	}
}

const snowflakeName = "snowflake"

type entry struct {
	// addr identifica el puente ante Arti; en webtunnel y snowflake es de relleno.
	addr netip.AddrPort
	// remote es el único destino al que puede conectar el transporte con dial;
	// vacío en snowflake, que va por el relé.
	remote string
	open   func(dial base.DialFunc) (net.Conn, error)
	// snowflake, en vez de open, si lo es.
	snowflake *sfBridge
}

// Server es el SOCKS5 local con sus puentes.
type Server struct {
	ln      net.Listener
	token   []byte
	bridges map[string]entry
	dial    Dialer
	listen  PacketListener
	resolve Resolver
	// relay es nil si no hay puentes snowflake.
	relay *relay
	// ctx se cancela en Close: corta conexiones a medio abrir y consultas.
	ctx    context.Context
	cancel context.CancelFunc

	mu      sync.Mutex
	conns   map[net.Conn]struct{}
	lookups map[string]*lookup
	closed  bool
	wg      sync.WaitGroup
}

// lookup es una consulta en curso; las conexiones que piden el mismo nombre
// la comparten.
type lookup struct {
	done  chan struct{}
	addrs []netip.Addr
}

var (
	tokenRe = regexp.MustCompile(`^[0-9a-f]{64}$`)
	idRe    = regexp.MustCompile(`^[0-9a-f]{16}$`)
)

// New valida la configuración y empieza a escuchar en 127.0.0.1.
//
// Con resolve nil, un puente que necesite resolver su nombre no conecta; con
// listen nil, los de snowflake tampoco.
func New(cfg Config, dial Dialer, listen PacketListener, resolve Resolver) (*Server, error) {
	if !tokenRe.MatchString(cfg.Token) {
		return nil, errors.New("token")
	}
	token, _ := hex.DecodeString(cfg.Token)
	if len(cfg.Bridges) == 0 || len(cfg.Bridges) > maxBridges {
		return nil, errors.New("bridges")
	}
	fs := factories()
	s := &Server{token: token, dial: dial, listen: listen, resolve: resolve,
		conns: map[net.Conn]struct{}{}, lookups: map[string]*lookup{}, bridges: map[string]entry{}}
	for i, b := range cfg.Bridges {
		if !idRe.MatchString(b.ID) {
			return nil, fmt.Errorf("bridge %d: id", i)
		}
		if _, dup := s.bridges[b.ID]; dup {
			return nil, fmt.Errorf("bridge %d: id repetido", i)
		}
		if !Supported(b.Transport) {
			return nil, fmt.Errorf("bridge %d: transport", i)
		}
		ap, err := netip.ParseAddrPort(b.Addr)
		if err != nil || ap.Port() == 0 {
			return nil, fmt.Errorf("bridge %d: addr", i)
		}
		ap = netip.AddrPortFrom(ap.Addr().Unmap(), ap.Port())
		if b.Transport == snowflakeName {
			a, err := parseSnowflake(b.Args)
			if err != nil {
				return nil, fmt.Errorf("bridge %d: args", i)
			}
			if s.relay == nil {
				s.relay = &relay{s: s, hosts: map[string]bool{}, stun: map[string]bool{}, names: map[string]answer{}}
			}
			for _, h := range a.hosts {
				s.relay.hosts[h] = true
			}
			for _, n := range a.stun {
				s.relay.stun[n] = true
			}
			s.bridges[b.ID] = entry{addr: ap, snowflake: &sfBridge{s: s, args: a}}
			continue
		}
		cf, err := fs[b.Transport].ClientFactory("")
		if err != nil {
			return nil, fmt.Errorf("bridge %d: factory", i)
		}
		args := pt.Args{}
		for k, v := range b.Args {
			args.Add(k, v)
		}
		parsed, err := cf.ParseArgs(&args)
		if err != nil {
			return nil, fmt.Errorf("bridge %d: args", i)
		}
		remote := ap.String()
		if b.Transport == "webtunnel" {
			var ok bool
			if remote, ok = webtunnelRemote(b.Args); !ok {
				return nil, fmt.Errorf("bridge %d: url", i)
			}
		}
		s.bridges[b.ID] = entry{addr: ap, remote: remote, open: func(dial base.DialFunc) (net.Conn, error) {
			return cf.Dial("tcp", ap.String(), dial, parsed)
		}}
	}
	ln, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		return nil, err
	}
	s.ln = ln
	s.ctx, s.cancel = context.WithCancel(context.Background())
	if s.relay != nil {
		if err := s.startRelay(); err != nil {
			ln.Close()
			return nil, err
		}
	}
	s.wg.Add(1)
	go func() {
		defer s.wg.Done()
		s.accept(ln, s.handle)
	}()
	return s, nil
}

// Addr es la dirección del SOCKS5 local ("127.0.0.1:puerto").
func (s *Server) Addr() string { return s.ln.Addr().String() }

// Close deja de escuchar, corta las conexiones abiertas y espera a que acaben.
func (s *Server) Close() {
	s.mu.Lock()
	if s.closed {
		s.mu.Unlock()
		return
	}
	s.closed = true
	s.cancel()
	s.ln.Close()
	if s.relay != nil {
		s.relay.ln.Close()
	}
	for c := range s.conns {
		c.Close()
	}
	s.mu.Unlock()
	s.wg.Wait()
}

func (s *Server) track(c net.Conn) bool {
	s.mu.Lock()
	defer s.mu.Unlock()
	if s.closed {
		return false
	}
	s.conns[c] = struct{}{}
	return true
}

func (s *Server) untrack(c net.Conn) {
	s.mu.Lock()
	delete(s.conns, c)
	s.mu.Unlock()
}

func (s *Server) accept(ln net.Listener, handle func(net.Conn)) {
	for {
		c, err := ln.Accept()
		if err != nil {
			var ne net.Error
			if errors.As(err, &ne) && ne.Timeout() {
				continue
			}
			return
		}
		if !s.track(c) {
			c.Close()
			return
		}
		s.wg.Add(1)
		go func() {
			defer s.wg.Done()
			defer s.untrack(c)
			defer c.Close()
			// Un pánico en un transporte no debe tumbar el proceso del túnel.
			defer func() { _ = recover() }()
			handle(c)
		}()
	}
}

// SOCKS5 (RFC 1928) con usuario y contraseña (RFC 1929); solo CONNECT.
const (
	socksVer      = 5
	authUserPass  = 2
	authNone      = 0xff
	cmdConnect    = 1
	atypIPv4      = 1
	atypDomain    = 3
	atypIPv6      = 4
	repSucceeded  = 0
	repFailure    = 1
	repNotAllowed = 2
	repHostUnr    = 4
	repCmdUnsup   = 7
	repAtypUnsup  = 8
)

// readAuth hace el saludo SOCKS5 y lee usuario y contraseña (RFC 1929); quien
// llama contesta si son válidos.
func readAuth(c net.Conn, r *bufio.Reader) (user, pass []byte, ok bool) {
	// Saludo: solo usuario y contraseña.
	var hdr [2]byte
	if _, err := io.ReadFull(r, hdr[:]); err != nil || hdr[0] != socksVer {
		return nil, nil, false
	}
	methods := make([]byte, hdr[1])
	if _, err := io.ReadFull(r, methods); err != nil {
		return nil, nil, false
	}
	offered := false
	for _, m := range methods {
		offered = offered || m == authUserPass
	}
	if !offered {
		_, _ = c.Write([]byte{socksVer, authNone})
		return nil, nil, false
	}
	if _, err := c.Write([]byte{socksVer, authUserPass}); err != nil {
		return nil, nil, false
	}

	// Subnegociación RFC 1929: los argumentos PT van en usuario + contraseña.
	if _, err := io.ReadFull(r, hdr[:]); err != nil || hdr[0] != 1 {
		return nil, nil, false
	}
	user = make([]byte, hdr[1])
	if _, err := io.ReadFull(r, user); err != nil {
		return nil, nil, false
	}
	var plen [1]byte
	if _, err := io.ReadFull(r, plen[:]); err != nil {
		return nil, nil, false
	}
	pass = make([]byte, plen[0])
	if _, err := io.ReadFull(r, pass); err != nil {
		return nil, nil, false
	}
	return user, pass, true
}

func (s *Server) handle(c net.Conn) {
	_ = c.SetDeadline(time.Now().Add(handshakeTimeout))
	r := bufio.NewReader(c)
	user, pass, ok := readAuth(c, r)
	if !ok {
		return
	}
	settings := string(user)
	if !(len(pass) == 1 && pass[0] == 0) {
		settings += string(pass)
	}
	b, ok := s.authorize(settings)
	if !ok {
		_, _ = c.Write([]byte{1, 1})
		return
	}
	if _, err := c.Write([]byte{1, 0}); err != nil {
		return
	}

	// Petición.
	var req [4]byte
	if _, err := io.ReadFull(r, req[:]); err != nil || req[0] != socksVer {
		return
	}
	if req[1] != cmdConnect {
		reply(c, repCmdUnsup)
		return
	}
	target, ok := readAddr(r, req[3])
	if !ok {
		reply(c, repAtypUnsup)
		return
	}
	if target != b.addr {
		reply(c, repNotAllowed)
		return
	}

	// Cada socket que abre el transporte se registra en cuanto existe, para
	// que Close() también corte un apretón de manos que el puente no contesta.
	// Se cierran siempre aquí: si el saludo falla, webtunnel no cierra el suyo.
	var raw []net.Conn
	closeRaw := func() {
		for _, rc := range raw {
			s.untrack(rc)
			rc.Close()
		}
		raw = nil
	}
	defer closeRaw()
	deadline := time.Now().Add(bridgeTimeout)
	dial := func(network, addr string) (net.Conn, error) {
		if addr != b.remote {
			return nil, ErrTarget
		}
		rc, err := s.dialRemote(network, addr)
		if err != nil {
			return nil, err
		}
		if !s.track(rc) {
			rc.Close()
			return nil, errClosed
		}
		raw = append(raw, rc)
		_ = rc.SetDeadline(deadline)
		return rc, nil
	}
	_ = c.SetDeadline(deadline.Add(handshakeTimeout))
	if b.snowflake != nil {
		gone, stop := watchClose(c, r)
		b.open = func(base.DialFunc) (net.Conn, error) { defer stop(); return b.snowflake.open(gone) }
	}
	remote, err := b.open(dial)
	for try := 1; try < helloTries && badHello(err); try++ {
		closeRaw()
		remote, err = b.open(dial)
	}
	if err != nil {
		reply(c, repHostUnr)
		return
	}
	defer remote.Close()
	if !s.track(remote) {
		return
	}
	defer s.untrack(remote)
	if err := reply(c, repSucceeded); err != nil {
		return
	}
	_ = c.SetDeadline(time.Time{})
	for _, rc := range raw {
		_ = rc.SetDeadline(time.Time{})
	}

	splice(c, r, remote)
}

// watchClose avisa si el cliente cierra mientras espera la respuesta. Hay que
// llamar a stop antes de volver a leer de r.
func watchClose(c net.Conn, r *bufio.Reader) (gone <-chan struct{}, stop func()) {
	g, done := make(chan struct{}), make(chan struct{})
	go func() {
		defer close(done)
		if _, err := r.Peek(1); err != nil && !errors.Is(err, os.ErrDeadlineExceeded) {
			close(g)
		}
	}()
	return g, func() {
		_ = c.SetReadDeadline(time.Now())
		<-done
		_ = c.SetReadDeadline(time.Now().Add(handshakeTimeout))
	}
}

// splice une las dos conexiones hasta que acaba una. Lo que el cliente ya haya
// enviado tras su petición está en el búfer de r.
func splice(c net.Conn, r *bufio.Reader, remote net.Conn) {
	done := make(chan struct{}, 2)
	go func() {
		_, _ = io.Copy(remote, r)
		closeWrite(remote)
		done <- struct{}{}
	}()
	go func() {
		_, _ = io.Copy(c, remote)
		closeWrite(c)
		done <- struct{}{}
	}()
	// Tor no usa conexiones a medio cerrar: acabado un sentido, el otro tiene
	// un momento para vaciarse y no se queda esperando a un puente mudo.
	<-done
	_ = c.SetDeadline(time.Now().Add(lingerTimeout))
	_ = remote.SetDeadline(time.Now().Add(lingerTimeout))
	<-done
}

// helloTries: con una de cada siete huellas mala, fallan seguidas 5 de 10 000.
const helloTries = 4

// badHello reconoce un fallo de uTLS 1.8.2 con la huella aleatoria que usa
// webtunnel: a veces ofrece X25519MLKEM768 sin enviar su clave y, si el servidor
// lo elige, el propio cliente aborta. La huella se sortea en cada intento.
func badHello(err error) bool {
	return err != nil && strings.Contains(err.Error(), "tls: CurvePreferences includes unsupported curve")
}

// webtunnelRemote devuelve a dónde conecta el transporte, con las mismas
// reglas que su ParseArgs: `addr` si está y, si no, el servidor de la URL.
// Solo HTTPS: por HTTP la red vería el saludo de Tor.
func webtunnelRemote(args map[string]string) (string, bool) {
	u, err := url.Parse(args["url"])
	if err != nil || u.Scheme != "https" || u.Hostname() == "" || u.User != nil || u.RawQuery != "" {
		return "", false
	}
	if a, ok := args["addr"]; ok {
		ap, err := netip.ParseAddrPort(a)
		return a, err == nil && ap.Port() != 0
	}
	port := u.Port()
	if port == "" {
		port = "443"
	}
	return u.Hostname() + ":" + port, true
}

// dialRemote conecta con el destino de un puente: directamente si es una IP y,
// si es un nombre, con sus direcciones en el orden del sistema.
func (s *Server) dialRemote(network, remote string) (net.Conn, error) {
	if _, err := netip.ParseAddrPort(remote); err == nil {
		return s.dial(s.ctx, network, remote)
	}
	host, port, err := net.SplitHostPort(remote)
	if err != nil {
		return nil, err
	}
	err = ErrResolve
	for _, a := range s.lookup(host) {
		var c net.Conn
		if c, err = s.dial(s.ctx, network, net.JoinHostPort(a.String(), port)); err == nil {
			return c, nil
		}
	}
	return nil, err
}

// lookup resuelve un nombre sin retener a Close: la consulta la hace el
// sistema y no se puede cancelar, así que sigue sola y su resultado se pierde.
func (s *Server) lookup(host string) []netip.Addr {
	if s.resolve == nil {
		return nil
	}
	s.mu.Lock()
	l := s.lookups[host]
	if l == nil {
		l = &lookup{done: make(chan struct{})}
		s.lookups[host] = l
		go func() {
			defer func() {
				_ = recover()
				s.mu.Lock()
				delete(s.lookups, host)
				s.mu.Unlock()
				close(l.done)
			}()
			for _, a := range s.resolve(host) {
				a = a.Unmap()
				// Respuestas habituales de un DNS que censura; y el propio
				// teléfono nunca es un puente.
				if !a.IsValid() || a.IsLoopback() || a.IsUnspecified() || a.IsMulticast() || a.IsLinkLocalUnicast() {
					continue
				}
				if l.addrs = append(l.addrs, a); len(l.addrs) == maxAddrs {
					break
				}
			}
		}()
	}
	s.mu.Unlock()
	select {
	case <-l.done:
		return l.addrs
	case <-s.ctx.Done():
	case <-time.After(dialTimeout):
	}
	return nil
}

var settingsRe = regexp.MustCompile(`^` + TokenArg + `=([0-9a-f]{64})\.([0-9a-f]{16})$`)

// authorize comprueba el secreto en tiempo constante y devuelve el puente.
func (s *Server) authorize(settings string) (entry, bool) {
	m := settingsRe.FindStringSubmatch(settings)
	if m == nil {
		return entry{}, false
	}
	tok, _ := hex.DecodeString(m[1])
	if subtle.ConstantTimeCompare(tok, s.token) != 1 {
		return entry{}, false
	}
	b, ok := s.bridges[m[2]]
	return b, ok
}

// readTarget lee el destino de una petición, que puede ser un nombre.
func readTarget(r io.Reader, atyp byte) (string, uint16, bool) {
	if atyp != atypDomain {
		ap, ok := readAddr(r, atyp)
		return ap.Addr().String(), ap.Port(), ok
	}
	var n [1]byte
	if _, err := io.ReadFull(r, n[:]); err != nil {
		return "", 0, false
	}
	b := make([]byte, int(n[0])+2)
	if _, err := io.ReadFull(r, b); err != nil {
		return "", 0, false
	}
	return string(b[:n[0]]), binary.BigEndian.Uint16(b[n[0]:]), true
}

func readAddr(r io.Reader, atyp byte) (netip.AddrPort, bool) {
	var ip netip.Addr
	switch atyp {
	case atypIPv4:
		var b [4]byte
		if _, err := io.ReadFull(r, b[:]); err != nil {
			return netip.AddrPort{}, false
		}
		ip = netip.AddrFrom4(b)
	case atypIPv6:
		var b [16]byte
		if _, err := io.ReadFull(r, b[:]); err != nil {
			return netip.AddrPort{}, false
		}
		ip = netip.AddrFrom16(b).Unmap()
	default:
		// Nombres de dominio: los puentes van por IP; no se resuelve nada.
		return netip.AddrPort{}, false
	}
	var p [2]byte
	if _, err := io.ReadFull(r, p[:]); err != nil {
		return netip.AddrPort{}, false
	}
	return netip.AddrPortFrom(ip, binary.BigEndian.Uint16(p[:])), true
}

func reply(c net.Conn, rep byte) error {
	_, err := c.Write([]byte{socksVer, rep, 0, atypIPv4, 0, 0, 0, 0, 0, 0})
	return err
}

func closeWrite(c net.Conn) {
	if cw, ok := c.(interface{ CloseWrite() error }); ok {
		_ = cw.CloseWrite()
		return
	}
	_ = c.Close()
}

var errClosed = errors.New("closed")

// ErrProtect indica que protect(fd) falló: la conexión no se intenta.
var ErrProtect = errors.New("protect")

// ErrTarget indica un destino que no es el del puente.
var ErrTarget = errors.New("target")

// ErrResolve indica que el nombre del puente no tiene direcciones utilizables.
var ErrResolve = errors.New("resolve")

// ErrHostname indica un destino por nombre: no se resuelve fuera del túnel.
var ErrHostname = errors.New("hostname")

// ProtectedDialer conecta por TCP pasando cada socket por protect antes de
// connect. Rechaza nombres de dominio.
func ProtectedDialer(protect func(fd int) bool) Dialer {
	d := &net.Dialer{Timeout: addrTimeout, Control: control(protect)}
	return func(ctx context.Context, network, addr string) (net.Conn, error) {
		if _, err := netip.ParseAddrPort(addr); err != nil {
			return nil, ErrHostname
		}
		return d.DialContext(ctx, network, addr)
	}
}

// ProtectedListener abre sockets UDP de salida pasándolos por protect.
func ProtectedListener(protect func(fd int) bool) PacketListener {
	lc := &net.ListenConfig{Control: control(protect)}
	return func(ctx context.Context) (*net.UDPConn, error) {
		c, err := lc.ListenPacket(ctx, "udp", ":0")
		if err != nil {
			return nil, err
		}
		return c.(*net.UDPConn), nil
	}
}

func control(protect func(fd int) bool) func(_, _ string, rc syscall.RawConn) error {
	return func(_, _ string, rc syscall.RawConn) error {
		ok := false
		if err := rc.Control(func(fd uintptr) { ok = protect(int(fd)) }); err != nil {
			return err
		}
		if !ok {
			return ErrProtect
		}
		return nil
	}
}
