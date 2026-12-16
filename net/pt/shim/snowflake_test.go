package shim

import (
	"bufio"
	"bytes"
	"context"
	"encoding/binary"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/http/httptest"
	"net/netip"
	"os"
	"slices"
	"strings"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	"github.com/gorilla/websocket"
	"github.com/pion/stun/v3"
	"github.com/pion/webrtc/v4"
	utlsutil "gitlab.torproject.org/tpo/anti-censorship/pluggable-transports/ptutil/utls"
	"gitlab.torproject.org/tpo/anti-censorship/pluggable-transports/snowflake/v2/common/messages"
	"gitlab.torproject.org/tpo/anti-censorship/pluggable-transports/snowflake/v2/common/util"
	"gitlab.torproject.org/tpo/anti-censorship/pluggable-transports/snowflake/v2/common/websocketconn"
	server "gitlab.torproject.org/tpo/anti-censorship/pluggable-transports/snowflake/v2/server/lib"
	"golang.org/x/net/dns/dnsmessage"
)

const (
	sfAddr = "192.0.2.3:80"
	sfFP   = "0123456789ABCDEF0123456789ABCDEF01234567"
)

func sfArgs(change map[string]string) map[string]string {
	args := map[string]string{
		"fingerprint": sfFP, "url": "https://broker.example/", "fronts": "front-a.example,front-b.example",
		"ice": "stun:stun-a.example:3478,stun:stun-b.example:3478", "utls-imitate": "hellorandomizedalpn",
	}
	for k, v := range change {
		if v == "" {
			delete(args, k)
		} else {
			args[k] = v
		}
	}
	return args
}

// sfServer arranca el servidor con un puente snowflake. UDP a 127.0.0.1 solo
// se permite en las pruebas.
func sfServer(t *testing.T, dial Dialer, listen PacketListener, r Resolver) *Server {
	t.Helper()
	s, err := New(Config{Token: testToken, Bridges: []Bridge{{ID: testID, Transport: "snowflake", Addr: sfAddr, Args: sfArgs(nil)}}}, dial, listen, r)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(s.Close)
	return s
}

func allowLoopback(t *testing.T) {
	old := peerAllowed
	peerAllowed = func(a netip.Addr) bool { return a.IsLoopback() || old(a) }
	t.Cleanup(func() { peerAllowed = old })
}

func TestSnowflakeArgs(t *testing.T) {
	a, err := parseSnowflake(sfArgs(nil))
	if err != nil {
		t.Fatal(err)
	}
	if got := strings.Join(a.hosts, " "); got != "front-a.example:443 front-b.example:443" {
		t.Errorf("con fachadas solo se conecta a ellas: %s", got)
	}
	if len(a.stun) != 2 || a.cfg.CommunicationProxy != nil {
		t.Errorf("stun %v, proxy %v", a.stun, a.cfg.CommunicationProxy)
	}
	if a, err = parseSnowflake(sfArgs(map[string]string{"fronts": ""})); err != nil || a.hosts[0] != "broker.example:443" {
		t.Errorf("sin fachadas: %v %v", a, err)
	}
	if _, err = parseSnowflake(sfArgs(map[string]string{"ampcache": "https://cdn.example/"})); err != nil {
		t.Errorf("ampcache con fachada: %v", err)
	}
	if a, err = parseSnowflake(sfArgs(map[string]string{"ice": "stun:192.0.2.1:3478"})); err != nil || len(a.stun) != 0 {
		t.Errorf("STUN por IP: %v %v", a, err)
	}
	// Sin el filtro, varios de estos terminarían el proceso (log.Fatal).
	for name, change := range map[string]map[string]string{
		"sin url":              {"url": ""},
		"http":                 {"url": "http://broker.example/"},
		"cola SQS":             {"sqsqueue": "https://sqs.us-east-1.amazonaws.com/1/a", "url": ""},
		"cola SQS y url":       {"sqsqueue": "https://sqs.us-east-1.amazonaws.com/1/a"},
		"proxy ajeno":          {"proxy": "socks5://192.0.2.1:1080"},
		"max":                  {"max": "9"},
		"sin ice":              {"ice": ""},
		"ice turn":             {"ice": "turn:turn.example:3478"},
		"ice sin esquema":      {"ice": "stun.example:3478"},
		"ice vacío":            {"ice": "stun:a.example:1,"},
		"demasiados ice":       {"ice": strings.TrimSuffix(strings.Repeat("stun:a.example:1,", maxStun+1), ",")},
		"utls desconocido":     {"utls-imitate": "hellonadie"},
		"fachada con ruta":     {"fronts": "a.example/x?y=1"},
		"fachada vacía":        {"fronts": "a.example,"},
		"front y fronts":       {"front": "c.example"},
		"ampcache sin fachada": {"ampcache": "https://cdn.example/", "fronts": ""},
	} {
		if _, err := parseSnowflake(sfArgs(change)); err == nil {
			t.Errorf("%s: aceptado", name)
		}
	}
}

