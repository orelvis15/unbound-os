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
//     antes de conectar; si falla, no se conecta.
//   - Nunca resuelve nombres: los puentes van por IP (una consulta DNS fuera
//     del túnel revelaría a qué se conecta el teléfono).
package shim

import (
	"bufio"
	"crypto/subtle"
	"encoding/binary"
	"encoding/hex"
	"errors"
	"fmt"
	"io"
	"net"
	"net/netip"
	"regexp"
	"sync"
	"syscall"
	"time"

	pt "gitlab.torproject.org/tpo/anti-censorship/pluggable-transports/goptlib"
	"gitlab.torproject.org/tpo/anti-censorship/pluggable-transports/lyrebird/transports/base"
	"gitlab.torproject.org/tpo/anti-censorship/pluggable-transports/lyrebird/transports/obfs4"
)

// TokenArg es el argumento PT que lleva el secreto y el índice del puente.
const TokenArg = "unbound"

const (
	maxBridges       = 64
	handshakeTimeout = 10 * time.Second
	dialTimeout      = 30 * time.Second
)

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
	return ok
}

func factories() map[string]base.Transport {
	return map[string]base.Transport{
		"obfs4": &obfs4.Transport{},
	}
}

type entry struct {
	addr    netip.AddrPort
	factory base.ClientFactory
	args    interface{}
}

// Server es el SOCKS5 local con sus puentes.
type Server struct {
	ln      net.Listener
	token   []byte
	bridges map[string]entry
	dial    base.DialFunc

	mu     sync.Mutex
	conns  map[net.Conn]struct{}
	closed bool
	wg     sync.WaitGroup
}

var (
	tokenRe = regexp.MustCompile(`^[0-9a-f]{64}$`)
	idRe    = regexp.MustCompile(`^[0-9a-f]{16}$`)
)

// New valida la configuración y empieza a escuchar en 127.0.0.1.
func New(cfg Config, dial base.DialFunc) (*Server, error) {
	if !tokenRe.MatchString(cfg.Token) {
		return nil, errors.New("token")
	}
	token, _ := hex.DecodeString(cfg.Token)
	if len(cfg.Bridges) == 0 || len(cfg.Bridges) > maxBridges {
		return nil, errors.New("bridges")
	}
	fs := factories()
	s := &Server{token: token, dial: dial, conns: map[net.Conn]struct{}{}, bridges: map[string]entry{}}
	for i, b := range cfg.Bridges {
		if !idRe.MatchString(b.ID) {
			return nil, fmt.Errorf("bridge %d: id", i)
		}
		if _, dup := s.bridges[b.ID]; dup {
			return nil, fmt.Errorf("bridge %d: id repetido", i)
		}
		t, ok := fs[b.Transport]
		if !ok {
			return nil, fmt.Errorf("bridge %d: transport", i)
		}
		ap, err := netip.ParseAddrPort(b.Addr)
		if err != nil || ap.Port() == 0 {
			return nil, fmt.Errorf("bridge %d: addr", i)
		}
		ap = netip.AddrPortFrom(ap.Addr().Unmap(), ap.Port())
		cf, err := t.ClientFactory("")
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
		s.bridges[b.ID] = entry{addr: ap, factory: cf, args: parsed}
	}
	ln, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		return nil, err
	}
	s.ln = ln
	s.wg.Add(1)
	go s.serve()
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
	s.ln.Close()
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

func (s *Server) serve() {
	defer s.wg.Done()
	for {
		c, err := s.ln.Accept()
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
			s.handle(c)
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

func (s *Server) handle(c net.Conn) {
	_ = c.SetDeadline(time.Now().Add(handshakeTimeout))
	r := bufio.NewReader(c)

	// Saludo: solo usuario y contraseña.
	var hdr [2]byte
	if _, err := io.ReadFull(r, hdr[:]); err != nil || hdr[0] != socksVer {
		return
	}
	methods := make([]byte, hdr[1])
	if _, err := io.ReadFull(r, methods); err != nil {
		return
	}
	offered := false
	for _, m := range methods {
		offered = offered || m == authUserPass
	}
	if !offered {
		_, _ = c.Write([]byte{socksVer, authNone})
		return
	}
	if _, err := c.Write([]byte{socksVer, authUserPass}); err != nil {
		return
	}

	// Subnegociación RFC 1929: los argumentos PT van en usuario + contraseña.
	if _, err := io.ReadFull(r, hdr[:]); err != nil || hdr[0] != 1 {
		return
	}
	user := make([]byte, hdr[1])
	if _, err := io.ReadFull(r, user); err != nil {
		return
	}
	var plen [1]byte
	if _, err := io.ReadFull(r, plen[:]); err != nil {
		return
	}
	pass := make([]byte, plen[0])
	if _, err := io.ReadFull(r, pass); err != nil {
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
	var raw []net.Conn
	defer func() {
		for _, rc := range raw {
			s.untrack(rc)
		}
	}()
	dial := func(network, addr string) (net.Conn, error) {
		rc, err := s.dial(network, addr)
		if err != nil {
			return nil, err
		}
		if !s.track(rc) {
			rc.Close()
			return nil, errClosed
		}
		raw = append(raw, rc)
		return rc, nil
	}
	remote, err := b.factory.Dial("tcp", b.addr.String(), dial, b.args)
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

	// Lo que Arti ya haya enviado tras la petición está en el búfer de r.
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
	<-done
	<-done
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

// ErrHostname indica un destino por nombre: no se resuelve fuera del túnel.
var ErrHostname = errors.New("hostname")

// ProtectedDialer conecta por TCP pasando cada socket por protect antes de
// connect. Rechaza nombres de dominio.
func ProtectedDialer(protect func(fd int) bool) base.DialFunc {
	d := &net.Dialer{
		Timeout: dialTimeout,
		Control: func(_, _ string, rc syscall.RawConn) error {
			ok := false
			if err := rc.Control(func(fd uintptr) { ok = protect(int(fd)) }); err != nil {
				return err
			}
			if !ok {
				return ErrProtect
			}
			return nil
		},
	}
	return func(network, addr string) (net.Conn, error) {
		if _, err := netip.ParseAddrPort(addr); err != nil {
			return nil, ErrHostname
		}
		return d.Dial(network, addr)
	}
}
