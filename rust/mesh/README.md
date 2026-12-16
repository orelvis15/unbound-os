<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# unbound-mesh — protocolo de malla en Rust

Port uno a uno de [`apps/meshcore`](../../apps/meshcore) (Java 17) a Rust:
compatibilidad con **Neo Mambí wire v2** (paquetes, firma, compresión, TLV,
fragmentos, deduplicación, relé, sesiones Noise XX), la extensión **0x30 de
entrega diferida** (sobres Noise_X, destinos opacos, cola persistente,
consentimiento de relé, recibos autenticados), el almacén `FileStore` y
`MeshNode` con la misma API, los mismos errores y los mismos eventos.

Rige la regla del oráculo de [`docs/RUST-NATIVO.md`](../../docs/RUST-NATIVO.md):
la versión Java es la referencia y esta no la sustituye hasta igualarla. Por eso
el objetivo no es «compatible», sino **idéntico**. Con el mismo reloj y el mismo
azar, los dos producen los mismos bytes en el cable, los mismos ficheros en disco,
los mismos eventos en el mismo orden y las mismas excepciones. Todavía no está
conectado a `apps/mesh`.

## Licencia

GPL-3.0-or-later, igual que meshcore, del que hereda la procedencia
(freedom-mesh, ver [`apps/meshcore/NOTICE`](../../apps/meshcore/NOTICE)). Cada
fuente lleva `SPDX-License-Identifier: GPL-3.0-or-later`. Dependencias, todas
compatibles con la GPL-3.0:

| Crate | Licencia | Uso |
| --- | --- | --- |
| x25519-dalek 3, ed25519-dalek 3, curve25519-dalek 5, subtle | BSD-3-Clause | X25519, Ed25519 |
| chacha20poly1305 0.11 (chacha20, poly1305, aead, cipher…), sha2 0.11, hmac 0.13, hkdf 0.13, digest | Apache-2.0 OR MIT | AEAD, SHA-256, HMAC, HKDF |
| zeroize, getrandom 0.4, hashlink 0.12, flate2 1, libz-sys, thiserror, cfg-if, libc, crc32fast, hybrid-array, typenum, ctutils, cmov | Apache-2.0 OR MIT | borrado de secretos, azar del sistema, mapas con orden de inserción, DEFLATE |
| foldhash (vía hashlink) | Zlib | hash de los mapas |
| jni 0.22 (jni-sys, combine, bytes, simd_cesu8, simdutf8…), solo con `jni` | Apache-2.0 OR MIT, MIT | frontera JNI |
| zlib del sistema (`libz.so` en Android, `/usr/lib/libz` en macOS) | Zlib | DEFLATE, la misma que usa `java.util.zip` |
| serde_json, tempfile (solo pruebas) | Apache-2.0 OR MIT | lectura de vectores, directorios temporales |

`cargo tree -p unbound-mesh --features jni -e normal --format '{p} {l}'` da la
lista completa.

## Módulos