func TestPublicAddr(t *testing.T) {
	for _, a := range []string{"8.8.8.8", "142.250.0.1", "2001:4860:4860::8888", "::ffff:8.8.8.8"} {
		if !publicAddr(netip.MustParseAddr(a)) {
			t.Errorf("%s: rechazada", a)
		}
	}
	for _, a := range []string{"127.0.0.1", "::1", "10.0.2.2", "192.168.1.1", "172.16.0.1", "169.254.1.1", "100.64.0.1", "198.18.0.1",
		"0.0.0.0", "0.1.2.3", "224.0.0.251", "255.255.255.255", "240.0.0.1", "fe80::1", "fd00::1", "ff02::1", "::", "::ffff:192.168.1.1"} {
		if publicAddr(netip.MustParseAddr(a)) {
			t.Errorf("%s: aceptada", a)
		}
	}
}

// relayRequest se presenta al relé y hace una petición.
func relayRequest(t *testing.T, s *Server, user, pass string, cmd byte, target []byte) (net.Conn, *bufio.Reader, byte) {
	t.Helper()
	c, err := net.Dial("tcp", s.relay.ln.Addr().String())
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { c.Close() })
	_ = c.SetDeadline(time.Now().Add(10 * time.Second))
	br := bufio.NewReader(c)
	msg := append([]byte{5, 1, 2, 1, byte(len(user))}, user...)
	_, _ = c.Write(append(append(msg, byte(len(pass))), pass...))
	var st [4]byte
	if _, err := io.ReadFull(br, st[:]); err != nil || st[3] != 0 {
		return c, br, 0xff
	}
	_, _ = c.Write(append([]byte{5, cmd, 0}, target...))
	if _, err := io.ReadFull(br, st[:2]); err != nil {
		return c, br, 0xfe
	}
	return c, br, st[1]
}

func domain(name string, port uint16) []byte {
	return binary.BigEndian.AppendUint16(append([]byte{atypDomain, byte(len(name))}, name...), port)
}

func TestRelayOnlyReachesTheBridgeHosts(t *testing.T) {
	up := httptest.NewServer(http.NotFoundHandler())
	defer up.Close()
	n := &network{up: map[string]string{"192.0.2.10:443": up.Listener.Addr().String()}}
	var asked sync.Map
	s := sfServer(t, n.dial, nil, func(h string) []netip.Addr {
		asked.Store(h, true)
		return []netip.Addr{netip.MustParseAddr("192.0.2.10")}
	})
	u, p := s.relay.user, s.relay.pass
	for name, c := range map[string]struct {
		user, pass string
		cmd        byte
		target     []byte
		want       byte
	}{
		"fachada":           {u, p, cmdConnect, domain("Front-A.example", 443), repSucceeded},
		"sin contraseña":    {u, "", cmdConnect, domain("front-a.example", 443), 0xff},
		"otra contraseña":   {u, strings.Repeat("0", 32), cmdConnect, domain("front-a.example", 443), 0xff},
		"otro puerto":       {u, p, cmdConnect, domain("front-a.example", 80), repNotAllowed},
		"intermediario":     {u, p, cmdConnect, domain("broker.example", 443), repNotAllowed},
		"otro nombre":       {u, p, cmdConnect, domain("www.example", 443), repNotAllowed},
		"por IP":            {u, p, cmdConnect, []byte{atypIPv4, 192, 0, 2, 10, 1, 187}, repNotAllowed},
		"bind":              {u, p, 2, domain("front-a.example", 443), repCmdUnsup},
		"UDP sin protector": {u, p, cmdAssociate, []byte{atypIPv4, 0, 0, 0, 0, 0, 0}, repFailure},
	} {
		if _, _, rep := relayRequest(t, s, c.user, c.pass, c.cmd, c.target); rep != c.want {
			t.Errorf("%s: %d, se esperaba %d", name, rep, c.want)
		}
	}
	asked.Range(func(k, _ any) bool {
		if k != "front-a.example" {
			t.Errorf("se resolvió %v", k)
		}
		return true
	})
}

