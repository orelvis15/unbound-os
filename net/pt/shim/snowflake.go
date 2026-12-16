package shim

import (
	"errors"
	"fmt"
	"io"
	"log"
	"net"
	"net/netip"
	"net/url"
	"strings"
	"sync"
	"time"

	utlsutil "gitlab.torproject.org/tpo/anti-censorship/pluggable-transports/ptutil/utls"
	sf "gitlab.torproject.org/tpo/anti-censorship/pluggable-transports/snowflake/v2/client/lib"
	"gitlab.torproject.org/tpo/anti-censorship/pluggable-transports/snowflake/v2/common/event"
)

func init() {
	// snowflake anota con log los puentes y las direcciones de cada sesión.
	log.SetOutput(io.Discard)
}

const maxStun = 16

// snowflakeArgs es la configuración de un puente snowflake y los nombres que
// necesita.
type snowflakeArgs struct {
	cfg sf.ClientConfig
	// hosts: servidores HTTPS a los que se conecta, "nombre:puerto".
	hosts []string
	stun  []string
}

// parseSnowflake valida los argumentos. Con una configuración incompleta
// snowflake no devuelve un error: termina el proceso (log.Fatal). Por eso todo
// lo que no se conoce se rechaza, incluido:
//
//   - sqsqueue: su cliente de Amazon no usa el SOCKS5 y saldría sin proteger.
//   - proxy: el único SOCKS5 es el de relay.go.
func parseSnowflake(args map[string]string) (*snowflakeArgs, error) {
	a := &snowflakeArgs{}
	var fronts []string
	for k, v := range args {
		switch k {
		case "url", "ampcache", "fingerprint":
		case "fronts", "front":
			if fronts != nil {
				return nil, errors.New("fronts")
			}
			fronts = strings.Split(v, ",")
		case "ice":
			for _, e := range strings.Split(v, ",") {
				host, ok := stunHost(e)
				if !ok {
					return nil, errors.New("ice")
				}
				a.cfg.ICEAddresses = append(a.cfg.ICEAddresses, e)
				if _, err := netip.ParseAddr(host); err != nil {
					a.stun = append(a.stun, strings.ToLower(host))
				}
			}
		case "utls-imitate":
			if _, err := utlsutil.NameToUTLSID(v); err != nil {
				return nil, errors.New("utls-imitate")
			}
			a.cfg.UTLSClientID = v
		case "utls-nosni":
			a.cfg.UTLSRemoveSNI = v == "true" || v == "yes"
		default:
			return nil, errors.New("argumento")
		}
	}
	if n := len(a.cfg.ICEAddresses); n == 0 || n > maxStun {
		return nil, errors.New("ice")
	}
	broker, ok := httpsHost(args["url"])
	if !ok {
		return nil, errors.New("url")
	}
	a.cfg.BrokerURL = args["url"]
	a.cfg.BridgeFingerprint = args["fingerprint"]
	if amp, ok := args["ampcache"]; ok {
		// Sin fachada, el nombre de la caché lleva el del intermediario.
		if _, ok := httpsHost(amp); !ok || fronts == nil {
			return nil, errors.New("ampcache")
		}
		a.cfg.AmpCacheURL = amp
	}
	if fronts == nil {
		a.hosts = []string{broker}
		return a, nil
	}
	for _, f := range fronts {
		h, ok := httpsHost("https://" + f)
		if !ok {
			return nil, errors.New("fronts")
		}
		a.hosts = append(a.hosts, h)
	}
	a.cfg.FrontDomains = fronts
	return a, nil
}

// httpsHost devuelve "nombre:puerto" de una URL https, en minúsculas.
func httpsHost(raw string) (string, bool) {
	u, err := url.Parse(raw)
	if err != nil || u.Scheme != "https" || u.Hostname() == "" || u.User != nil || u.RawQuery != "" {
		return "", false
	}
	port := u.Port()
	if port == "" {
		port = "443"
	}
	return net.JoinHostPort(strings.ToLower(u.Hostname()), port), true
}

// stunHost devuelve el servidor de "stun:servidor[:puerto]", lo único que
// snowflake sabe usar.
func stunHost(entry string) (string, bool) {
	rest, ok := strings.CutPrefix(entry, "stun:")
	if !ok || rest == "" || strings.ContainsAny(rest, "/?@ ") {
		return "", false
	}
	host, port, err := net.SplitHostPort(rest)
	if err != nil {
		return rest, !strings.Contains(rest, ":")
	}
	return host, host != "" && port != ""
}