| meshcore (Java) | unbound-mesh (Rust) |
| --- | --- |
| `util` (`ByteReader`/`ByteWriter`, `Hex`, `Bytes`, `Clock`) | `util::{bytes, hex, clock}` y `util::java` (semántica de la biblioteca de Java, ver abajo) |
| `crypto` (`Crypto`, `X25519KeyPair`, `RandomSource`) | `crypto` |
| `noise` (`HandshakeState`, `SymmetricState`, `CipherState`, patrones XX y X) | `noise` (máquina de estados portada, no `snow`: así se inyectan las efímeras igual que en Java) |
| `neomambi` (códec, firma, compresión, TLV, fragmentos, dedup, relé, `NoiseSession`(`Manager`), URL de contacto) | `neomambi::{codec, packet, payloads, fragment, session, contact_url, constants}` |
| `envelope` (`Envelope`, `EnvelopeCrypto`, `DestinationTokens`, `LinkFrame`) | `envelope` |
| `store` (`PersistentStore`, `FileStore`, `MemoryStore`) | `store` |
| `transport` (`Link`, `Transport`, `TransportListener`, `LengthPrefixedFraming`, `InMemoryNetwork`) | `transport::{mod, framing, memory}` |
| raíz (`MeshNode`, `MeshConfig`, `MeshListener`, `MessageState`, `Contact`, `Identity`, `MeshException`) | `node` (`MeshNode`, `MeshConfig`, `MeshListener`, `message_state`, `Contact`, `Identity`, `MeshError`/`NodeError`) |
| `NativeMeshNode` (fachada) | `jni_api` (solo con la característica `jni`) |
| — (solo Rust) | `egress`: canales de salida a Internet por la malla ([docs/SALIDA-MALLA.md](../../docs/SALIDA-MALLA.md)), con el patrón Noise IK; `egress::driver` los une con sockets locales y enlaces |

Unas 11 700 líneas de Rust (código y pruebas) frente a unas 5 800 de código Java.

### Igual que Java, también en los detalles

- **Reloj y azar inyectados** (`util::clock::Clock`, `crypto::RandomSource`),
  como en Java. El núcleo pide azar en el mismo orden y con los mismos tamaños
  (efímeras, identificadores de mensaje y de enlace, relleno, fragmentos), así
  que una semilla da los mismos bytes en las dos implementaciones.
- **Orden de iteración de Java** donde meshcore depende de él:
  `util::java::JavaStringHashMap` reproduce `HashMap<String, V>`
  (`String.hashCode`, tabla de potencia de dos y redimensionado), y `hashlink`
  sustituye a `LinkedHashMap`/`LinkedHashSet`. El orden de los avisos de estado
  y de los registros guardados coincide.
- **Texto como en Java**: decodificación UTF-8 con sustitución idéntica a
  `new String(b, UTF_8)` de JDK 21, longitudes en unidades UTF-16 donde Java
  usa `String.length()`, `String.isBlank()`, `Character.digit(c, 16)`.
- **Excepciones**: cada error lleva la clase Java que lanzaría meshcore
  (`MeshException` con su `Reason`, `IllegalArgumentException`,
  `IllegalStateException`, `IOException`…), y `MeshNode` cuenta igual los
  fallos de trama (`frameErrors`) y de almacenamiento (`storageErrors`).
- **DEFLATE con la zlib del sistema**, como `java.util.zip`: los paquetes
  re-comprimidos de un reenvío salen iguales que los de Java en el mismo equipo.

### Seguridad

- Sin `unsafe` en el núcleo (`#![deny(unsafe_code)]`). La única excepción es
  `#[unsafe(no_mangle)]` en las exportaciones de `jni_api`, con sus invariantes
  escritas al principio de [`src/jni_api/mod.rs`](src/jni_api/mod.rs).
- Primitivas de RustCrypto/dalek, nunca propias. Claves privadas, semillas,
  claves de sesión y salidas de HKDF/DH se borran al soltarse (`zeroize`).

## Almacén compatible

`store::FileStore` escribe exactamente lo mismo que el `FileStore` de Java
(temporal + fsync + rename atómico, mismos nombres de fichero y mismos
registros de identidad, contactos, cola, estados y vistos). Un usuario que
cambie de implementación conserva su identidad, sus contactos y sus colas. Está
probado en los dos sentidos:

- `tests/file_store.rs::reads_a_directory_laid_out_by_the_java_store` (Rust lee
  un directorio con la forma que deja Java).
- `StoreMigrationTest` en la JVM: un nodo Java llena un FileStore y lo abre un
  nodo Rust, y al revés. Las mismas operaciones dejan ficheros idénticos byte a byte.
- `MixedImplementationTest.relayQueueMigratesBetweenImplementations`: un relé
  guarda un sobre con una implementación, se reinicia con la otra y lo entrega.