// associate pide una asociación UDP y devuelve la dirección del relé.
func associate(t *testing.T, s *Server) netip.AddrPort {
	t.Helper()
	_, br, rep := relayRequest(t, s, s.relay.user, s.relay.pass, cmdAssociate, []byte{atypIPv4, 0, 0, 0, 0, 0, 0})
	if rep != repSucceeded {
		t.Fatalf("asociación: %d", rep)
	}
	var b [8]byte // reservado, tipo, IPv4 y puerto
	if _, err := io.ReadFull(br, b[:]); err != nil || b[1] != atypIPv4 {
		t.Fatal(err, b)
	}
	return netip.AddrPortFrom(netip.AddrFrom4([4]byte(b[2:6])), binary.BigEndian.Uint16(b[6:]))
}

func udpEcho(t *testing.T) (netip.AddrPort, *atomic.Int32) {
	t.Helper()
	c, err := net.ListenUDP("udp4", &net.UDPAddr{IP: net.IPv4(127, 0, 0, 1)})
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { c.Close() })
	var n atomic.Int32
	go func() {
		b := make([]byte, 4096)
		for {
			k, from, err := c.ReadFromUDPAddrPort(b)
			if err != nil {
				return
			}
			n.Add(1)
			_, _ = c.WriteToUDPAddrPort(b[:k], from)
		}
	}()
	return c.LocalAddr().(*net.UDPAddr).AddrPort(), &n
}

func TestRelayUDPIsOnlyForThisProcess(t *testing.T) {
	allowLoopback(t)
	var protects atomic.Int32
	s := sfServer(t, nil, ProtectedListener(func(int) bool { protects.Add(1); return true }), nil)
	to := associate(t, s)
	echo, seen := udpEcho(t)
	packet := joinDatagram(echo, []byte("hola"))

	// Otra app no puede tener un socket de este proceso conectado al relé:
	// aquí se imita con uno sin conectar, que es lo que se vería desde fuera.
	foreign, err := net.ListenUDP("udp4", &net.UDPAddr{IP: net.IPv4(127, 0, 0, 1)})
	if err != nil {
		t.Fatal(err)
	}
	defer foreign.Close()
	for range 20 {
		_, _ = foreign.WriteToUDPAddrPort(packet, to)
	}
	time.Sleep(200 * time.Millisecond)
	if n := seen.Load(); n != 0 {
		t.Fatalf("salieron %d paquetes de un socket ajeno", n)
	}

	own, err := net.Dial("udp", to.String())
	if err != nil {
		t.Fatal(err)
	}
	defer own.Close()
	_ = own.SetDeadline(time.Now().Add(5 * time.Second))
	b := make([]byte, 100)
	_, _ = own.Write(packet)
	n, err := own.Read(b)
	if err != nil || !bytes.Equal(b[:n], packet) {
		t.Fatalf("eco: %q %v", b[:n], err)
	}
	// Con el cliente ya fijado, los demás siguen fuera.
	before := seen.Load()
	_, _ = foreign.WriteToUDPAddrPort(packet, to)
	time.Sleep(100 * time.Millisecond)
	if seen.Load() != before {
		t.Error("salió un paquete ajeno tras fijar el cliente")
	}
	if protects.Load() != 1 {
		t.Errorf("%d sockets protegidos, se esperaba 1", protects.Load())
	}
}

