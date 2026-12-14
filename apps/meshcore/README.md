# meshcore — núcleo de UnboundMesh

Biblioteca Java 17 pura (sin Android) con el protocolo de malla de Unbound OS
(§6 de la especificación): capa de compatibilidad con **Neo Mambí Mesh Chat
(wire v2)** y una extensión propia de **entrega diferida A → B → C** con cola
persistente, consentimiento de relé y recibos autenticados. La app Android
(servicio enlazado `IUnboundMesh`) solo aporta los transportes (BLE GATT, TCP de
laboratorio), la batería y el almacenamiento por perfil.

## Licencia

GPL-3.0-or-later. Partes de la lógica se han portado de la biblioteca de
referencia en Kotlin *freedom-mesh* (GPL-3.0-or-later, Neo Mambi, LLC), por lo que
este módulo hereda esa licencia. Texto completo: <https://www.gnu.org/licenses/gpl-3.0.html>.
Créditos y licencias de terceros en [`NOTICE`](NOTICE). Cada archivo lleva
`SPDX-License-Identifier: GPL-3.0-or-later`.

## Arquitectura

```
          app Android (servicio IUnboundMesh, BLE/TCP, batería, perfil)
                 │ Transport/Link            │ API Java
                 ▼                           ▼
   ┌──────────────────────────── MeshNode ───────────────────────────┐
   │ compat Neo Mambí: ANNOUNCE/LEAVE, MESSAGE, Noise XX en vivo,     │
   │   fragmentos, dedup LRU, ventana temporal, relé por inundación   │
   │ extensión 0x30: OFFER/REQUEST/ENVELOPE/HOP_ACK, cola, recibos    │
   │ política: consentimiento, cuotas, batería, caducidad, MESH-05    │
   └──────┬──────────────┬───────────────┬──────────────┬────────────┘
     neomambi/       envelope/         noise/        store/
   (cable v2, QR,   (sobre, Noise_X,  (XX y X sobre   (PersistentStore,
    Noise sessions)  tokens, tramas)   BouncyCastle)   FileStore atómico)
```

| Paquete | Contenido |
| --- | --- |
| `util` | `ByteReader`/`ByteWriter` con límites, `Hex`, `Bytes`, `Clock` inyectable |
| `crypto` | Fachada sobre la API ligera de BouncyCastle 1.87: X25519, Ed25519, ChaCha20-Poly1305, SHA-256, HMAC, HKDF. `RandomSource` inyectable (`SecureRandom` en producción) |
| `noise` | `HandshakeState`/`CipherState` genéricos para `Noise_XX_25519_ChaChaPoly_SHA256` y `Noise_X_25519_ChaChaPoly_SHA256` (sin patrones propios) |
| `neomambi` | `PacketCodec` (v1 aceptado, v2 emitido), `Packet`, `PacketSigning`, `PayloadCompression`, `Tlv`, `Announcement`, `Fragmenter`/`FragmentReassembler`, `PacketDeduplicator`, `RelayRule`, `PeerId`, `ContactUrl`, `NoiseSession`(`Manager`), cargas internas (`NoisePayload`, `PrivateMessage`, `FilePacket`) |
| `envelope` | `Envelope` (0x30), `EnvelopeCrypto` (Noise_X + relleno), `DestinationTokens`, `LinkFrame` |
| `store` | `PersistentStore`, `FileStore` (temporal + fsync + rename atómico), `MemoryStore` |
| `transport` | `Link`, `Transport`, `TransportListener`, `LengthPrefixedFraming` (TCP), `InMemoryNetwork` (pruebas) |
| raíz | `MeshNode`, `MeshConfig`, `MeshListener`, `MessageState`, `Contact`, `Identity`, `MeshException` |
| raíz (JNI) | `MeshNodeApi` (la API pública de `MeshNode` como interfaz) y `NativeMeshNode`, la misma API implementada en Rust ([`rust/mesh`](../../rust/mesh)) |

## API para la app Android

```java
MeshNode node = new MeshNode(new MeshConfig(), new FileStore(dirDelPerfil), Clock.SYSTEM, RandomSource.secure());
transport.start(node);                 // MeshNode implementa TransportListener
node.addListener(listener);            // onMessage, onMessageState, onIdentityChanged, onPublicMessage
```