## Frontera JNI

`com.neomambi.unbound.meshcore.NativeMeshNode` (en meshcore) implementa
`MeshNodeApi`, la misma interfaz que `MeshNode`, sobre esta biblioteca. El
almacén, el reloj, el azar, los enlaces y los oyentes siguen siendo objetos
Java. Si el almacén es un `FileStore`, Rust abre el mismo directorio con el
suyo.

- Ningún pánico cruza la frontera: cada exportación pasa por `catch_unwind`.
  Una excepción Java lanzada en un callback atraviesa el núcleo y se relanza
  intacta (o como causa de `MeshException(STORAGE)`, igual que en Java).
- Java nunca recibe punteros. Un nodo es un identificador en un registro de
  `Arc<MeshNode>`, y un nodo cerrado lanza `IllegalStateException`.
- Diferencias deliberadas con `MeshNode`:
  - La configuración se copia al construir.
  - `Link.id()` se lee una vez, al subir el enlace.
  - Hay que llamar a `close()`.
- El jar de meshcore lleva las reglas de R8
  (`META-INF/proguard/meshcore-native.pro`) para los nombres que busca Rust.

Características de Cargo:

| Característica | Qué añade |
| --- | --- |
| (ninguna) | El núcleo puro. |
| `jni` | Las exportaciones `Java_com_neomambi_unbound_meshcore_NativeMeshNode_*`. |
| `bench` | `NativeBench.run`, los bucles de `MeshBenchmark`; solo para la JVM anfitriona, no entra en el `.so` de Android. |

### Compilar

JVM anfitriona (`.dylib` en macOS). Gradle lo hace solo antes de
`:meshcore:test`; a mano, desde `rust/`:

```sh
cargo build --release -p unbound-mesh --features jni,bench --lib \
    --config 'profile.release.package.unbound-mesh.opt-level=3'
# → rust/target/release/libunbound_mesh.dylib (-Dunbound.mesh.native=<ruta>)
```

Android (arm64-v8a, armeabi-v7a y x86_64, API 26, páginas de 16 KB), con el
NDK localizado como en `net/scripts/build-android.sh`:

```sh
bash rust/scripts/build-android.sh            # las tres ABI
bash rust/scripts/build-android.sh arm64-v8a  # una
# → rust/target/android-staging/<abi>/libunbound_mesh.so (o $STAGING_DIR)
```

El script comprueba que se exportan los 24 símbolos JNI, que todos los
segmentos `LOAD` están alineados a 16 KB y que solo depende de bibliotecas del
sistema (hoy `libc`, `libdl` y `libz`). Tamaños (stripped, NDK 30.0.15729638):
arm64-v8a 1 115 672 B, armeabi-v7a 814 384 B, x86_64 1 329 944 B. Todavía no se
copia a `apps/mesh`.

## Pruebas

```sh
cd rust && cargo test -p unbound-mesh                 # 113 pruebas
cd apps && ANDROID_HOME=$HOME/Library/Android/sdk ./gradlew :meshcore:test   # 77 (+1 de rendimiento omitida)
```

**Rust (57)**: las mismas aserciones que las pruebas Java, con los mismos
ficheros de vectores de `apps/meshcore/src/test/resources`, leídos por ruta
relativa sin copiarlos.

