package shim

import (
	"bytes"
	"context"
	"crypto/ecdsa"
	"crypto/elliptic"
	"crypto/rand"
	"crypto/tls"
	"crypto/x509"
	"encoding/base64"
	"errors"
	"fmt"
	"io"
	"math/big"
	"net"
	"net/netip"
	"os"
	"strings"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	pt "gitlab.torproject.org/tpo/anti-censorship/pluggable-transports/goptlib"
	"gitlab.torproject.org/tpo/anti-censorship/pluggable-transports/lyrebird/transports/base"
	"gitlab.torproject.org/tpo/anti-censorship/pluggable-transports/webtunnel/common/certiChainHashCalc"
	"gitlab.torproject.org/tpo/anti-censorship/pluggable-transports/webtunnel/transport/httpupgrade"
)

const (
	wtHost = "sitio.example"
	// Dirección de relleno que reparten los puentes webtunnel.
	wtAddr = "[2001:db8::7]:443"
)

// site es una web con un puente webtunnel de eco en todas sus rutas, con el
// código de servidor oficial.
type site struct {
	addr string // dirección real
	pin  string // argumento cert=
	sni  atomic.Value
	// closed recibe un valor por cada conexión que el cliente cierra.
	closed chan struct{}
}

func webtunnelSite(t *testing.T, upgrade bool) *site {
	t.Helper()
	key, err := ecdsa.GenerateKey(elliptic.P256(), rand.Reader)
	if err != nil {
		t.Fatal(err)
	}
	tmpl := &x509.Certificate{SerialNumber: big.NewInt(1), DNSNames: []string{wtHost}, NotAfter: time.Now().Add(time.Hour)}
	der, err := x509.CreateCertificate(rand.Reader, tmpl, tmpl, &key.PublicKey, key)
	if err != nil {
		t.Fatal(err)
	}
	s := &site{
		pin:    base64.StdEncoding.EncodeToString(certiChainHashCalc.GenerateCertChainHash([][]byte{der})),
		closed: make(chan struct{}, 1024),
	}
	ln, err := tls.Listen("tcp", "127.0.0.1:0", &tls.Config{
		Certificates: []tls.Certificate{{Certificate: [][]byte{der}, PrivateKey: key}},
		GetConfigForClient: func(h *tls.ClientHelloInfo) (*tls.Config, error) {
			s.sni.Store(h.ServerName)
			return nil, nil
		},
	})
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { ln.Close() })
	s.addr = ln.Addr().String()
	go func() {
		for {
			c, err := ln.Accept()
			if err != nil {
				return
			}
			go func() {
				defer c.Close()
				if !upgrade {
					buf := make([]byte, 4096)
					_, _ = c.Read(buf)
					_, _ = c.Write([]byte("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n"))
					_, _ = io.Copy(io.Discard, c)
					s.closed <- struct{}{}
					return
				}
				tr, _ := httpupgrade.NewHTTPUpgradeTransport(&httpupgrade.Config{})
				w, err := tr.Server(c)
				if err != nil {
					return
				}
				_, _ = io.Copy(w, w)
				s.closed <- struct{}{}
			}()
		}
	}()
	return s
}

// network hace de red: anota lo que se marca y lleva a `up` a un servidor local.
type network struct {
	mu     sync.Mutex
	dialed []string
	up     map[string]string
}

func (n *network) dial(_ context.Context, _, addr string) (net.Conn, error) {
	n.mu.Lock()
	n.dialed = append(n.dialed, addr)
	to, ok := n.up[addr]
	n.mu.Unlock()
	if !ok {
		return nil, errors.New("no contesta")
	}
	return net.Dial("tcp", to)
}

func (n *network) list() string {
	n.mu.Lock()
	defer n.mu.Unlock()
	return strings.Join(n.dialed, " ")
}

func wtServer(t *testing.T, args map[string]string, n *network, r Resolver) *Server {
	t.Helper()
	s, err := New(Config{Token: testToken, Bridges: []Bridge{{ID: testID, Transport: "webtunnel", Addr: wtAddr, Args: args}}}, n.dial, r)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(s.Close)
	return s
}

func addrs(list ...string) Resolver {
	return func(host string) []netip.Addr {
		if host != wtHost {
			panic("nombre inesperado: " + host)
		}
		var out []netip.Addr
		for _, a := range list {
			out = append(out, netip.MustParseAddr(a))
		}
		return out
	}
}