func TestRelayUDPNeverReachesTheLocalNetwork(t *testing.T) {
	s := sfServer(t, nil, ProtectedListener(func(int) bool { return true }), nil)
	echo, seen := udpEcho(t) // 127.0.0.1: aquí sin allowLoopback
	own, err := net.Dial("udp", associate(t, s).String())
	if err != nil {
		t.Fatal(err)
	}
	defer own.Close()
	for range 5 {
		_, _ = own.Write(joinDatagram(echo, []byte("sondeo")))
		_, _ = own.Write(joinDatagram(netip.AddrPortFrom(netip.MustParseAddr("::ffff:127.0.0.1"), echo.Port()), []byte("sondeo")))
	}
	time.Sleep(200 * time.Millisecond)
	if seen.Load() != 0 {
		t.Error("el relé escribió en la red local")
	}
}

func TestRelayUDPNeedsProtection(t *testing.T) {
	s := sfServer(t, nil, ProtectedListener(func(int) bool { return false }), nil)
	if _, _, rep := relayRequest(t, s, s.relay.user, s.relay.pass, cmdAssociate, []byte{atypIPv4, 0, 0, 0, 0, 0, 0}); rep != repFailure {
		t.Errorf("asociación sin proteger: %d", rep)
	}
}

func TestRelayEndsWhenItsClientIsGone(t *testing.T) {
	old := associateCheck
	associateCheck = 50 * time.Millisecond
	t.Cleanup(func() { associateCheck = old })
	s := sfServer(t, nil, ProtectedListener(func(int) bool { return true }), nil)
	to := associate(t, s)
	own, err := net.Dial("udp", to.String())
	if err != nil {
		t.Fatal(err)
	}
	time.Sleep(200 * time.Millisecond)
	count := func() int { s.mu.Lock(); defer s.mu.Unlock(); return len(s.conns) }
	if n := count(); n != 3 {
		t.Fatalf("%d conexiones con el cliente abierto, se esperaban 3", n)
	}
	own.Close() // la de control sigue abierta, como hace snowflake
	for range 60 {
		if count() == 0 {
			return
		}
		time.Sleep(50 * time.Millisecond)
	}
	t.Errorf("quedan %d conexiones", count())
}

func dnsQuery(t *testing.T, name string, typ dnsmessage.Type) []byte {
	t.Helper()
	m := dnsmessage.Message{Header: dnsmessage.Header{ID: 77, RecursionDesired: true},
		Questions: []dnsmessage.Question{{Name: dnsmessage.MustNewName(name), Type: typ, Class: dnsmessage.ClassINET}}}
	b, err := m.Pack()
	if err != nil {
		t.Fatal(err)
	}
	return b
}

func TestRelayAnswersDNSWithoutSendingIt(t *testing.T) {
	var out atomic.Int32
	s := sfServer(t, nil, ProtectedListener(func(int) bool { out.Add(1); return true }), func(h string) []netip.Addr {
		if h != "stun-a.example" {
			t.Errorf("se resolvió %s", h)
			return nil
		}
		return []netip.Addr{netip.MustParseAddr("192.0.2.5"), netip.MustParseAddr("2001:db8::5")}
	})
	for _, c := range []struct {
		name string
		typ  dnsmessage.Type
		want string
		code dnsmessage.RCode
	}{
		{"stun-a.example.", dnsmessage.TypeA, "192.0.2.5", 0},
		{"STUN-a.example.", dnsmessage.TypeAAAA, "2001:db8::5", 0},
		{"192.0.2.77.", dnsmessage.TypeA, "192.0.2.77", 0},
		{"otro.example.", dnsmessage.TypeA, "", dnsmessage.RCodeNameError},
		{"front-a.example.", dnsmessage.TypeA, "", dnsmessage.RCodeNameError},
	} {
		var m dnsmessage.Message
		if err := m.Unpack(s.relay.resolve(dnsQuery(t, c.name, c.typ))); err != nil {
			t.Fatal(err)
		}
		got := ""
		for _, a := range m.Answers {
			switch b := a.Body.(type) {
			case *dnsmessage.AResource:
				got += netip.AddrFrom4(b.A).String()
			case *dnsmessage.AAAAResource:
				got += netip.AddrFrom16(b.AAAA).String()
			}
		}
		if got != c.want || m.RCode != c.code || m.ID != 77 {
			t.Errorf("%s: %q %v", c.name, got, m.RCode)
		}
	}
	if s.relay.resolve([]byte("no es DNS")) != nil || s.relay.resolve(nil) != nil {
		t.Error("contestó a algo que no es una consulta")
	}
	// Por el socket: la consulta va a 1.1.1.1 y la respuesta sale de aquí.
	own, err := net.Dial("udp", associate(t, s).String())
	if err != nil {
		t.Fatal(err)
	}
	defer own.Close()
	_ = own.SetDeadline(time.Now().Add(5 * time.Second))
	resolver := netip.MustParseAddrPort("1.1.1.1:53")
	_, _ = own.Write(joinDatagram(resolver, dnsQuery(t, "stun-a.example.", dnsmessage.TypeA)))
	b := make([]byte, 1024)
	n, err := own.Read(b)
	if err != nil {
		t.Fatal(err)
	}
	from, data, ok := splitDatagram(b[:n])
	var m dnsmessage.Message
	if !ok || from != resolver || m.Unpack(data) != nil || len(m.Answers) != 1 {
		t.Errorf("respuesta de %v: %v", from, m)
	}
}