| Archivo | Pruebas | Equivale a |
| --- | --- | --- |
| `noise_vectors.rs` | 7 | `NoiseVectorsTest` (cacophony y snow, XX y X) y, solo en Rust, IK con sus vectores oficiales |
| `egress.rs` | 21 | Solo Rust: salida por la malla entre teléfonos en memoria (apertura, crédito, cuota, límites, tramas manipuladas, reintento con otra pasarela, troceo al tamaño de cada enlace) |
| `egress_driver.rs` | 12 | Solo Rust: el conductor con sockets reales y un relé de eco (1 MiB de ida y vuelta, flujos simultáneos, rechazos, cierres, cuota, plazo vencido, caída del enlace) |
| `neomambi_vectors.rs` | 9 | `NeoMambiVectorsTest` (`neomambi-v2.json` de freedom-mesh, byte a byte) |
| `wire_rules.rs` | 9 | `WireRulesTest` |
| `envelope.rs` | 8 | `EnvelopeTest` |
| `file_store.rs` | 4 | `FileStoreTest` (+1: directorio con la forma que deja Java) |
| `mesh_scenarios.rs` | 14 | `MeshScenarioTest` |
| `node_interop.rs` | 3 | `NodeInteropTest` |
| `three_node_simulation.rs` | 1 | `ThreeNodeSimulationTest` (mismos descartes que Java: 65/50/53) |
| unitarias (`util::java`) | 5 | `String.hashCode`, orden de `HashMap`, `java.util.Random`, `Character.digit` y UTF-8, frente a valores de JDK 21 |

**JVM (77)**, diferenciales contra Java:

| Clase | Pruebas | Qué compara |
| --- | --- | --- |
| `MeshScenarioTest` | 28 | Los 14 escenarios con `MeshNode` y con `NativeMeshNode`. La transcripción completa (cada trama entregada en hexadecimal, cada enlace, cada evento) tiene que ser idéntica: 1 634 líneas. |
| `NodeInteropTest` | 6 | 3 × 2 implementaciones. |
| `ThreeNodeSimulationTest` | 2 | La simulación §8 con pérdidas y duplicados: 4 136 líneas idénticas. |
| `MixedImplementationTest` | 4 | Java A → Rust B (relé) → Java C y al revés, B que cambia de implementación al reiniciar, Noise XX en vivo Java↔Rust en los dos papeles. Tramas, estados, recibos y eventos idénticos a la red solo Java. |
| `StoreMigrationTest` | 3 | Almacén Java abierto por Rust, almacén Rust abierto por Java, ficheros idénticos. |
| `RandomizedDifferentialTest` | 1 | 10 semillas × 300 operaciones de la API al azar, con argumentos inválidos, URL mutadas, reinicios que cambian de implementación, reinstalaciones, tramas manipuladas o al azar y paso del tiempo. Se aplican a una red solo Java, una solo Rust y una mixta. 6 176 líneas idénticas (49 entregas, 1 941 tramas). |
| Pruebas Java sin nodo (`EnvelopeTest`, vectores, reglas de cable, `FileStoreTest`) | 33 | Sin cambios. |

`-PskipMeshNative` omite la compilación de Rust y las variantes RUST. Como
control negativo, se cambió a mano el orden de los 8 bytes del identificador de
enlace en Rust: fallaron 5 pruebas diferenciales y se señaló la primera trama
distinta.

## Rendimiento

```sh
cd apps && ./gradlew :meshcore:test --tests '*MeshBenchmark' -PmeshBench
```

`MeshBenchmark` repite cada operación en Java y, en una sola llamada JNI
(`NativeBench`), en Rust. Las dos usan el mismo azar y comprueban que la suma de
control coincide. La fila «nodo» mide la API completa (`MeshNode` frente a
`NativeMeshNode` sobre `InMemoryNetwork`), con todos los cruces JNI por trama y
por callback. Cada cifra es la mediana de 15 rondas alternas Java/Rust, tras 5
rondas de calentamiento.

Equipo: Apple M5 Pro (18 núcleos), macOS 27.2, OpenJDK 21.0.12 (Homebrew,
BouncyCastle 1.87), Rust 1.100.1, `release` con LTO completo y `opt-level=3`
para este crate. La máquina era compartida (carga media 15–40), así que
entre ejecuciones hay ±20 % de ruido. Las proporciones fueron estables.

Mediana de 4 ejecuciones completas (tiempo por iteración; entre paréntesis, la
proporción Java/Rust mínima y máxima de esas ejecuciones):