| Método | Contrato AIDL (`IUnboundMesh`) |
| --- | --- |
| `String sendLocal(contactId, body, ttlMillis)` — lanza `MeshException` (`UNKNOWN_CONTACT`, `IDENTITY_CHANGED`, `INVALID_ARGUMENT`, `QUEUE_FULL`, `STORAGE`) | `sendLocal` |
| `int getMessageState(id)` → `MessageState.*` | `getMessageState` |
| `allowRelay(enabled, quotaBytes, expiresAtMillis)` | `allowRelay` |
| `boolean revokePeer(contactId)` | `revokePeer` |
| `setDiscoveryEnabled(enabled, untilMillis)` | `setDiscoveryEnabled` |
| `String getIdentityUrl()`, `String fingerprint()` | `getIdentityUrl`, `getFingerprint` |
| `int addContact(url)`, `int addContactAsNew(url)` → `ADD_*` | `addContact`, `addContactAsNew` |
| `boolean confirmIdentityChange(contactId)` | `confirmIdentityChange` |
| `String listContactsJson()`, `List<Contact> listContacts()` | `listContactsJson` |
| `String queueStatsJson()`, `QueueStats queueStats()` | `getQueueStatsJson` |
| `purgeQueue()` | `purgeQueue` |
| `setBatteryLevel(percent, charging)` | (lo alimenta el servicio con `BatteryManager`) |
| `tick()` cada 1–5 s, `shutdown()` | (internos del servicio) |

Todas las operaciones son seguras entre hilos; las tramas y los avisos salen
después de soltar el bloqueo interno. El AIDL está en
`apps/common/src/main/aidl/com/neomambi/unbound/common/IUnboundMesh.aidl`
(+ `IUnboundMeshListener.aidl`), versión 1, protegido por
`com.neomambi.unbound.permission.CONTROL` y enlazado con `Unbound.ACTION_BIND_MESH`.

## Entrega diferida (extensión 0x30)

Detalle en [`EXTENSION.md`](EXTENSION.md). Resumen:

1. `sendLocal` cifra para la clave estática **fijada por QR** del destinatario
   (`Noise_X`), lo persiste en la cola y pasa a `QUEUED`.
2. Al aparecer un enlace se ofrecen los sobres (`OFFER`: id, destino opaco,
   tamaño, caducidad, saltos). El vecino pide (`REQUEST`) lo que quiere, recibe
   (`ENVELOPE`) y responde `HOP_ACK`. Con `ACCEPTED` el mensaje propio pasa a
   `RELAY_ACCEPTED`, **que no es entrega final**.
3. Un relé con consentimiento guarda el sobre (persistente; sobrevive a
   reinicios) con `hops_left − 1` y lo ofrece a otros enlaces, nunca al de llegada.
4. El destinatario reconoce el destino rotatorio, descifra, comprueba que la
   clave del remitente es la fijada, marca el ID como visto **antes** de entregar
   (una sola copia) y responde con un recibo, que es otro sobre cifrado para el
   remitente. Al recibirlo: `DELIVERED`.
5. `EXPIRED` al caducar (≤ 24 h); `REJECTED` si se cancela (revocación, cambio
   de identidad, purga).

Si ambos están presentes y emparejados, el texto también se envía en vivo por
Noise XX (`PRIVATE_MESSAGE`, compatible con Neo Mambí) con el mismo ID; el
receptor deduplica por ID y emite tanto el `DELIVERED` de Neo Mambí como un
recibo diferido.

## Política

| Regla | Valor por defecto |
| --- | --- |
| Cola por perfil (propios + ajenos) | 32 MiB; lo propio puede desplazar sobres ajenos (los que caducan antes), nunca al revés; el resto se rechaza |
| Sobres ajenos por vecino | 2 MiB |
| Relé | solo con `allowRelay(true, cuota, vence)`; revocable (borra lo retenido); bajar la cuota descarta lo que sobra |
| Batería | sin relé por debajo del 20 % salvo cargando o `relayOnLowBattery` |
| Caducidad | `0 < ttl ≤ 24 h`; caducidad ajena aceptada hasta `ahora + 24 h + 10 min` (desfase de reloj) |
| Saltos | `1 ≤ hops_left ≤ max_hops ≤ 4`; un relé solo guarda si `hops_left > 1` |
| IDs vistos | agrupados por hora de caducidad, se borran cuando caduca la hora; tope 65 536 |
| Estado de mensajes propios | se olvida 24 h después de caducar |
| Revocación | `revokePeer` cierra la sesión Noise, purga pendientes (→ `REJECTED`) y borra el contacto |
| Cambio de clave (MESH-05) | `addContact` con una tarjeta cuyas claves no coinciden con las fijadas (una clave igual y otra distinta, o mismo apodo) → `ADD_KEY_CHANGED`, `onIdentityChanged`, pendientes → `REJECTED` (no se recifran), envíos bloqueados hasta `confirmIdentityChange` |

