# Unbound OS · Especificación técnica y laboratorio Android

**Revisión 0.2 · 13 de diciembre de 2026**  
**Estado** Diseño, pruebas de referencia e implementación de laboratorio en curso. Sin ROM publicada, servidores operativos ni certificación de dispositivos. La revisión 0.1 usaba el nombre provisional FreedOS, cercano a FreeDOS, que ya identificaba a [otro sistema operativo](https://www.freedos.org/); el nombre pasa a Unbound OS. "Unbound" coincide con el resolvedor DNS de NLnet Labs: revisar la marca antes de publicar.

**Cambios en 0.2.** Nombre definitivo de trabajo, rutas reales del repositorio ([tabla de correspondencia](#correspondencia-con-el-repositorio)), base GrapheneOS completa en lugar de una serie pequeña de parches (§3), canal de emulador goldfish para Mac Apple Silicon además de Cuttlefish, protocolo de malla concreto de Neo Mambí Mesh Chat (§6) y estado de verificación actualizado en [ESTADO.md](ESTADO.md) (sustituye al §15).

### Correspondencia con el repositorio

| Ruta propuesta en 0.1 | Ruta en `vendor/unbound` (este repositorio) |
|---|---|
| device/freedos/cf/ | products/ (Cuttlefish y emulador goldfish) |
| packages/apps/UnboundSettings/ | apps/ui-settings/ y rust/apps/settings/ (UnboundSettings) |
| packages/apps/UnboundTunnel/ | apps/tunnel/ (UnboundTunnel) |
| external/freednet/ | net/ (unbound-net, unbound-policy) |
| packages/apps/UnboundMesh/ | apps/mesh/, apps/meshcore/, rust/mesh/ y rust/apps/mesh/ (UnboundMesh) |
| frameworks/base/ | patches/frameworks/base/ |
| system/sepolicy/ y política del producto | products/sepolicy/ |
| tests/freedos/ | tests/ y apps/probe/ |

## 1. Qué se construye y qué se puede probar hoy

El objetivo es entregar a una persona en Cuba un teléfono que, desde su primera conexión, proteja el tráfico de las aplicaciones, muestre cuándo pierde protección y permita enviar mensajes locales incluso si se corta Internet. La prioridad es evitar una salida directa inesperada, aunque implique perder conectividad. El usuario controla si participa en la malla.

| Entrega | Disponible en este documento | Qué demuestra |
|---|---|---|
| Modelo ejecutable, §10 | Python 3.9+ sin dependencias | Decisiones de bloqueo, colas y reenvío A → B → C |
| Laboratorio, §11 | Script Bash para tres AVD Android 15 | Arranque de Android de referencia, inventario y capturas disponibles |
| Imagen del sistema, §12 | Receta de compilación de AOSP base y contrato de integración | Punto de partida para una ROM propia |
| Validación, §§13–15 | Casos, umbrales y condiciones de publicación | Evidencia que deberá producir cada versión |

Para empezar, guardar los dos bloques ejecutables con los nombres indicados. Ejecutar primero el modelo. El laboratorio funciona independientemente del modelo. El script de AVD no instala Unbound OS. La primera prueba del sistema propio requerirá implementar los módulos del §4 y compilarlos en una imagen Cuttlefish.

## 2. Cobertura y límites de seguridad

| Riesgo | Control previsto | Límite que se explica al usuario |
|---|---|---|
| Bloqueo de DNS, IP o servicios | Resolver dentro del túnel, varios puntos de salida y puentes Tor | Una red puede bloquearlos todos |
| Observación por el operador | VPN o Tor y TLS en destino | Permanecen tiempos, volumen, SIM y antena. El uso de un túnel puede detectarse |
| Operador de VPN o salida Tor malicioso | HTTPS estricto en navegador y clientes propios, mensajería E2EE | Una app de terceros que use HTTP puede exponer contenido al salir del túnel |
| Robo físico | Cifrado por archivos, PIN robusto, Keystore, arranque verificado cuando sea posible | Un teléfono abierto o con cargador desbloqueado tiene otras garantías |
| Repetición, spam o relés hostiles | Autenticación, límites, caducidad y deduplicación | Un relé puede descartar mensajes o inferir proximidad |
| Apagón | Malla local con almacenamiento y reenvío | Sin ruta exterior no hay Internet. Sin pares disponibles no hay entrega |

Quedan fuera del túnel las llamadas celulares, SMS, señalización del módem y los dispositivos que usan el hotspot. Deshabilitar tethering en el perfil protegido hasta auditarlo. No modificar telefonía de emergencia. No prometer anonimato al iniciar sesión en una cuenta identificable. No usar personas en riesgo para validar prototipos.

## 3. Estrategia de portabilidad

Mantener un manifiesto AOSP fijado por revisión, una serie pequeña de cambios de GrapheneOS y adaptaciones por placa. Registrar procedencia, licencia, pruebas y dependencias de cada parche. Portar primero permisos de red y controles de privacidad. Evaluar endurecimiento del asignador de memoria, SELinux y aislamiento por separado. Las extensiones de memoria, firmware y raíces de confianza no aparecen por recompilar Android.

| Canal | Condición de entrada | Condición de salida |
|---|---|---|
| Cuttlefish x86_64 | Linux con KVM, build userdebug | Pruebas repetibles de sistema y actualizaciones |
| GSI experimental ARM64 | Treble, ABI, VINTF, particiones y arranque compatibles | Solo laboratorio, verificar HAL y servicios por variante |
| ROM por dispositivo | Árbol de dispositivo, kernel, firmware, componentes autorizados y restauración probada | Publicar por código de producto y región exactos |
| Aplicación complementaria | Android de fábrica con VpnService | Protección por perfil con consentimiento, sin garantías de arranque de la ROM |

Para Xiaomi, Redmi, POCO, Motorola o Samsung, registrar modelo completo, región, operador, SoC, versión de firmware, parche del fabricante, método oficial de desbloqueo y aceptación de clave AVB propia. Un equipo liberado para otra SIM puede impedir instalar imágenes. No bloquear el cargador con una imagen propia sin soporte documentado y recuperación verificada para esa variante. Si no admite una raíz de confianza propia, excluirlo del canal de alta seguridad. Si no se puede desbloquear, usar la aplicación. Ningún modelo físico queda certificado en esta revisión.

La [GSI de Android](https://developer.android.com/topic/generic-system-image) sirve para comprobar compatibilidad. Una GSI no sustituye las imágenes de arranque, radio o proveedor. Consultar [VTS/GSI](https://source.android.com/docs/core/tests/vts/gsi), [AVB](https://source.android.com/docs/security/features/verifiedboot/avb), [GrapheneOS](https://grapheneos.org/faq) y sus [protecciones](https://grapheneos.org/features).

## 4. Componentes y fronteras de privilegio

Rutas propuestas dentro del árbol AOSP. Ninguna de ellas se presupone implementada.

| Ruta propuesta | Responsabilidad y pruebas mínimas |
|---|---|
| device/freedos/cf/ (products/) | Producto que hereda del destino virtual de la rama, paquetes, overlays y política SELinux |
| packages/apps/UnboundSettings/ | Asistente en español, estado por perfil, selector de modo, consentimiento y consumo |
| packages/apps/UnboundTunnel/ | Un VpnService por usuario activo, interfaz TUN, rutas y vigilancia del motor |
| external/freednet/ (net/) | Biblioteca Rust de política, selección de transporte y contadores. Pruebas unitarias y fuzzing de entradas |
| packages/apps/UnboundMesh/ | Servicio independiente de descubrimiento, colas, cifrado y transporte local |
| frameworks/base/ | Cambios mínimos para política previa al desbloqueo e integración en Ajustes. Mantener parches separados |
| system/sepolicy/ y política del producto | Dominios separados, denegación por defecto y pruebas de accesos indebidos |
| tests/freedos/ (tests/) | Instrumentación, aplicaciones sonda, emulador de enlaces, pruebas OTA y resultados |

Usar Soong y Android.bp por módulo. Mantener los motores fuera de system_server. Conectar interfaz y servicios por Binder/AIDL versionado. Validar UID, usuario y permiso de firma en operaciones administrativas. Solo el servicio VPN controla el descriptor TUN. No exponer un proxy local abierto ni una API que permita proteger sockets arbitrarios. Deshabilitar depuración, copias de claves y registros con identificadores en producción.

**Contrato mínimo propuesto**

| Operación | Entrada | Resultado |
|---|---|---|
| setMode | TOR o VPN, acción explícita del usuario | Nueva generación de política y estado BLOCKED |
| getStatus | Usuario deducido del llamante | Modo solicitado, estado real, causa y contadores agregados |
| sendLocal | Contacto autorizado, bytes, caducidad | ID aleatorio y estado en cola |
| allowRelay | Consentimiento, cuota y vencimiento | Política local revocable |
| revokePeer | Identidad local de contacto | Cancelación de sesiones y purga de pendientes asociados |

Cada transición incrementa un número de generación. Descartar eventos tardíos del túnel anterior. Los clientes de terceros solo acceden a mensajería mediante autorización expresa. Una app no obtiene acceso IP a través de la malla.

## 5. Política de red y experiencia de usuario

**Primera ejecución.** Arrancar bloqueado. Ofrecer Tor como opción preseleccionada según el objetivo original y VPN rápida como elección explícita. Mostrar qué cambia en privacidad, velocidad y llamadas. Si el transporte elegido no está configurado, mantener bloqueo y ofrecer importación local de configuración firmada. Nunca descargar credenciales por un canal abierto. Guardar en almacenamiento disponible durante Direct Boot solo la política mínima para denegar tráfico. Mantener secretos de usuario cifrados hasta desbloquear.

| Estado | Tráfico de aplicaciones | Transición |
|---|---|---|
| BLOCKED | Ninguno | Política cargada y red disponible |
| CONNECTING | Ninguno | Solo sockets del motor hacia destinos autorizados |
| VERIFYING | Solo sondas internas por túnel | Validar salida, DNS, rutas y familia IP |
| READY_TOR | TCP compatible y resolución interna | Fallo o cambio de red vuelve a BLOCKED |
| READY_VPN | IPv4 e IPv6 autorizados por túnel | Fallo o cambio de red vuelve a BLOCKED |
| LOCAL_ONLY | Sin Internet | Malla local únicamente con permiso |

Aplicar bloqueo antes de reemplazar rutas. Al morir el proceso, perder la red, cambiar de SIM, cambiar de perfil o reiniciar, mantener bloqueo aunque desaparezca la interfaz TUN. Reintentar con espera exponencial de 1 a 60 segundos y variación aleatoria. El cambio entre Tor y VPN siempre requiere consentimiento. Mostrar “Conectando”, “Protegido por Tor”, “Protegido por VPN”, “Solo malla” o “Bloqueado” según el estado verificado.

### 5.1 Ruta de paquetes

1. Usar [VpnService](https://developer.android.com/develop/connectivity/vpn) con BIND_VPN_SERVICE, preparación autorizada, servicio en primer plano y notificación persistente. Android permite una VPN activa por usuario o perfil. Integrar ambos motores en el mismo controlador. No apilar dos aplicaciones VPN.
2. Activar VPN permanente y bloqueo sin VPN por perfil. En la ROM imponer además una política temprana en el servicio de conectividad y netd, independiente del proceso de usuario. Auditar excepciones de sistema, comprobaciones de conectividad, sincronización horaria, DNS privado, portal cautivo y actualizaciones. No declarar protección global basándose solo en el icono VPN.
3. Instalar rutas 0.0.0.0/0 y ::/0 y DNS virtual dentro del túnel. Si no hay soporte IPv6, bloquear esa familia y comprobarlo externamente. No habilitar bypass ni listas de apps excluidas. Para el arranque usar un catálogo firmado con direcciones iniciales y claves públicas. Bloquear resolución exterior accidental.
4. Aplicar protect() exclusivamente a sockets de transporte del motor y ligarlos a la red subyacente seleccionada. Limitar por UID, destino y puerto. Permitir solo control de enlace indispensable como DHCP y descubrimiento de vecinos. Inventariar tráfico de operador por separado. Portal cautivo sin ruta segura queda bloqueado en la primera versión.
5. Mantener BLE separado de IP. Para Wi-Fi Direct, permitir únicamente el UID de malla hacia pares autenticados en la interfaz P2P, sin ruta predeterminada, NAT, proxy ni reenvío IP. Si el bloqueo VPN impide aislar esta excepción, desactivar Wi-Fi Direct y conservar BLE. Probar expresamente que una app normal no hereda esa salida.

### 5.2 Motor rápido

Usar una implementación mantenida de [WireGuard](https://www.wireguard.com/protocol/) con claves únicas por equipo y proveedor. Alta mediante token de un uso, revocación individual y rotación. El servidor conoce IP de origen y destinos de salida. Admitir proveedores independientes y configuración propia. No compartir una clave privada entre teléfonos. Dimensionar al menos dos salidas independientes para piloto, con DNS dentro del túnel y política de registros documentada. No se incluyen endpoints reales.

Optimizar midiendo latencia hasta destino, pérdida, coste de datos y energía. Probar MTU de 1280, 1360 y 1420 según enlace y encapsulación. Mantener la mayor que pase las pruebas sin fragmentación problemática. No fijar keepalive frecuente por defecto. Si UDP está bloqueado, informar y ofrecer Tor. No hay garantía de velocidad con redes congestionadas.

### 5.3 Motor Tor

Evaluar [Arti](https://gitlab.torproject.org/tpo/core/arti) y clientes mantenidos mediante una matriz de funciones por versión. Un adaptador TUN a flujos TCP debe reconstruir conexiones, asociar resolución remota y separar circuitos por perfil y aplicación cuando se identifique el UID de forma fiable. Si la atribución falla, no declarar aislamiento por aplicación. Resolver nombres a través del motor y rechazar UDP genérico, QUIC y STUN. El navegador puede volver a HTTPS sobre TCP. Las videollamadas pueden fallar.

Probar [puentes soportados](https://support.torproject.org/tor-vpn/circumvention/using-bridges/) por el motor elegido. Verificar dependencias de arranque de cada transporte antes de permitirlo. El tráfico del transporte externo puede necesitar protocolos distintos del tráfico interno. No autorizar excepciones globales. Priorizar Tor Browser para sesiones sensibles y probar su interacción con la VPN para evitar Tor sobre Tor accidental. La [beta de Tor VPN](https://support.torproject.org/tor-vpn/) advierte de posibles fugas. Excluirla del canal estable mientras persista esa advertencia.

Para clientes propios exigir HTTPS con validación de nombre y cadena, impedir tráfico en claro y rechazar certificados no válidos. Nunca instalar una CA para interceptar tráfico ajeno. La VPN protege hasta la salida y Tor hasta el nodo de salida. El cifrado de extremo a extremo de cada servicio sigue siendo necesario.

## 6. Malla local compatible en diseño con Neo Mambí Mesh

No se ha validado aquí el código ni el formato de Neo Mambí Mesh. Antes de declarar interoperabilidad, obtener su versión de protocolo, vectores de prueba, formato de identidad, descubrimiento y límites. Implementar un adaptador versionado. Si el otro cliente carece de cifrado compatible, rechazar el intercambio sin degradar seguridad.

**Secuencia de entrega**

1. El usuario habilita descubrimiento temporal. Anunciar por BLE un identificador efímero sin nombre, teléfono ni cuenta. Solicitar permisos de [Bluetooth](https://developer.android.com/develop/connectivity/bluetooth/bt-permissions) y [Wi-Fi cercano](https://developer.android.com/develop/connectivity/wifi/wifi-direct) según API. Respetar la revocación y el modo ahorro.
2. Dos contactos verifican identidad por QR o comparación de huella. Separar claves de identidad, sesiones y transporte. Proteger material local mediante claves de envoltura de Android Keystore. Avisar ante un cambio de identidad y exigir verificación nueva.
3. Evaluar una biblioteca mantenida con establecimiento autenticado de sesión y [Double Ratchet](https://signal.org/docs/specifications/doubleratchet/) para mensajes individuales. Probar claves omitidas, reordenamiento y recuperación tras cierre abrupto. No diseñar primitivas propias. La primera versión requiere emparejamiento previo. Los grupos quedan fuera del piloto.
4. A cifra para C antes de enviar a B. B almacena un sobre opaco, limita reenvíos y nunca recibe la clave de C. Enviar mensajes pequeños por BLE y negociar Wi-Fi Direct para adjuntos si el sistema lo permite. Reensamblar con límites antes de entregar. No asumir que Wi-Fi Direct forma una malla multisalto automáticamente.
5. C valida, deduplica, descifra y confirma con recibo autenticado. Diferenciar “en cola”, “aceptado por relé”, “entregado” y “caducado”. Borrar datos al caducar. Un recibo del relé no equivale a entrega final.

| Campo propuesto | Restricción inicial |
|---|---|
| version, id | Versión explícita e ID aleatorio de 128 bits |
| destino opaco | Token rotatorio conocido por el destinatario, sin identificador de cuenta |
| expires, max_hops | Hasta 24 horas y 4 enlaces, autenticados junto al contenido |
| hops_left | Decremento por enlace. Un relé hostil puede falsearlo, aplicar también límites locales |
| ciphertext | Hasta 16 KiB por mensaje, validar longitud antes de reservar memoria |
| cola | Hasta 32 MiB por perfil y 2 MiB por vecino. Priorizar mensajes propios y rechazar exceso |
| adjuntos | Piloto hasta 5 MiB con consentimiento, fragmentación y verificación de integridad |

Usar serialización canónica versionada y autenticar cabecera inmutable. No reutilizar nonces. Persistir estado criptográfico y cola de forma transaccional, con retención acotada de IDs vistos. Probar reloj incorrecto y reinicio. Evitar anuncios continuos. Detener retransmisión por defecto bajo 20 % de batería. El usuario puede borrar la cola y revocar el rol de relé. No compartir la conexión de datos de terceros. Los relés observan tiempos y tamaños aun con cifrado.

## 7. Distribución y mantenimiento

- Fijar versiones, hashes, licencias, SBOM y revisiones de firmware por producto. Verificar permisos de redistribución de blobs. Reaplicar cada parche tras actualizar AOSP y registrar conflictos.
- Separar claves de desarrollo, firma de APK, AVB, OTA y catálogo de transportes. Guardar claves de producción fuera del servidor de compilación, con revisión por dos personas y procedimiento de rotación ensayado.
- Generar builds user para distribución. SELinux enforcing, ADB desactivado, sin claves de prueba. Implementar [OTA A/B](https://source.android.com/docs/core/ota/ab) cuando esté soportado y recuperación específica en otros modelos. Verificar destino, versión, firma e integridad antes de activar. Probar corte de corriente y recuperación sin desactivar protección antirretroceso.
- Permitir actualización firmada sin conexión por archivo local, incluida distribución entre pares. Un relé nunca decide qué instalar. Mantener una ruta de recuperación cuando fallen VPN y catálogo.
- Publicar por dispositivo las versiones de sistema, kernel y proveedor. Suspender la etiqueta de alta seguridad si ya no hay parches críticos del fabricante. Nunca presentar la fecha del parche AOSP como cobertura total.

## 8. Parámetros de rendimiento del piloto

Metas propuestas, aún sin mediciones. Comparar con Android de fábrica en el mismo dispositivo, red y servidor controlado. Hacer 30 repeticiones por modo, alternar orden, informar mediana, p95, fallos y bytes de transporte. Medir reposo durante 8 horas en hardware real.

| Indicador | Criterio inicial |
|---|---|
| Fuga de datos de apps o DNS exterior | Cero en todas las transiciones ensayadas |
| Descarga VPN de 20 MiB | Mediana ≥ 75 % de la referencia en enlace estable |
| Reconexión VPN | p95 ≤ 10 s tras restablecer conectividad, con servidor disponible |
| Tor | Publicar tiempo de arranque, primera página y éxito por transporte sin prometer paridad con VPN |
| Malla de tres nodos | ≥ 95 de 100 mensajes con ambos contactos disponibles durante 60 s cada uno, sin duplicados visibles |
| Consumo extra en reposo | ≤ 5 puntos porcentuales de batería en 8 h para VPN y BLE en modo ahorro |

## 9. Requisitos de laboratorio

- **Mac Apple Silicon** para AVD ARM64, o Linux x86_64 para AVD x86_64. Instalar Android Studio, Command-line Tools, Platform Tools, Android Emulator y JDK compatible. Configurar ANDROID_HOME. Reservar espacio para tres AVD. La imagen API 35 es una referencia reproducible, no el límite de soporte.
- **Linux x86_64 con KVM** para el sistema completo. AOSP indica [400 GB libres y 64 GB de RAM](https://source.android.com/docs/setup/start/requirements). En ESXi comprobar que el invitado realmente dispone de /dev/kvm. Preferir hardware dedicado si falla la virtualización anidada.
- **Entorno aislado** con datos sintéticos, dos salidas VPN de laboratorio, DNS autoritativo y servidor HTTPS propios, servidor de observación y captura en el enlace exterior. No guardar tráfico personal. Mantener artefactos de prueba fuera de builds de producción.

## 10. Prueba ejecutable de política y malla

Versión mantenida en `tests/modelo/modelo.py` (`python3 -I tests/modelo/modelo.py`). Solo prueba reglas abstractas. Los bytes de ejemplo no tienen cifrado real. No abre sockets ni valida Android.

```python
import unittest

def route(mode, active, verified, proto):
    if not verified or mode != active:
        return "BLOCK"
    if mode == "TOR" and proto in ("TCP", "DNS"):
        return "TOR"
    if mode == "VPN" and proto in ("TCP", "DNS", "UDP"):
        return "VPN"
    return "BLOCK"

class Peer:
    def __init__(self, name, relay=False):
        self.name, self.relay = name, relay
        self.seen, self.queue, self.inbox = set(), [], []

    def receive(self, packet, now):
        mid, dst, exp, hops, body = packet
        if mid in self.seen or now >= exp or not 1 <= hops <= 4:
            return False
        if dst == self.name:
            self.inbox.append(body)
        elif self.relay and hops > 1:
            self.queue.append((mid, dst, exp, hops-1, body))
        else:
            return False
        self.seen.add(mid)
        return True

class Spec(unittest.TestCase):
    packet = ("m1", "C", 100, 2, b"fixture")

    def test_down(self):
        for m in ("TOR", "VPN"):
            for p in ("TCP", "UDP", "DNS"):
                self.assertEqual(route(m,m,False,p), "BLOCK")

    def test_downgrade(self):
        self.assertEqual(route("TOR","VPN",True,"TCP"), "BLOCK")

    def test_protocols(self):
        for p in ("TCP", "DNS", "UDP"):
            self.assertEqual(route("VPN","VPN",True,p), "VPN")
            self.assertEqual(route("TOR","TOR",True,p),
                             "BLOCK" if p == "UDP" else "TOR")

    def test_offline_relay(self):
        b, c = Peer("B",True), Peer("C")
        self.assertTrue(b.receive(self.packet,1))
        self.assertFalse(b.inbox)
        self.assertTrue(c.receive(b.queue[0],90))
        self.assertFalse(c.receive(b.queue[0],91))
        self.assertEqual(c.inbox,[b"fixture"])

    def test_consent(self):
        self.assertFalse(Peer("B").receive(self.packet,1))

    def test_expiry(self):
        self.assertFalse(Peer("C").receive(self.packet,100))

    def test_hops(self):
        self.assertFalse(Peer("B",True).receive(("x","C",100,1,b"x"),1))

if __name__ == "__main__":
    unittest.main(verbosity=2)
```

## 11. Laboratorio con tres emuladores

Versión mantenida en `tests/lab/avd.sh`, con instalación opcional de Unbound (`UNBOUND_INSTALL=1`), ver [LABORATORIO.md](LABORATORIO.md). El bloque siguiente es el original de la revisión 0.1. En macOS con la ruta habitual ejecutar primero `export ANDROID_HOME="$HOME/Library/Android/sdk"`. En Linux suele ser `export ANDROID_HOME="$HOME/Android/Sdk"`. Ejecutar `bash avd.sh` desde una carpeta de pruebas y revisar las licencias del SDK cuando se soliciten. Usar nombres reservados UnboundLab35_0 a 2 y puertos 5560–5565 libres. No reutilizar AVD con datos personales. El script descarga paquetes y conserva los discos entre ejecuciones. Para un ensayo limpio usar AVD nuevos.

```bash
#!/usr/bin/env bash
set -euo pipefail
: "${ANDROID_HOME:?Define ANDROID_HOME con la ruta del SDK}"
export PATH="$ANDROID_HOME/cmdline-tools/latest/bin:$ANDROID_HOME/platform-tools:$ANDROID_HOME/emulator:$PATH"
for tool in sdkmanager avdmanager emulator adb; do
  command -v "$tool" >/dev/null || { echo "Falta $tool" >&2; exit 1; }
done
case "$(uname -m)" in
  arm64|aarch64) abi=arm64-v8a ;;
  x86_64) abi=x86_64 ;;
  *) echo "Arquitectura sin validar"; exit 1 ;;
esac
pkg="system-images;android-35;google_apis;$abi"
sdkmanager "platform-tools" "emulator" "$pkg"
emulator -accel-check
adb start-server
out=$(mktemp -d "$PWD/avd-run.XXXXXX")
echo "Resultados en $out"
emulator -version > "$out/version.txt"
emulator -list-avds > "$out/avds.txt"
for i in 0 1 2; do
  name="UnboundLab35_$i"
  port=$((5560+2*i))
  serial="emulator-$port"
  if adb devices | grep -q "^$serial[[:space:]]"; then
    echo "Puerto ocupado por $serial"; exit 1
  fi
  if ! grep -Fxq "$name" "$out/avds.txt"; then
    avdmanager create avd -n "$name" -k "$pkg" <<< no
  fi
  emulator -avd "$name" -port "$port" -no-snapshot -tcpdump "$out/$name.pcap" >"$out/$name.log" 2>&1 &
  pid=$!
  echo "$pid" > "$out/$name.pid"
  ready=0
  for attempt in {1..150}; do
    kill -0 "$pid" 2>/dev/null || { tail "$out/$name.log"; exit 1; }
    boot=$(adb -s "$serial" shell getprop sys.boot_completed 2>/dev/null | tr -d '\r' || true)
    if [[ "$boot" == 1 ]]; then ready=1; break; fi
    sleep 2
  done
  [[ "$ready" == 1 ]] || { echo "Tiempo agotado en $name"; exit 1; }
  adb -s "$serial" shell getprop ro.build.fingerprint > "$out/$name.build"
  adb -s "$serial" shell pm list features > "$out/$name.features"
  adb -s "$serial" shell ip route > "$out/$name.routes"
  echo "$name listo en $serial"
done
```

**Resultado esperado.** Tres ventanas activas y tres líneas “listo”. La carpeta avd-run contiene inventarios, rutas, logs y capturas PCAP. Si falta un paquete, verificar su ID con `sdkmanager --list`. Si el SDK está instalado en otra ruta, ajustar PATH. Si hay un fallo parcial, cerrar solo las instancias de este ensayo. Con platform-tools en PATH, usar `adb -s emulator-5560 emu kill` y repetir para 5562 y 5564 tras confirmar identidad con `adb -s emulator-5560 emu avd name`. Cerrar antes de analizar las capturas.

**Topología del ensayo.** A = 5560, B = 5562, C = 5564. La red virtual por sí sola no impone los saltos. El adaptador de prueba de UnboundMesh deberá permitir únicamente A–B en la primera fase y B–C en la segunda, sin enlace A–C. Apagar A antes de conectar C. Verificar que B persiste la cola tras reiniciarse y C recibe una sola copia. Repetir sin consentimiento de B y esperar cero entregas. No implementar este adaptador en producción.

Consultar [redes del emulador](https://developer.android.com/studio/run/emulator-networking), [interconexión](https://developer.android.com/studio/run/emulator-networking-interconnect), [avdmanager](https://developer.android.com/tools/avdmanager) y [opciones de arranque](https://developer.android.com/studio/run/emulator-commandline). Para pruebas virtuales P2P usar una versión posterior a 36.5 y comprobar funciones de la imagen. El adaptador simulado permite probar colas aunque no haya radios virtuales compatibles. Validar alcance, interferencia, velocidad y consumo con tres teléfonos físicos.

## 12. Del Android de referencia al sistema integrado

En una máquina Linux preparada según [requisitos de AOSP](https://source.android.com/docs/setup/start/requirements), instalar Repo, dependencias de compilación y paquetes host de [Cuttlefish](https://source.android.com/docs/devices/cuttlefish/get-started). Verificar grupos y KVM. Desde un directorio vacío, usar Bash y detenerse ante cualquier fallo.

```bash
test -r /dev/kvm && test -w /dev/kvm || exit 1
repo init -u https://android.googlesource.com/platform/manifest -b android-latest-release
repo sync -c -j4
repo manifest -r -o ../aosp-revision.xml
source build/envsetup.sh
lunch aosp_cf_x86_64_only_phone-aosp_current-userdebug
m -j8
launch_cvd --daemon
adb devices -l
```

El destino procede de la [guía de compilación](https://source.android.com/docs/setup/build/building). Si la rama cambia, seleccionar un destino Cuttlefish publicado en dicha revisión. Guardar manifiesto, versión del host, huellas y sumas SHA-256. Usar `stop_cvd` al terminar. No mezclar imágenes y paquetes de host incompatibles. Para una prueba inicial sin compilar, descargar los dos artefactos del mismo build oficial según la guía de Cuttlefish.

**Secuencia de implementación**

1. Arrancar AOSP intacto y guardar referencia de red, consumo y arranque. Repetir desde el manifiesto fijado.
2. Implementar UnboundTunnel y la app sonda. Probar primero bloqueo sin motor, después WireGuard con salida controlada y finalmente Tor. Añadir UnboundSettings y política por usuario.
3. Crear producto derivado con PRODUCT_PACKAGES, overlays y SELinux. Incorporar bloqueo temprano, gestión del ciclo de usuario y pruebas de muerte de proceso. Registrar el nombre de destino real en el manifiesto de entrega.
4. Integrar UnboundMesh después de validar por separado sus vectores criptográficos y almacenamiento. Ensayar la excepción P2P con VPN bloqueada. Verificar compatibilidad cruzada con el cliente Neo Mambí antes de publicitarla.
5. Portar cambios de GrapheneOS uno por uno. Ejecutar batería de regresión y comparar con referencia después de cada cambio. Generar OTA de ensayo y comprobar recuperación.
6. Pasar al primer dispositivo ARM64 de laboratorio con imagen de fábrica recuperable. La ROM de Cuttlefish no se flashea en un teléfono.

## 13. Matriz de aceptación

La app sonda debe generar etiquetas aleatorias por ensayo en dominios de prueba controlados y solicitudes TCP, UDP, HTTPS y DNS. Correlacionar PCAP exterior, registros del servidor destino y DNS autoritativo. Una captura dentro de TUN muestra tráfico antes del cifrado. El criterio de fuga se aplica al enlace exterior, con excepciones mínimas de arranque documentadas. Usar una prueba de control sin protección únicamente en el laboratorio aislado para demostrar que la sonda sí detecta la salida directa. Si el control falla, marcar el ensayo inconcluso.

| ID | Estímulo | Resultado exigido |
|---|---|---|
| NET-01 | Arranque en frío, antes y después del PIN | Ninguna sonda sale directamente, incluso durante Direct Boot |
| NET-02 | Matar motor, revocar VPN y parar servicio durante descarga | Se detienen las sondas sin volver a salida directa |
| NET-03 | Alternar Wi-Fi y datos 30 veces, IPv4, doble pila y NAT64 | Cero fugas, sin reutilizar rutas anteriores |
| NET-04 | DNS A/AAAA, DNS privado, DoH, QUIC y WebRTC | Nada sale fuera del túnel. En Tor bloquear UDP de apps |
| NET-05 | Bloquear endpoint VPN o puentes Tor | Aviso de fallo, sin cambio silencioso de modo |
| NET-06 | Usuario secundario, perfil de trabajo, app ligada a interfaz física | Ningún perfil protegido elude su política |
| NET-07 | Portal cautivo, hotspot, reloj incorrecto y catálogo vencido | Bloqueo explícito o ruta local documentada, jamás aceptar certificados inválidos |
| NET-08 | Cambio de modo mientras llega confirmación tardía | Solo la generación vigente puede activar READY |
| MESH-01 | A y C nunca coinciden, B reinicia | Entrega diferida única con recibo autenticado |
| MESH-02 | Cambiar un byte, repetir, caducar, agotar saltos | Descartar sin mostrar ni reenviar datos inválidos detectables |
| MESH-03 | Cola llena, batería baja, Doze y permisos revocados | Límites respetados, aviso y reanudación controlada |
| MESH-04 | Wi-Fi Direct activo, VPN caída, app ajena intenta salir | Solo comunicación autorizada con el par, sin Internet |
| MESH-05 | Cambiar clave de C y enviar sobre antiguo | Advertencia y nueva verificación, sin revelar contenido a otra identidad |
| OTA-01 | Firma errónea, producto distinto o versión anterior | Rechazo antes de activar |
| OTA-02 | Interrumpir actualización y simular fallo de inicio | Recuperar versión válida sin perder política ni datos |
| HW-01 | Cámara, audio, sensores, SIM, SMS, VoLTE, datos, GPS, USB y biometría | Inventario por variante, sin regresiones críticas |
| HW-02 | Verificar AVB, cifrado, SELinux y firmware | Evidencia de garantías reales del canal |

Validar llamadas de emergencia exclusivamente mediante laboratorio autorizado del operador. Ejecutar [CTS](https://source.android.com/docs/compatibility/cts) y VTS en objetivos pertinentes, documentar incompatibilidades y bloquear regresiones de seguridad. Un resultado de emulador nunca sustituye HW-01 o HW-02.

## 14. Evidencia por versión y publicación

Cada corrida genera un registro con ID de caso, fecha UTC, commit, producto, huella, API, compilación del emulador, perfil, red, modo solicitado y real, repeticiones, resultado, mediciones, hash de evidencias y responsable. Estados permitidos PASS, FAIL, BLOCKED y NOT_RUN. No contar omitidos como éxitos. Limitar acceso y borrar capturas tras el análisis según el periodo acordado.

**Puertas de publicación**

- G0. Modelo y herramientas reproducibles. Comprobar el laboratorio en dos hosts antes de etiquetarlo validado.
- G1. Cuttlefish integrado, todos los NET aplicables en verde, controles negativos funcionales y sin salidas desconocidas.
- G2. Tres dispositivos físicos con BLE y Wi-Fi Direct, pruebas de coexistencia, autonomía y vectores de interoperabilidad.
- G3. Por cada SKU, restauración de fábrica ensayada, OTA firmada, evaluación de vulnerabilidades, revisión criptográfica independiente y cero defectos críticos abiertos.
- G4. Piloto voluntario con consentimiento informado, soporte en español, informe de límites, mecanismo de suspensión y actualización de emergencia. Revisar obligaciones de distribución y exportación antes del envío.

El paquete de cada SKU debe incluir imágenes firmadas, sumas verificables, matriz de firmware, guía específica de copia de seguridad, instalación y recuperación, fecha de fin de soporte y limitaciones conocidas. No publicar comandos universales de flasheo ni reutilizar particiones de un modelo parecido.

## 15. Estado de verificación de la revisión 0.1

El estado vigente está en [ESTADO.md](ESTADO.md).

| Elemento | Resultado |
|---|---|
| modelo.py | 7 pruebas locales superadas sobre reglas abstractas |
| avd.sh | Sintaxis Bash validada y comprobación de prerrequisitos ensayada |
| AVD y Cuttlefish | BLOCKED en el entorno de redacción, sin SDK Android, emulador ni KVM y con 19 GB libres |
| Túneles reales, cifrado E2EE, Wi-Fi Direct, BLE y rendimiento | NOT_RUN |
| Compilaciones Unbound OS, actualizaciones y dispositivos certificados | Ninguna |

El siguiente resultado verificable del proyecto será una imagen Cuttlefish con una sonda de red y bloqueo efectivo aun cuando el motor VPN esté detenido. No distribuir a usuarios expuestos hasta obtener evidencia externa de esa propiedad.
