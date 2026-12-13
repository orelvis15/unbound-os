# Estado de verificación (sustituye al §15)

**Fecha:** 13 de diciembre de 2026 · **Revisión de la especificación:** 0.2

Regla de lectura: **verificado** significa ejecutado con el resultado indicado y evidencia
guardada. Lo que solo compila, o se comprobó por inspección, figura como tal. Nada de esto valida
el uso con personas expuestas.

## 1. Pruebas automáticas (host)

| Conjunto | Resultado | Comando |
|---|---|---|
| Modelo de referencia (§10) | 7/7 | `python3 -I tests/modelo/modelo.py` |
| Máquina de estados, espera, paquetes firmados (Java) | 22/22 | `cd apps && ./gradlew :tunnel:testDebugUnitTest` |
| Núcleo de malla: vectores Noise oficiales, interoperabilidad con freedom-mesh (bytes idénticos), escenarios MESH | 51/51 | `cd apps && ./gradlew :meshcore:test` |
| Motor Rust (política, configuración, WireGuard de extremo a extremo en proceso, Tor simulado) | 93/93 (2 ignoradas: requieren red) | `cd net && cargo test --workspace` |
| `cargo clippy --workspace --all-targets -- -D warnings` | sin avisos | |
| Fuzzing del clasificador de paquetes | 60 s, 10,5 M entradas, sin fallos | `cargo +nightly fuzz run classify` |
| Tor real desde el host (`tor_live`) | arranque 30 s; todos los sockets por `protect()`; con `protect=false` no arranca | `cargo test -- --ignored tor_live` |
| Detector de fugas | 8/8 | `python3 -I tests/lab/test_leakcheck.py` |

## 2. Emulador (Android 15, `google_apis` arm64, Android Emulator 37.2, Mac Apple Silicon)

Canal "aplicación complementaria" (§3): apps debug sobre Android de fábrica, túnel como
propietario del dispositivo y VPN permanente con bloqueo, igual que la ROM la impondrá.

| Caso | Resultado | Evidencia |
|---|---|---|
| Control negativo sin Unbound (§13) | **FAIL esperado**: 10 fugas (etiqueta en DNS a 8.8.8.8, TCP directo) | `out/sessions/CONTROL-sinwifi-*` |
| Validez de la captura | Con Wi-Fi activo la captura **no** ve el tráfico Wi-Fi (netsim/virtio-wifi): PASS falso. Corregido: sesiones sin Wi-Fi y comprobación de redes. Ver LABORATORIO §3 | `out/sessions/CONTROL-wifi-*` |
| Bloqueo desde el arranque: `tun0` 10.111.0.2 y `fd75:6e62:6f75::2`, `always_on_vpn_lockdown=1`, `no_config_vpn` | verificado tras reinicio | `out/sessions/PROTEGIDO-*` |
| NET-01 en modo bloqueo (arranque en frío + reinicio dentro de la captura) | **PASS**, 0 fugas | ídem, 9.089 paquetes |
| Tor (Arti) en el emulador: `READY_TOR` verificado y sonda por Tor | **PASS**, 0 fugas | ídem |
| VPN WireGuard contra servidor de laboratorio (Docker): paquete firmado importado, `CONNECTING → VERIFYING → READY_VPN`, sonda | **PASS**, 0 fugas; 356 paquetes solo a `10.0.2.2:51820/udp`; 13 ICMP «puerto inalcanzable» del núcleo sobre ese flujo, clasificados aparte | `out/sessions/VPN-*` |
| MESH-01 A → B → C (simulador de enlaces, nunca A–C) | **PASS**: `RELAY_ACCEPTED` en A, B conserva el sobre tras reiniciar, C recibe una sola vez, `DELIVERED` en A por el recibo vía B, 0 tramas A–C | `out/mesh/<fecha>/` |
| UnboundMesh de distribución sin `INTERNET` | verificado (`aapt2 dump permissions`) | |

Las evidencias (`tests/lab/out/`) no se suben al repositorio: contienen capturas.

### Excepciones del sistema observadas fuera del túnel (§2, auditar)

En todas las capturas protegidas aparecen consultas y conexiones del propio Android, no de apps:
validación de red de NetworkStack (`connectivitycheck.gstatic.com`, `www.google.com`), DNS
privado oportunista del emulador (`10.0.2.3:853`, `*-dnsotls-ds.metric.gstatic.com`) y NTP
(`time.android.com`). No llevan datos de usuario, pero identifican el sistema ante la red.
En la ROM, GrapheneOS sustituye estos servidores por los suyos. **Pendiente:** decidir para Unbound
OS validación de red propia o desactivada, DNS privado desactivado y hora sin NTP en claro.

## 3. No verificado todavía

| Área | Situación |
|---|---|
| Compilación de la ROM (`m`), Cuttlefish, imagen del emulador | **No ejecutada.** Requiere host Linux x86_64 (COMPILACION.md). El parche de `Vpn.java` aplica limpio sobre GrapheneOS 17-qpr2 (`git apply --check`); `Android.bp`/makefiles no se han pasado por Soong. |
| SELinux propio (`products/sepolicy`) | Escrito, desactivado por defecto, sin validar. |
| OTA, firma de distribución, claves propias | Sin hacer (§7). |
| NET-02 a NET-08 por separado (muerte del proceso, cambio de red, cambio de modo sin hueco, generaciones en dispositivo) | Cubiertos por pruebas unitarias y del motor; falta ejecutarlos como ensayos capturados en el emulador. |
| Transportes conectables (obfs4, snowflake) | **No implementados.** Con red censurada que bloquee Tor directo, el modo Tor se queda en bloqueo (falla cerrado, pero sin servicio). Prioridad alta para Cuba. |
| BLE real entre teléfonos e interoperabilidad con la app Neo Mambí Mesh Chat | Protocolo verificado byte a byte contra freedom-mesh; sin probar por radio. |
| Doze, permisos de dispositivos cercanos en la ROM (MESH-03), MESH-04 | Pendiente en dispositivo. |
| Perfiles de trabajo y usuarios secundarios | Diseñado (una instancia por usuario), sin ensayo. |
| Tamaño | `libunboundnet.so` ≈ 10 MB por ABI; UnboundMesh ≈ 8 MB (BouncyCastle sin reducir). |

## 4. Riesgos abiertos conocidos

- Sobres de malla (Noise_X) sin confidencialidad hacia adelante; destino opaco agrupable dentro
  de la misma hora; un relé no puede validar el cifrado (`apps/meshcore/EXTENSION.md`).
- Con el descubrimiento activo, el PeerID de Neo Mambí es estable (por eso es temporal y viene
  apagado). Neo Mambí exige relojes con ±2 min de diferencia.
- El anuncio BLE delata que hay un teléfono con la malla (inevitable para ser alcanzable).
- `rustls` con `ring`, sin intercambio de claves poscuántico.
