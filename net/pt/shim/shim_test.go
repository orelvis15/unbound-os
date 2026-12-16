package shim

import (
	"bytes"
	"context"
	"encoding/binary"
	"io"
	"net"
	"net/netip"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	pt "gitlab.torproject.org/tpo/anti-censorship/pluggable-transports/goptlib"
	"gitlab.torproject.org/tpo/anti-censorship/pluggable-transports/lyrebird/transports/obfs4"
)

const (
	testToken = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff"
	testID    = "0123456789abcdef"
	okAuth    = TokenArg + "=" + testToken + "." + testID
)

// obfs4Echo arranca un servidor obfs4 de eco y devuelve su dirección y argumentos de cliente.
func obfs4Echo(t *testing.T) (string, map[string]string) {
	t.Helper()
	tr := &obfs4.Transport{}
	sf, err := tr.ServerFactory(t.TempDir(), &pt.Args{})
	if err != nil {
		t.Fatal(err)
	}
	ln, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { ln.Close() })
	go func() {
		for {
			c, err := ln.Accept()
			if err != nil {
				return
			}
			go func() {
				defer c.Close()
				w, err := sf.WrapConn(c)
				if err != nil {
					return
				}
				_, _ = io.Copy(w, w)
			}()
		}
	}()
	args := map[string]string{}
	for k, v := range *sf.Args() {
		if len(v) > 0 {
			args[k] = v[0]
		}
	}
	if args["cert"] == "" {
		t.Fatalf("sin cert en %v", args)
	}
	return ln.Addr().String(), args
}

func countingDialer(n *atomic.Int32) Dialer {
	return ProtectedDialer(func(fd int) bool {
		n.Add(1)
		return fd >= 0
	})
}

// socksConnect hace el saludo SOCKS5 con usuario y contraseña y pide CONNECT.
// Devuelve la conexión y el código de respuesta (0xff si el saludo o la
// autenticación fallan).
func socksConnect(t *testing.T, proxy, settings, target string) (net.Conn, byte) {
	t.Helper()
	c, err := net.DialTimeout("tcp", proxy, 5*time.Second)
	if err != nil {
		t.Fatal(err)
	}
	_ = c.SetDeadline(time.Now().Add(20 * time.Second))
	if _, err := c.Write([]byte{5, 1, 2}); err != nil {
		t.Fatal(err)
	}
	var sel [2]byte
	if _, err := io.ReadFull(c, sel[:]); err != nil || sel[1] != 2 {
		c.Close()
		return nil, 0xff
	}
	user, pass := settings, "\x00"
	if len(user) > 255 {
		user, pass = settings[:255], settings[255:]
	}
	msg := []byte{1, byte(len(user))}
	msg = append(msg, user...)
	msg = append(msg, byte(len(pass)))
	msg = append(msg, pass...)
	if _, err := c.Write(msg); err != nil {
		t.Fatal(err)
	}
	var st [2]byte
	if _, err := io.ReadFull(c, st[:]); err != nil || st[1] != 0 {
		c.Close()
		return nil, 0xff
	}
	ap := netip.MustParseAddrPort(target)
	req := []byte{5, 1, 0}
	if ap.Addr().Is4() {
		a := ap.Addr().As4()
		req = append(req, 1)
		req = append(req, a[:]...)
	} else {
		a := ap.Addr().As16()
		req = append(req, 4)
		req = append(req, a[:]...)
	}
	req = binary.BigEndian.AppendUint16(req, ap.Port())
	if _, err := c.Write(req); err != nil {
		t.Fatal(err)
	}
	var rep [10]byte
	if _, err := io.ReadFull(c, rep[:]); err != nil {
		c.Close()
		return nil, 0xff
	}
	if rep[1] != 0 {
		c.Close()
		return nil, rep[1]
	}
	return c, 0
}

func newServer(t *testing.T, addr string, args map[string]string, n *atomic.Int32) *Server {
	t.Helper()
	s, err := New(Config{Token: testToken, Bridges: []Bridge{{ID: testID, Transport: "obfs4", Addr: addr, Args: args}}}, countingDialer(n), nil, nil)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(s.Close)
	if !strings.HasPrefix(s.Addr(), "127.0.0.1:") {
		t.Fatalf("escucha fuera de loopback: %s", s.Addr())
	}
	return s
}