## Compatibilidad con Neo Mambí (freedom-mesh 0.1.0)

| Función | Estado | Verificación |
| --- | --- | --- |
| Codificación/decodificación v2 (v1 aceptado), flags, límites por tipo, TTL ≤ 15 | Interopera | vectores Kotlin: decodificar + re-codificar byte a byte (11 paquetes, 3 handshakes, 31 tramas reales) |
| Firma Ed25519 (`neomambi/pkt-sig/v1\0`), packetId | Interopera | preimagen y firma idénticas; verificación cruzada |
| Compresión DEFLATE sin envoltura + u16 tamaño, razón ≤ 1032 | Interopera | vector Kotlin idéntico; bombas rechazadas |
| TLV-8 con división > 255 | Interopera | vector Kotlin |
| ANNOUNCE/LEAVE firmados, capacidad «público firmado» | Interopera | tramas Kotlin aceptadas por un `MeshNode` Java |
| MESSAGE público y reenvío por inundación | Interopera (reenvío solo con consentimiento) | el reenvío Java es idéntico al reenvío Kotlin |
| Fragmentación 512/150 y reensamblado | Interopera | fragmentos idénticos con el mismo fragmentID; reensamblado de los 13 fragmentos Kotlin |
| PeerID, huella, URL `neomambi://contact` | Interopera, con comprobaciones cruzadas extra (`p`, `f` frente a `np`) | URL idéntica, incluido el «percent-encoding» peculiar de Kotlin |
| Noise XX (handshake y transporte), PRIVATE_MESSAGE, DELIVERED, READ_RECEIPT | Interopera | handshake completado contra los mensajes Kotlin en ambos papeles; cifrados idénticos |
| Handshake Noise de desconocidos | **Diferencia**: Unbound solo acepta handshakes de contactos verificados por QR | — |
| REQUEST_SYNC, FILE_TRANSFER, store-and-forward de freedom-mesh | No implementado (los paquetes se decodifican y se reenvían, pero no se procesan) | decodificación cubierta por vectores |
| Sobres 0x30 (entrega diferida) | **No interopera**: los nodos Neo Mambí descartan el tipo desconocido y no lo reenvían | `PacketCodec.decode(…, false)` rechaza 0x30 |

## Implementación en Rust (`NativeMeshNode`)

`NativeMeshNode` implementa `MeshNodeApi` con `libunbound_mesh`, el port uno a uno
de este módulo a Rust ([`rust/mesh`](../../rust/mesh/README.md)). Con el mismo
reloj y el mismo azar produce las mismas tramas, los mismos ficheros del
`FileStore`, los mismos eventos y las mismas excepciones que `MeshNode`. Las
pruebas diferenciales de abajo lo comprueban. El almacén, el reloj, el azar, los
enlaces y los oyentes siguen siendo objetos Java. Si el almacén es un
`FileStore`, Rust abre el mismo directorio.

Diferencias deliberadas con `MeshNode`:

- La configuración se copia al construir.
- `Link.id()` se lee una vez, al subir el enlace.
- Hay que llamar a `close()` para liberar el nodo nativo.

El jar lleva en `META-INF/proguard/meshcore-native.pro` las reglas de R8 para
los métodos que Rust llama por nombre. Todavía no se usa en `apps/mesh`.

- La biblioteca se carga con `System.load(<ruta>)` si la propiedad
  `unbound.mesh.native` indica la ruta, o con `System.loadLibrary("unbound_mesh")`
  si no.
- Gradle compila la versión de la JVM anfitriona (`cargo build --release -p
  unbound-mesh --features jni,bench`) antes de las pruebas y pasa la ruta en
  esa propiedad. `-PskipMeshNative` lo omite, y entonces las variantes RUST
  quedan sin ejecutar.
- Las tres ABI de Android se compilan con `bash rust/scripts/build-android.sh`.

## Qué está verificado

`./gradlew :meshcore:test` (desde `apps/`): 77 pruebas JUnit 4, todas en verde.
Además está `MeshBenchmark`, que solo se ejecuta con `-PmeshBench`. Las pruebas
de escenario se ejecutan con las dos implementaciones (`MeshNode` y
`NativeMeshNode`) y comparan sus transcripciones: cada trama entregada, cada
enlace y cada evento, en orden.