func FuzzSplitDatagram(f *testing.F) {
	f.Add(joinDatagram(netip.MustParseAddrPort("192.0.2.1:3478"), []byte("x")))
	f.Add(joinDatagram(netip.MustParseAddrPort("[2001:db8::1]:3478"), nil))
	f.Add([]byte{0, 0, 1, 1, 1, 2, 3, 4, 0, 5})
	f.Fuzz(func(t *testing.T, b []byte) {
		to, data, ok := splitDatagram(b)
		if ok && (to.Port() == 0 || len(data) > len(b)-10) {
			t.Errorf("%v %d", to, len(data))
		}
		_ = (&relay{}).resolve(b)
	})
}

// snowflakeNet es una red snowflake entera en 127.0.0.1: broker, servidor STUN,
// un voluntario y el servidor con un eco.
type snowflakeNet struct {
	broker         *httptest.Server
	stun           netip.AddrPort
	delay          atomic.Int64 // lo que tarda el broker en dar un voluntario
	offers, stuns  atomic.Int32
	tcpDials       atomic.Int32
	lastOffer      atomic.Value
	serverAddr     string
	volunteerConns sync.Map
}

func startSnowflakeNet(t *testing.T) *snowflakeNet {
	t.Helper()
	n := &snowflakeNet{}

	free, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	addr := free.Addr().(*net.TCPAddr)
	free.Close()
	ln, err := server.NewSnowflakeServer(nil).Listen(addr, 1)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { ln.Close() })
	n.serverAddr = addr.String()
	go func() {
		for {
			c, err := ln.Accept()
			if err != nil {
				return
			}
			go func() { _, _ = io.Copy(c, c); c.Close() }()
		}
	}()

	su, err := net.ListenUDP("udp4", &net.UDPAddr{IP: net.IPv4(127, 0, 0, 1)})
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { su.Close() })
	n.stun = su.LocalAddr().(*net.UDPAddr).AddrPort()
	go func() {
		b := make([]byte, 1500)
		for {
			k, from, err := su.ReadFromUDPAddrPort(b)
			if err != nil {
				return
			}
			n.stuns.Add(1)
			m := &stun.Message{Raw: append([]byte(nil), b[:k]...)}
			if m.Decode() != nil {
				continue
			}
			// Una dirección pública inventada: la oferta necesita una.
			r, err := stun.Build(m, stun.BindingSuccess, &stun.XORMappedAddress{IP: net.IPv4(203, 0, 113, 7), Port: int(from.Port())}, stun.Fingerprint)
			if err == nil {
				_, _ = su.WriteToUDPAddrPort(r.Raw, from)
			}
		}
	}()

	trap, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { trap.Close() })
	go func() {
		for {
			c, err := trap.Accept()
			if err != nil {
				return
			}
			n.tcpDials.Add(1)
			c.Close()
		}
	}()

	n.broker = httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		n.offers.Add(1)
		body, _ := io.ReadAll(r.Body)
		req, err := messages.DecodeClientPollRequest(body)
		if err != nil || r.URL.Path != "/client" {
			http.Error(w, "petición", http.StatusBadRequest)
			return
		}
		n.lastOffer.Store(*req)
		time.Sleep(time.Duration(n.delay.Load()))
		answer, err := n.volunteer(t, req.Offer, trap.Addr().(*net.TCPAddr).Port)
		if err != nil {
			http.Error(w, err.Error(), http.StatusInternalServerError)
			return
		}
		out, _ := (&messages.ClientPollResponse{Answer: answer}).EncodePollResponse()
		_, _ = w.Write(out)
	}))
	t.Cleanup(n.broker.Close)
	return n
}