func TestObfs4RoundTripThroughProtectedDial(t *testing.T) {
	addr, args := obfs4Echo(t)
	var protects atomic.Int32
	s := newServer(t, addr, args, &protects)

	c, rep := socksConnect(t, s.Addr(), okAuth, addr)
	if rep != 0 {
		t.Fatalf("CONNECT rechazado: %d", rep)
	}
	defer c.Close()
	want := bytes.Repeat([]byte("unbound "), 4096)
	go func() { _, _ = c.Write(want) }()
	got := make([]byte, len(want))
	if _, err := io.ReadFull(c, got); err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(got, want) {
		t.Fatal("el eco no coincide")
	}
	if protects.Load() < 1 {
		t.Fatal("el socket saliente no pasó por protect")
	}
}

func TestRejectsWrongTokenUnknownIndexAndNoAuth(t *testing.T) {
	addr, args := obfs4Echo(t)
	var protects atomic.Int32
	s := newServer(t, addr, args, &protects)

	wrong := strings.Repeat("f", 64)
	for _, settings := range []string{
		TokenArg + "=" + wrong + "." + testID,
		TokenArg + "=" + testToken + ".fedcba9876543210",
		TokenArg + "=" + testToken + ".0",
		okAuth + ";cert=x",
		"cert=" + args["cert"] + ";iat-mode=0",
		"",
	} {
		if c, rep := socksConnect(t, s.Addr(), settings, addr); rep == 0 {
			c.Close()
			t.Fatalf("aceptó %q", settings)
		}
	}

	// Sin ofrecer usuario y contraseña: método rechazado.
	c, err := net.Dial("tcp", s.Addr())
	if err != nil {
		t.Fatal(err)
	}
	defer c.Close()
	_, _ = c.Write([]byte{5, 1, 0})
	var sel [2]byte
	if _, err := io.ReadFull(c, sel[:]); err != nil || sel[1] != 0xff {
		t.Fatalf("sin autenticación: %v %v", sel, err)
	}
	if protects.Load() != 0 {
		t.Fatal("se abrió un socket saliente sin autorización")
	}
}

func TestRejectsTargetOtherThanTheBridge(t *testing.T) {
	addr, args := obfs4Echo(t)
	var protects atomic.Int32
	s := newServer(t, addr, args, &protects)

	other := netip.MustParseAddrPort(addr)
	other = netip.AddrPortFrom(other.Addr(), other.Port()+1)
	if c, rep := socksConnect(t, s.Addr(), okAuth, other.String()); rep != repNotAllowed {
		if c != nil {
			c.Close()
		}
		t.Fatalf("destino ajeno: respuesta %d", rep)
	}
	if protects.Load() != 0 {
		t.Fatal("se abrió un socket hacia un destino ajeno")
	}
}

func TestStalledClientDoesNotBlockOthers(t *testing.T) {
	addr, args := obfs4Echo(t)
	var protects atomic.Int32
	s := newServer(t, addr, args, &protects)

	// Conexiones mudas: no deben impedir atender a Arti.
	for i := 0; i < 8; i++ {
		c, err := net.Dial("tcp", s.Addr())
		if err != nil {
			t.Fatal(err)
		}
		defer c.Close()
	}
	start := time.Now()
	c, rep := socksConnect(t, s.Addr(), okAuth, addr)
	if rep != 0 {
		t.Fatalf("CONNECT rechazado: %d", rep)
	}
	c.Close()
	if time.Since(start) > 5*time.Second {
		t.Fatal("las conexiones mudas retrasaron la petición válida")
	}
}

func TestProtectFailureAbortsDial(t *testing.T) {
	addr, args := obfs4Echo(t)
	s, err := New(Config{Token: testToken, Bridges: []Bridge{{ID: testID, Transport: "obfs4", Addr: addr, Args: args}}},
		ProtectedDialer(func(int) bool { return false }), nil, nil)
	if err != nil {
		t.Fatal(err)
	}
	defer s.Close()
	if c, rep := socksConnect(t, s.Addr(), okAuth, addr); rep == 0 {
		c.Close()
		t.Fatal("conectó sin protect")
	}
}