// sfBridge es un puente snowflake con su sesión sin recoger.
//
// Arti abandona un puente a los 10 s (tor-chanmgr, sin opción para cambiarlo)
// y encontrar un voluntario puede costar más. Por eso la sesión no es de la
// conexión que la pidió: si Arti se va, se sigue buscando y su siguiente
// intento la encuentra hecha.
type sfBridge struct {
	s    *Server
	args *snowflakeArgs
	// idle es la sesión que nadie ha recogido. El mutex protege también sus campos.
	mu   sync.Mutex
	idle *sfSession
}

type sfSession struct {
	conn net.Conn
	err  error
	// up: hay un voluntario conectado.
	up bool
	// used: la última vez que alguien la esperaba.
	used time.Time
	// wake se cierra y se renueva con cada cambio; claimed, al recogerla.
	wake, claimed chan struct{}
}

// sfUnclaimed es lo que se guarda una sesión que nadie recoge: Arti vuelve a
// probar un puente caído a los 30 s y luego cada vez más tarde. Variable solo
// para las pruebas.
var sfUnclaimed = 2 * time.Minute

var errVolunteer = errors.New("sin voluntario")

// open espera a que haya un voluntario y entrega la sesión. gone se cierra si
// quien la pidió ya no está.
func (b *sfBridge) open(gone <-chan struct{}) (net.Conn, error) {
	limit := time.NewTimer(bridgeTimeout)
	defer limit.Stop()
	for {
		b.mu.Lock()
		if b.idle == nil {
			b.idle = b.start()
		}
		x := b.idle
		x.used = time.Now()
		if x.err != nil || x.up && x.conn != nil {
			b.idle = nil
			close(x.claimed)
			b.mu.Unlock()
			return x.conn, x.err
		}
		wake := x.wake
		b.mu.Unlock()
		select {
		case <-wake:
		case <-gone:
			return nil, errClosed
		case <-b.s.ctx.Done():
			return nil, errClosed
		case <-limit.C:
			return nil, errVolunteer
		}
	}
}

// start empieza una sesión. Con el mutex cogido.
func (b *sfBridge) start() *sfSession {
	x := &sfSession{wake: make(chan struct{}), claimed: make(chan struct{})}
	change := func(f func()) {
		b.mu.Lock()
		defer b.mu.Unlock()
		f()
		close(x.wake)
		x.wake = make(chan struct{})
	}
	b.s.wg.Add(1)
	go func() {
		defer b.s.wg.Done()
		conn, err := b.s.dialSnowflake(b.args, func(up bool) { change(func() { x.up = up }) })
		change(func() { x.conn, x.err = conn, err })
		if err != nil {
			return
		}
		tick := time.NewTicker(sfUnclaimed / 8)
		defer tick.Stop()
		for {
			select {
			case <-x.claimed:
				return
			case <-b.s.ctx.Done():
			case <-tick.C:
			}
			b.mu.Lock()
			if b.idle != x {
				b.mu.Unlock()
				return // la recogieron justo ahora
			}
			expired := b.s.ctx.Err() != nil || time.Since(x.used) > sfUnclaimed
			if expired {
				b.idle = nil
			}
			b.mu.Unlock()
			if expired {
				conn.Close()
				return
			}
		}
	}()
	return x
}

// volunteers traduce los avisos de snowflake: hay voluntario o ya no.
type volunteers func(up bool)

func (f volunteers) OnNewSnowflakeEvent(e event.SnowflakeEvent) {
	switch e.(type) {
	case event.EventOnSnowflakeConnected:
		f(true)
	case event.EventOnSnowflakeConnectionFailed:
		f(false)
	}
}

// dialSnowflake empieza a buscar voluntarios; vuelve antes de encontrarlos.
func (s *Server) dialSnowflake(a *snowflakeArgs, notify volunteers) (_ net.Conn, err error) {
	defer func() {
		if p := recover(); p != nil {
			err = fmt.Errorf("snowflake: %v", p)
		}
	}()
	s.relay.prime(a.stun)
	cfg := a.cfg
	cfg.CommunicationProxy = s.relay.url()
	t, err := sf.NewSnowflakeClient(cfg)
	if err != nil {
		return nil, err
	}
	t.AddSnowflakeEventListener(notify)
	c, err := t.Dial()
	if err != nil {
		return nil, err
	}
	return &onceConn{Conn: c}, nil
}

// onceConn cierra una sola vez: handle puede cerrar desde dos sitios.
type onceConn struct {
	net.Conn
	once sync.Once
}

func (c *onceConn) Close() (err error) {
	c.once.Do(func() { err = c.Conn.Close() })
	return err
}
