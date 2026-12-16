// libunboundpt.so: transportes conectables de Tor en el proceso del túnel.
//
// El motor (libunboundnet.so) la carga con dlopen solo cuando hay puentes
// con transporte, para no arrancar el runtime de Go en los demás modos.
//
//	char *UnboundPtStart(const char *config_json, unbound_protect_fn protect,
//	                     unbound_resolve_fn resolve);
//	void  UnboundPtStop(void);
//	void  UnboundPtFree(char *result);
//
// UnboundPtStart devuelve JSON: {"addr":"127.0.0.1:puerto"} o {"error":"..."};
// el resultado se libera con UnboundPtFree. protect(fd) devuelve distinto de
// cero si el socket quedó fuera de la VPN. resolve(nombre, buf, cap) escribe en
// buf las IP del nombre separadas por espacios y devuelve cuántos octetos, o -1.
package main

/*
#include <stdlib.h>
typedef int (*unbound_protect_fn)(int fd);
static int unbound_call_protect(unbound_protect_fn f, int fd) { return f(fd); }
typedef int (*unbound_resolve_fn)(const char *host, char *buf, int cap);
static int unbound_call_resolve(unbound_resolve_fn f, const char *host, char *buf, int cap) { return f(host, buf, cap); }
*/
import "C"

import (
	"encoding/json"
	"net/netip"
	"runtime/debug"
	"strings"
	"sync"
	"unsafe"

	"github.com/orelvis15/unbound-os/net/pt/shim"
)

// Límite blando del montón de Go con el perfil de poca memoria.
const lowMemoryLimit = 24 << 20

var (
	mu  sync.Mutex
	srv *shim.Server
)

//export UnboundPtStart
func UnboundPtStart(config *C.char, protect C.unbound_protect_fn, resolve C.unbound_resolve_fn) *C.char {
	mu.Lock()
	defer mu.Unlock()
	if srv != nil {
		srv.Close()
		srv = nil
	}
	if config == nil || protect == nil || resolve == nil {
		return result("", "args")
	}
	var cfg shim.Config
	if err := json.Unmarshal([]byte(C.GoString(config)), &cfg); err != nil {
		return result("", "json")
	}
	if cfg.LowMemory {
		debug.SetMemoryLimit(lowMemoryLimit)
	}
	pf := protect
	guard := func(fd int) bool { return C.unbound_call_protect(pf, C.int(fd)) != 0 }
	s, err := shim.New(cfg, shim.ProtectedDialer(guard), shim.ProtectedListener(guard), func(host string) []netip.Addr { return callResolve(resolve, host) })
	if err != nil {
		return result("", err.Error())
	}
	srv = s
	return result(s.Addr(), "")
}

// resolveCap da para más direcciones de las que se prueban.
const resolveCap = 1024

func callResolve(f C.unbound_resolve_fn, host string) []netip.Addr {
	h := C.CString(host)
	defer C.free(unsafe.Pointer(h))
	buf := (*C.char)(C.malloc(resolveCap))
	defer C.free(unsafe.Pointer(buf))
	n := C.unbound_call_resolve(f, h, buf, resolveCap)
	if n <= 0 || n > resolveCap {
		return nil
	}
	var out []netip.Addr
	for _, t := range strings.Fields(C.GoStringN(buf, n)) {
		if a, err := netip.ParseAddr(t); err == nil {
			out = append(out, a)
		}
	}
	return out
}

//export UnboundPtStop
func UnboundPtStop() {
	mu.Lock()
	defer mu.Unlock()
	if srv != nil {
		srv.Close()
		srv = nil
	}
}

//export UnboundPtFree
func UnboundPtFree(p *C.char) {
	C.free(unsafe.Pointer(p))
}

func result(addr, errText string) *C.char {
	out := map[string]string{}
	if errText != "" {
		out["error"] = errText
	} else {
		out["addr"] = addr
	}
	b, _ := json.Marshal(out)
	return C.CString(string(b))
}

func main() {}