// volunteer contesta una oferta y une el canal de datos con el servidor. Añade
// un candidato TCP pasivo: nadie debe conectarse a él.
func (n *snowflakeNet) volunteer(t *testing.T, offer string, trap int) (string, error) {
	desc, err := util.DeserializeSessionDescription(offer)
	if err != nil {
		return "", err
	}
	uc, err := net.ListenUDP("udp4", &net.UDPAddr{IP: net.IPv4(127, 0, 0, 1)})
	if err != nil {
		return "", err
	}
	e := webrtc.SettingEngine{}
	e.SetIncludeLoopbackCandidate(true)
	mux := webrtc.NewICEUDPMux(nil, uc)
	e.SetICEUDPMux(mux)
	pc, err := webrtc.NewAPI(webrtc.WithSettingEngine(e)).NewPeerConnection(webrtc.Configuration{})
	if err != nil {
		return "", err
	}
	t.Cleanup(func() { pc.Close(); mux.Close(); uc.Close() })
	pc.OnDataChannel(func(dc *webrtc.DataChannel) {
		pr, pw := io.Pipe()
		dc.OnMessage(func(m webrtc.DataChannelMessage) { _, _ = pw.Write(m.Data) })
		dc.OnClose(func() { pw.Close() })
		dc.OnOpen(func() {
			ws, _, err := websocket.DefaultDialer.Dial("ws://"+n.serverAddr+"/", nil)
			if err != nil {
				t.Error(err)
				return
			}
			c := websocketconn.New(ws)
			t.Cleanup(func() { c.Close() })
			go func() { _, _ = io.Copy(c, pr) }()
			go func() {
				b := make([]byte, 1500)
				for {
					k, err := c.Read(b)
					if err != nil {
						return
					}
					_ = dc.Send(b[:k])
				}
			}()
		})
	})
	if err := pc.SetRemoteDescription(*desc); err != nil {
		return "", err
	}
	a, err := pc.CreateAnswer(nil)
	if err != nil {
		return "", err
	}
	done := webrtc.GatheringCompletePromise(pc)
	if err := pc.SetLocalDescription(a); err != nil {
		return "", err
	}
	<-done
	l := *pc.LocalDescription()
	l.SDP += fmt.Sprintf("a=candidate:99 1 tcp 2105458943 127.0.0.1 %d typ host tcptype passive\r\n", trap)
	return util.SerializeSessionDescription(&l)
}

// sfLocal conecta el servidor con la red de pruebas: el broker por HTTP, que
// con una línea de verdad no se puede pedir.
func sfLocal(t *testing.T, n *snowflakeNet, protect func(int) bool) (*Server, *network) {
	t.Helper()
	nw := &network{up: map[string]string{"192.0.2.10:80": n.broker.Listener.Addr().String()}}
	guard := ProtectedDialer(protect)
	s := sfServer(t, func(ctx context.Context, network, addr string) (net.Conn, error) {
		c, err := guard(ctx, network, nw.up[addr])
		if err == nil {
			nw.mu.Lock()
			nw.dialed = append(nw.dialed, addr)
			nw.mu.Unlock()
		}
		return c, err
	}, ProtectedListener(protect), func(string) []netip.Addr { return []netip.Addr{netip.MustParseAddr("192.0.2.10")} })
	a, err := parseSnowflake(sfArgs(map[string]string{"fronts": "", "utls-imitate": "", "ice": "stun:" + n.stun.String()}))
	if err != nil {
		t.Fatal(err)
	}
	a.cfg.BrokerURL = "http://broker.example/"
	s.relay.hosts["broker.example:80"] = true
	s.bridges[testID].snowflake.args = a
	return s, nw
}