func echo(t *testing.T, c net.Conn) {
	t.Helper()
	want := bytes.Repeat([]byte("unbound "), 4096)
	go func() { _, _ = c.Write(want) }()
	got := make([]byte, len(want))
	if _, err := io.ReadFull(c, got); err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(got, want) {
		t.Fatal("el eco no coincide")
	}
}

func TestWebtunnelResolvesTheSiteAndTriesEachAddress(t *testing.T) {
	st := webtunnelSite(t, true)
	n := &network{up: map[string]string{"192.0.2.2:443": st.addr}}
	s := wtServer(t, map[string]string{"url": "https://" + wtHost + "/ruta", "ver": "0.0.3", "cert": st.pin}, n,
		addrs("2001:db8::1", "192.0.2.1", "192.0.2.2", "192.0.2.3"))
	c, rep := socksConnect(t, s.Addr(), okAuth, wtAddr)
	if rep != 0 {
		t.Fatalf("CONNECT rechazado: %d; marcó %s", rep, n.list())
	}
	defer c.Close()
	echo(t, c)
	if got := n.list(); !strings.HasPrefix(got, "[2001:db8::1]:443 192.0.2.1:443 192.0.2.2:443") || strings.Contains(got, "192.0.2.3") {
		t.Fatalf("marcó %s", got)
	}
	if st.sni.Load() != wtHost {
		t.Fatalf("SNI %v", st.sni.Load())
	}
}

// uTLS falla en torno al 14 % de los saludos aleatorios con un servidor que
// prefiere ML-KEM, como este: sin reintentar, 60 seguidos no salen nunca.
func TestWebtunnelSurvivesTheRandomHelloBug(t *testing.T) {
	st := webtunnelSite(t, true)
	n := &network{up: map[string]string{"192.0.2.1:443": st.addr}}
	s := wtServer(t, map[string]string{"url": "https://" + wtHost + "/", "cert": st.pin}, n, addrs("192.0.2.1"))
	for i := 0; i < 60; i++ {
		c, rep := socksConnect(t, s.Addr(), okAuth, wtAddr)
		if rep != 0 {
			t.Fatalf("intento %d: respuesta %d", i, rep)
		}
		c.Close()
	}
	if len(strings.Fields(n.list())) == 60 {
		t.Log("ningún saludo falló: uTLS lo habrá corregido y badHello sobra")
	}
}

func TestWebtunnelWithAddrNeverResolves(t *testing.T) {
	st := webtunnelSite(t, true)
	n := &network{up: map[string]string{"192.0.2.9:8443": st.addr}}
	s := wtServer(t, map[string]string{"url": "https://" + wtHost + "/ruta", "addr": "192.0.2.9:8443",
		"servername": "otra.example", "cert": st.pin}, n,
		func(string) []netip.Addr { t.Error("se resolvió un nombre"); return nil })
	c, rep := socksConnect(t, s.Addr(), okAuth, wtAddr)
	if rep != 0 {
		t.Fatalf("CONNECT rechazado: %d", rep)
	}
	defer c.Close()
	echo(t, c)
	if st.sni.Load() != "otra.example" {
		t.Fatalf("SNI %v", st.sni.Load())
	}
}

func TestWebtunnelRejectsAnotherCertificate(t *testing.T) {
	st := webtunnelSite(t, true)
	n := &network{up: map[string]string{"192.0.2.1:443": st.addr}}
	bad := base64.StdEncoding.EncodeToString(make([]byte, 32))
	for name, args := range map[string]map[string]string{
		"otro pin":      {"url": "https://" + wtHost + "/", "cert": bad},
		"sin autoridad": {"url": "https://" + wtHost + "/"},
	} {
		s := wtServer(t, args, n, addrs("192.0.2.1"))
		if c, rep := socksConnect(t, s.Addr(), okAuth, wtAddr); rep != repHostUnr {
			if c != nil {
				c.Close()
			}
			t.Fatalf("%s: respuesta %d", name, rep)
		}
	}
}

func TestWebtunnelIgnoresUselessAnswers(t *testing.T) {
	n := &network{}
	s := wtServer(t, map[string]string{"url": "https://" + wtHost + "/"}, n,
		addrs("127.0.0.1", "::1", "::ffff:127.0.0.1", "0.0.0.0", "::", "224.0.0.1", "169.254.1.1", "fe80::1"))
	if _, rep := socksConnect(t, s.Addr(), okAuth, wtAddr); rep != repHostUnr {
		t.Fatalf("respuesta %d", rep)
	}
	if n.list() != "" {
		t.Fatalf("marcó %s", n.list())
	}
}