func TestDialerRefusesHostnames(t *testing.T) {
	var n atomic.Int32
	if _, err := countingDialer(&n)(context.Background(), "tcp", "example.com:443"); err != ErrHostname {
		t.Fatalf("esperaba ErrHostname, fue %v", err)
	}
	if n.Load() != 0 {
		t.Fatal("protect se llamó para un nombre")
	}
}

func TestConfigValidation(t *testing.T) {
	ok := Bridge{ID: testID, Transport: "obfs4", Addr: "192.0.2.1:443", Args: map[string]string{"cert": strings.Repeat("A", 70), "iat-mode": "0"}}
	other := ok
	other.Addr = "192.0.2.2:443"
	cases := map[string]Config{
		"sin id":           {Token: testToken, Bridges: []Bridge{{Transport: "obfs4", Addr: ok.Addr, Args: ok.Args}}},
		"id repetido":      {Token: testToken, Bridges: []Bridge{ok, other}},
		"token corto":      {Token: "abcd", Bridges: []Bridge{ok}},
		"token mayúsculas": {Token: strings.ToUpper(testToken), Bridges: []Bridge{ok}},
		"sin puentes":      {Token: testToken},
		"transporte":       {Token: testToken, Bridges: []Bridge{{ID: testID, Transport: "meek_lite", Addr: ok.Addr, Args: ok.Args}}},
		"nombre":           {Token: testToken, Bridges: []Bridge{{ID: testID, Transport: "obfs4", Addr: "bridge.example:443", Args: ok.Args}}},
		"puerto 0":         {Token: testToken, Bridges: []Bridge{{ID: testID, Transport: "obfs4", Addr: "192.0.2.1:0", Args: ok.Args}}},
		"sin cert":         {Token: testToken, Bridges: []Bridge{{ID: testID, Transport: "obfs4", Addr: ok.Addr, Args: map[string]string{"iat-mode": "0"}}}},
	}
	for name, cfg := range cases {
		if s, err := New(cfg, ProtectedDialer(func(int) bool { return true }), nil, nil); err == nil {
			s.Close()
			t.Errorf("%s: aceptado", name)
		}
	}
	if !Supported("obfs4") || !Supported("snowflake") || Supported("meek_lite") {
		t.Error("Supported")
	}
}

func TestCloseCutsAPendingHandshake(t *testing.T) {
	// Un "puente" que acepta TCP y nunca contesta al apretón obfs4.
	ln, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	defer ln.Close()
	accepted := make(chan net.Conn, 1)
	go func() {
		c, err := ln.Accept()
		if err == nil {
			accepted <- c
		}
	}()
	args := map[string]string{"cert": strings.Repeat("A", 70), "iat-mode": "0"}
	var protects atomic.Int32
	s, err := New(Config{Token: testToken, Bridges: []Bridge{{ID: testID, Transport: "obfs4", Addr: ln.Addr().String(), Args: args}}}, countingDialer(&protects), nil, nil)
	if err != nil {
		t.Fatal(err)
	}
	// Cliente SOCKS sin t.Fatal (corre en otra goroutine).
	go func() {
		c, err := net.Dial("tcp", s.Addr())
		if err != nil {
			return
		}
		defer c.Close()
		settings := okAuth
		ap := netip.MustParseAddrPort(ln.Addr().String())
		a := ap.Addr().As4()
		msg := []byte{5, 1, 2, 1, byte(len(settings))}
		msg = append(msg, settings...)
		msg = append(msg, 1, 0, 5, 1, 0, 1)
		msg = append(msg, a[:]...)
		msg = binary.BigEndian.AppendUint16(msg, ap.Port())
		_, _ = c.Write(msg)
		_, _ = io.Copy(io.Discard, c)
	}()
	select {
	case c := <-accepted:
		defer c.Close()
	case <-time.After(5 * time.Second):
		t.Fatal("la conexión no llegó al puente")
	}
	start := time.Now()
	s.Close()
	if d := time.Since(start); d > 2*time.Second {
		t.Fatalf("Close tardó %v con un apretón pendiente", d)
	}
}