func TestSnowflakeEndToEnd(t *testing.T) {
	allowLoopback(t)
	n := startSnowflakeNet(t)
	var protects atomic.Int32
	s, nw := sfLocal(t, n, func(int) bool { protects.Add(1); return true })
	c, rep := socksConnect(t, s.Addr(), okAuth, sfAddr)
	if c == nil {
		t.Fatalf("SOCKS: %d", rep)
	}
	defer c.Close()
	_ = c.SetDeadline(time.Now().Add(40 * time.Second))
	sent := bytes.Repeat([]byte("0123456789abcdef"), 8192) // 128 KiB
	go func() { _, _ = c.Write(sent) }()
	got := make([]byte, len(sent))
	if _, err := io.ReadFull(c, got); err != nil {
		t.Fatalf("eco: %v (ofertas %d, STUN %d)", err, n.offers.Load(), n.stuns.Load())
	}
	if !bytes.Equal(sent, got) {
		t.Fatal("el eco no coincide")
	}
	if nw.list() == "" || n.stuns.Load() == 0 || protects.Load() < 2 {
		t.Errorf("TCP %q, STUN %d, sockets protegidos %d", nw.list(), n.stuns.Load(), protects.Load())
	}
	req := n.lastOffer.Load().(messages.ClientPollRequest)
	if req.Fingerprint != sfFP {
		t.Errorf("huella pedida al broker: %s", req.Fingerprint)
	}
	// La oferta va a un desconocido: solo la dirección que vio el servidor STUN,
	// y como interna la del relé, no la del teléfono.
	desc, err := util.DeserializeSessionDescription(req.Offer)
	if err != nil {
		t.Fatal(err)
	}
	for _, l := range strings.Split(desc.SDP, "\r\n") {
		if strings.HasPrefix(l, "a=candidate:") && (!strings.Contains(l, "203.0.113.7") || !strings.Contains(l, "raddr 127.0.0.1 ")) {
			t.Errorf("candidato en la oferta: %s", l)
		}
	}
	if n.tcpDials.Load() != 0 {
		t.Error("conectó por TCP con el voluntario, sin pasar por el relé")
	}

	// Cerrar no deja nada: ni sockets ni sesiones.
	start := time.Now()
	s.Close()
	if d := time.Since(start); d > 10*time.Second {
		t.Errorf("Close tardó %v", d)
	}
	if len(s.conns) != 0 {
		t.Errorf("quedan %d conexiones", len(s.conns))
	}
}

// Arti se va a los 10 s; lo que ya se buscó sirve para su siguiente intento.
func TestSnowflakeSearchOutlivesAnImpatientClient(t *testing.T) {
	allowLoopback(t)
	n := startSnowflakeNet(t)
	n.delay.Store(int64(1500 * time.Millisecond))
	s, _ := sfLocal(t, n, func(int) bool { return true })
	for range 3 {
		c, err := net.Dial("tcp", s.Addr())
		if err != nil {
			t.Fatal(err)
		}
		auth := okAuth
		_, _ = c.Write(append(append([]byte{5, 1, 2, 1, byte(len(auth))}, auth...), 1, 0))
		_, _ = c.Write([]byte{5, 1, 0, 1, 192, 0, 2, 3, 0, 80})
		time.Sleep(300 * time.Millisecond)
		c.Close()
	}
	c, rep := socksConnect(t, s.Addr(), okAuth, sfAddr)
	if c == nil {
		t.Fatalf("SOCKS: %d", rep)
	}
	echo(t, c)
	c.Close()
	if n.offers.Load() != 1 {
		t.Errorf("%d peticiones al broker para una sola sesión", n.offers.Load())
	}
}