- **Noise oficial** (`NoiseVectorsTest`, 4): vectores de cacophony y snow para XX
  y X con efímeras fijas, hash de handshake y mensajes de transporte.
- **Vectores Neo Mambí** (`NeoMambiVectorsTest`, 9): ver [`VECTORS.md`](VECTORS.md).
- **Reglas de cable** (`WireRulesTest`, 9): truncados, TTL > 15, tipos
  desconocidos, longitudes enormes sin reservar memoria, bombas de compresión,
  ventana −120/+30 s, LRU 2048, regla de relé, límites de reensamblado, QR falsos.
- **Sobres** (`EnvelopeTest`, 8): cualquier byte alterado de cabecera o cifrado
  se detecta, `hops_left` mutable fuera del AD, otro destinatario no abre,
  longitud validada antes de reservar, relleno, destinos rotatorios.
- **Almacén** (`FileStoreTest`, 3): reemplazo atómico, temporales huérfanos.
- **Escenarios** (`MeshScenarioTest`, 14 × 2; `NodeInteropTest`, 3 × 2):
  MESH-01 (A y C nunca coinciden, B reinicia dos veces desde disco, recibo
  autenticado, `RELAY_ACCEPTED` ≠ entrega), sin consentimiento → 0 entregas,
  caducidad, agotamiento de saltos, duplicados por dos caminos y por la red,
  byte alterado (MESH-02), límites de cola y prioridad propia, batería baja
  (MESH-03), cambio de clave (MESH-05), revocación, entrega en vivo por Noise
  con y sin extensión, persistencia de identidad/contactos/estados, y 8000
  tramas manipuladas (Kotlin y 0x30) sin ninguna excepción inesperada.
- **Simulación §8** (`ThreeNodeSimulationTest`): A–B solo en fase 1, A apagado,
  B–C solo en fase 2, 5 % de pérdida y 5 % de duplicación de tramas, tres
  semillas (una con reinicio de B): 100/100 entregados una sola vez en cada una.
  Se ejecuta con Java y con Rust (× 2), con las mismas cifras de tramas perdidas.
- **Java ↔ Rust**:
  - `MixedImplementationTest` (4): A Java → B Rust (relé) → C Java y al revés,
    un relé que cambia de implementación al reiniciar, y Noise XX en vivo entre
    las dos. Todo byte a byte igual que la red solo Java.
  - `StoreMigrationTest` (3): un almacén escrito por una implementación se
    abre con la otra, y las mismas operaciones escriben ficheros idénticos.
  - `RandomizedDifferentialTest` (1): secuencias de la API al azar con semilla
    sobre redes Java, Rust y mixtas, con resultados, excepciones y eventos
    idénticos.

## Limitaciones y riesgos

- **Relojes**: los paquetes Neo Mambí exigen relojes a ±2 min (regla de origen).
  Las tramas 0x30 se eximen de la ventana, pero la caducidad usa el reloj de cada
  nodo: un remitente adelantado acorta la vida útil para los demás.
- **PeerID estable**: el formato Neo Mambí usa PeerID = SHA-256(clave Noise)[0..8]
  en ANNOUNCE y Noise; con el descubrimiento activo el equipo es rastreable.
  Por eso el descubrimiento es temporal y desactivado por defecto. Las tramas
  0x30 usan un identificador aleatorio por enlace.
- **Destino por hora**: dentro de la misma hora, los sobres de un mismo par
  comparten destino opaco; un observador puede agruparlos (no identificarlos).
- **Relés no verifican el contenido**: un relé no puede detectar un cifrado
  alterado (solo el destinatario). Un atacante que copie el ID de un sobre real
  puede ocupar ese ID en relés (denegación de servicio); el destinatario no
  marca como visto lo que no descifra, así que la copia auténtica sigue
  entregándose por otros caminos.
- **Sin confidencialidad hacia adelante** en los sobres: Noise_X usa la clave
  estática del destinatario; si esa clave se compromete, los sobres capturados
  se pueden descifrar. La sesión en vivo (XX) sí la tiene.
- La re-codificación byte a byte de paquetes **comprimidos** depende de la
  versión de zlib; decodificar siempre funciona, pero en Android los bytes
  re-comprimidos de un reenvío podrían diferir (igual que en freedom-mesh).
- No hay control de congestión ni equidad entre vecinos más allá de las cuotas.
- La batería, Doze y los permisos revocados (resto de MESH-03) y MESH-04 son
  responsabilidad del servicio Android.