| Operación | Java | Rust | Java/Rust |
| --- | ---: | ---: | ---: |
| `packet`: codificar + decodificar un MESSAGE firmado de 200 B | 0,85 µs | 0,30 µs | 2,8× (1,8–4,2) |
| `noise`: handshake XX + 1 000 mensajes de transporte de 100 B | 2 716 µs | 1 820 µs | 1,5× (1,37–1,63) |
| `envelope`: sellar + abrir un sobre de 1 KiB (Noise_X) | 352 µs | 216 µs | 1,6× (1,55–1,68) |
| `fragment`: fragmentar 64 KiB a 512 B + reensamblar | 179 µs | 255 µs | 0,8× (0,61–0,93) |
| `store`: `FileStore` escribir + leer 4 KiB (fsync) | 8 503 µs | 8 426 µs | 1,0× (1,00–1,02) |
| nodo: A → B mensaje privado + recibo, API completa | 733 µs | 606 µs | 1,2× (1,17–1,23) |

Java/Rust > 1 significa que Rust es más rápido.

- Rust gana donde manda la criptografía (Noise, sobres) y la codificación de
  paquetes.
- La fragmentación de 64 KiB queda algo peor (0,6–0,9×). Son ~130 paquetes
  cortos, cada uno con su intento de compresión. Sin perfilarlo, lo más probable
  es que el tiempo se vaya en reservas de memoria y en zlib, que es la misma
  biblioteca en las dos.
- `FileStore` lo domina el `fsync`.
- En la API completa la ventaja baja al ~20 % porque cada trama y cada
  callback cruzan JNI.

**Perfil**: el `release` del espacio de trabajo es `opt-level = "s"` (tamaño).
Con él, ChaCha20-Poly1305 va 3,5 veces más lento (2,7 µs frente a 0,8 µs
por sellar+abrir 100 B) y Noise XX + 1 000 mensajes tarda el doble que en Java
(3 817 µs frente a 1 897 µs). Por eso Gradle y `build-android.sh` compilan
este crate, que es la raíz del LTO, con
`--config 'profile.release.package.unbound-mesh.opt-level=3'`. Las anulaciones
por dependencia no sirven con LTO completo. El `.so` de arm64 crece unos 42 KB
(1 088 640 → 1 130 680 B, medidos con la misma configuración). Si se
prefiere, la misma línea puede ir en `[profile.release.package.unbound-mesh]`
de `rust/Cargo.toml`.

## Diferencias conocidas

Las pruebas diferenciales no han encontrado ninguna diferencia de
comportamiento entre Java y Rust. Quedan dos, deliberadas o teóricas:

- **`NativeMeshNode`**:
  - Copia la configuración al construir.
  - Lee `Link.id()` una sola vez.
  - Exige `close()`.

  En los tres casos la versión Java no puede servir de referencia: depende de
  objetos Java mutables o del recolector de basura.
- **Cubos con 8 o más colisiones**: `JavaStringHashMap` no reproduce la
  conversión a árbol de `HashMap`. Esa conversión solo ocurre con 8 o más
  claves con el mismo hash en una tabla de 64 o más, y las claves (mapa de
  mensajes propios) son identificadores aleatorios que genera el propio nodo.
  Si ocurriera, solo cambiaría el orden de los avisos `EXPIRED` y de los
  borrados al caducar, no cuáles salen. Se considera correcta la versión
  Java; reproducirlo exigiría portar `TreeNode`.

## Pendiente

- Conectar `libunbound_mesh.so` a `apps/mesh` (jniLibs, `NativeMeshNode` en el
  servicio). Las reglas de R8 ya viajan en el jar de meshcore.
- Probarlo en emulador y en dispositivos (32 bits incluidos) y medir allí.
- Retirar la implementación Java cuando se cumpla la regla del oráculo en
  dispositivo.