// Una búsqueda que nadie recoge no se queda abierta, ni retrasa la parada.
func TestSnowflakeUnclaimedSearchEnds(t *testing.T) {
	old := sfUnclaimed
	t.Cleanup(func() { sfUnclaimed = old })
	allowLoopback(t)
	for _, stop := range []bool{false, true} {
		if !stop {
			sfUnclaimed = 400 * time.Millisecond
		} else {
			sfUnclaimed = old
		}
		n := startSnowflakeNet(t)
		s, _ := sfLocal(t, n, func(int) bool { return true })
		b := s.bridges[testID].snowflake
		gone := make(chan struct{})
		close(gone)
		if c, err := b.open(gone); err == nil {
			c.Close()
			t.Fatal("no esperó al voluntario")
		}
		b.mu.Lock()
		x := b.idle
		b.mu.Unlock()
		if x == nil {
			t.Fatal("dejó de buscar al irse el cliente")
		}
		start := time.Now()
		if stop {
			s.Close()
		}
		for time.Since(start) < 5*time.Second {
			b.mu.Lock()
			x = b.idle
			b.mu.Unlock()
			if x == nil {
				break
			}
			time.Sleep(20 * time.Millisecond)
		}
		if x != nil || time.Since(start) > 5*time.Second {
			t.Errorf("parada=%v: la búsqueda sigue a los %v", stop, time.Since(start))
		}
		s.Close()
	}
}

// Las reglas que aceptan la línea (net/policy) saben qué navegadores se imitan:
// si aceptaran otro, el puente se guardaría y la biblioteca no arrancaría.
func TestPolicyKnowsTheSameImitations(t *testing.T) {
	src, err := os.ReadFile("../../policy/src/bridges.rs")
	if err != nil {
		t.Fatal(err)
	}
	_, list, _ := strings.Cut(string(src), "const IMITATED:")
	_, list, _ = strings.Cut(list, "= [")
	list, _, _ = strings.Cut(list, "];")
	var got []string
	for _, q := range strings.Split(list, ",") {
		if q = strings.Trim(q, " \n\""); q != "" {
			got = append(got, q)
		}
	}
	want := utlsutil.ListAllNames()
	slices.Sort(got)
	slices.Sort(want)
	if !slices.Equal(got, want) {
		t.Errorf("net/policy: %v\nptutil: %v", got, want)
	}
}

func TestOwnPeerWhileDescriptorsComeAndGo(t *testing.T) {
	in, err := net.ListenUDP("udp4", &net.UDPAddr{IP: net.IPv4(127, 0, 0, 1)})
	if err != nil {
		t.Fatal(err)
	}
	defer in.Close()
	port := in.LocalAddr().(*net.UDPAddr).AddrPort().Port()
	if got := ownPeer(port); got != 0 {
		t.Fatalf("sin cliente: %d", got)
	}
	stop := make(chan struct{})
	var wg sync.WaitGroup
	for range 8 {
		wg.Add(1)
		go func() {
			defer wg.Done()
			for {
				select {
				case <-stop:
					return
				default:
					if c, err := net.ListenUDP("udp4", nil); err == nil {
						c.Close()
					}
				}
			}
		}()
	}
	own, err := net.Dial("udp", in.LocalAddr().String())
	if err != nil {
		t.Fatal(err)
	}
	defer own.Close()
	want := own.LocalAddr().(*net.UDPAddr).AddrPort().Port()
	for i := range 300 {
		if got := ownPeer(port); got != want {
			t.Errorf("vuelta %d: %d, se esperaba %d", i, got, want)
			break
		}
	}
	close(stop)
	wg.Wait()
}

// Contraprueba: todo lo que snowflake envía pasa por protect. Si no deja, no
// llega nada a ningún sitio.
func TestSnowflakeSendsNothingUnprotected(t *testing.T) {
	allowLoopback(t)
	n := startSnowflakeNet(t)
	var asked atomic.Int32
	s, _ := sfLocal(t, n, func(int) bool { asked.Add(1); return false })
	gone := make(chan struct{})
	time.AfterFunc(6*time.Second, func() { close(gone) })
	if c, err := s.bridges[testID].snowflake.open(gone); err == nil {
		c.Close()
		t.Error("encontró un voluntario sin salir a la red")
	}
	if n.offers.Load() != 0 || n.stuns.Load() != 0 || n.tcpDials.Load() != 0 {
		t.Errorf("salió sin proteger: broker %d, STUN %d, TCP %d", n.offers.Load(), n.stuns.Load(), n.tcpDials.Load())
	}
	if asked.Load() == 0 {
		t.Error("no se intentó nada: la prueba no demuestra nada")
	}
}