func TestFailedUpgradeClosesTheSocket(t *testing.T) {
	st := webtunnelSite(t, false)
	n := &network{up: map[string]string{"192.0.2.1:443": st.addr}}
	s := wtServer(t, map[string]string{"url": "https://" + wtHost + "/", "cert": st.pin}, n, addrs("192.0.2.1"))
	if _, rep := socksConnect(t, s.Addr(), okAuth, wtAddr); rep != repHostUnr {
		t.Fatalf("respuesta %d", rep)
	}
	select {
	case <-st.closed:
	case <-time.After(3 * time.Second):
		t.Fatal("el socket quedó abierto")
	}
}

func TestClosingTheClientClosesTheBridge(t *testing.T) {
	st := webtunnelSite(t, true)
	n := &network{up: map[string]string{"192.0.2.1:443": st.addr}}
	s := wtServer(t, map[string]string{"url": "https://" + wtHost + "/", "cert": st.pin}, n, addrs("192.0.2.1"))
	c, rep := socksConnect(t, s.Addr(), okAuth, wtAddr)
	if rep != 0 {
		t.Fatalf("respuesta %d", rep)
	}
	c.Close()
	select {
	case <-st.closed:
	case <-time.After(3 * time.Second):
		t.Fatal("la conexión con el puente quedó abierta")
	}
}

func TestLookupsAreSharedAndCloseDoesNotWaitForThem(t *testing.T) {
	var calls atomic.Int32
	asked := make(chan struct{}, 8)
	release := make(chan struct{})
	defer close(release)
	n := &network{}
	s := wtServer(t, map[string]string{"url": "https://" + wtHost + "/"}, n, func(string) []netip.Addr {
		calls.Add(1)
		asked <- struct{}{}
		<-release
		return nil
	})
	var wg sync.WaitGroup
	for i := 0; i < 4; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			if c, _ := socksConnect(t, s.Addr(), okAuth, wtAddr); c != nil {
				c.Close()
			}
		}()
	}
	<-asked
	time.Sleep(300 * time.Millisecond)
	start := time.Now()
	s.Close()
	if d := time.Since(start); d > 2*time.Second {
		t.Fatalf("Close tardó %v con una consulta pendiente", d)
	}
	wg.Wait()
	if calls.Load() != 1 {
		t.Fatalf("%d consultas a la vez por el mismo nombre", calls.Load())
	}
}

// Un puente que no contesta al TCP: parar no puede esperar a que venza.
func TestCloseCancelsAPendingConnection(t *testing.T) {
	for _, b := range []Bridge{
		{ID: testID, Transport: "webtunnel", Addr: wtAddr, Args: map[string]string{"url": "https://" + wtHost + "/"}},
		{ID: testID, Transport: "obfs4", Addr: "192.0.2.1:443", Args: map[string]string{"cert": strings.Repeat("A", 70), "iat-mode": "0"}},
	} {
		dialing := make(chan struct{})
		s, err := New(Config{Token: testToken, Bridges: []Bridge{b}}, func(ctx context.Context, _, _ string) (net.Conn, error) {
			close(dialing)
			<-ctx.Done()
			return nil, ctx.Err()
		}, addrs("192.0.2.1"))
		if err != nil {
			t.Fatal(err)
		}
		go func() { _, _ = socksConnect(t, s.Addr(), okAuth, b.Addr) }()
		<-dialing
		start := time.Now()
		s.Close()
		if d := time.Since(start); d > time.Second {
			t.Fatalf("%s: Close tardó %v", b.Transport, d)
		}
	}
}

// fakeFactory es un transporte que hace lo que se le diga con la conexión.
type fakeFactory struct {
	base.ClientFactory
	dial func(dial base.DialFunc) (net.Conn, error)
}

func (f *fakeFactory) Dial(_, _ string, dial base.DialFunc, _ interface{}) (net.Conn, error) {
	return f.dial(dial)
}

// withFactory cambia el transporte del puente de prueba, antes de usarlo.
func withFactory(s *Server, f func(dial base.DialFunc) (net.Conn, error)) {
	e := s.bridges[testID]
	e.factory = &fakeFactory{dial: f}
	s.bridges[testID] = e
}

// Aunque una versión futura del transporte pida otro destino, no sale.
func TestATransportCannotPickAnotherDestination(t *testing.T) {
	n := &network{}
	s := wtServer(t, map[string]string{"url": "https://" + wtHost + "/"}, n, addrs("192.0.2.1"))
	errs := make(chan error, 2)
	withFactory(s, func(dial base.DialFunc) (net.Conn, error) {
		_, err := dial("tcp", "192.0.2.200:443")
		errs <- err
		_, err = dial("tcp", "otro.example:443")
		errs <- err
		return nil, err
	})
	if _, rep := socksConnect(t, s.Addr(), okAuth, wtAddr); rep == 0 {
		t.Fatal("conectó")
	}
	for range 2 {
		if err := <-errs; !errors.Is(err, ErrTarget) {
			t.Fatalf("error %v", err)
		}
	}
	if n.list() != "" {
		t.Fatalf("salió a %s", n.list())
	}
}

// El reintento es solo para la huella mala de uTLS: con cualquier otro error
// repetiría conexiones que la red puede contar.
func TestOnlyABadHelloIsRetried(t *testing.T) {
	for text, want := range map[string]int32{
		"tls: CurvePreferences includes unsupported curve": helloTries,
		"tls: bad certificate":                             1,
	} {
		s := wtServer(t, map[string]string{"url": "https://" + wtHost + "/"}, &network{}, addrs("192.0.2.1"))
		var tries atomic.Int32
		withFactory(s, func(base.DialFunc) (net.Conn, error) {
			tries.Add(1)
			return nil, errors.New(text)
		})
		if _, rep := socksConnect(t, s.Addr(), okAuth, wtAddr); rep == 0 {
			t.Fatal("conectó")
		}
		if tries.Load() != want {
			t.Fatalf("%q: %d intentos", text, tries.Load())
		}
	}
}

func TestAtMostEightAddressesAreTried(t *testing.T) {
	var list []string
	for i := 1; i <= 20; i++ {
		list = append(list, fmt.Sprintf("192.0.2.%d", i))
	}
	n := &network{}
	s := wtServer(t, map[string]string{"url": "https://" + wtHost + "/"}, n, addrs(list...))
	if _, rep := socksConnect(t, s.Addr(), okAuth, wtAddr); rep == 0 {
		t.Fatal("conectó")
	}
	if got := strings.Count(n.list(), ":443"); got != maxAddrs {
		t.Fatalf("%d direcciones: %s", got, n.list())
	}
}

func TestNothingIsWrittenToStdout(t *testing.T) {
	// goptlib toma os.Stdout al cargarse: cambiarlo abajo no bastaría.
	if pt.Stdout != io.Discard {
		t.Fatal("pt.Stdout escribe fuera")
	}
	r, w, err := os.Pipe()
	if err != nil {
		t.Fatal(err)
	}
	old := os.Stdout
	os.Stdout = w
	defer func() { os.Stdout = old }()
	st := webtunnelSite(t, true)
	n := &network{up: map[string]string{"192.0.2.1:443": st.addr}}
	s := wtServer(t, map[string]string{"url": "https://" + wtHost + "/", "cert": st.pin}, n, addrs("192.0.2.1"))
	c, rep := socksConnect(t, s.Addr(), okAuth, wtAddr)
	if rep != 0 {
		t.Fatalf("respuesta %d", rep)
	}
	c.Close()
	w.Close()
	if b, _ := io.ReadAll(r); len(b) != 0 {
		t.Fatalf("escribió %q", b)
	}
}

func TestWebtunnelConfigValidation(t *testing.T) {
	for name, args := range map[string]map[string]string{
		"sin url":         {"ver": "0.0.3"},
		"http":            {"url": "http://" + wtHost + "/"},
		"otro esquema":    {"url": "ftp://" + wtHost + "/"},
		"sin servidor":    {"url": "https:///ruta"},
		"con usuario":     {"url": "https://a:b@" + wtHost + "/"},
		"con consulta":    {"url": "https://" + wtHost + "/?a=1"},
		"addr con nombre": {"url": "https://" + wtHost + "/", "addr": wtHost + ":443"},
		"addr sin puerto": {"url": "https://" + wtHost + "/", "addr": "192.0.2.1"},
	} {
		s, err := New(Config{Token: testToken, Bridges: []Bridge{{ID: testID, Transport: "webtunnel", Addr: wtAddr, Args: args}}},
			(&network{}).dial, nil)
		if err == nil {
			s.Close()
			t.Errorf("%s: aceptado", name)
		}
	}
}
