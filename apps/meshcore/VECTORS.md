# Vectores de prueba

La especificación prohíbe declarar interoperabilidad sin vectores. meshcore usa
dos juegos, ambos en `src/test/resources/` y comprobados por `./gradlew :meshcore:test`.

## 1. Vectores oficiales de Noise

| Archivo | Origen | Licencia | SHA-256 del original |
| --- | --- | --- | --- |
| `noise/cacophony-subset.json` | <https://raw.githubusercontent.com/haskell-cryptography/cacophony/master/vectors/cacophony.txt> | Unlicense (`noise/LICENSE-cacophony.txt`) | `3bde7c09a6f349ee11c825c50fcc02649f8f02a47c857a459206b357f9386cae` |
| `noise/snow-subset.json` | <https://raw.githubusercontent.com/mcginty/snow/main/tests/vectors/snow.txt> | Apache-2.0 OR MIT (`noise/LICENSE-snow-MIT.txt`) | `69da433305fd045f6c9f01b656662a389d022688986fd39fbe7af009cd402fd3` |

`noise/cacophony-ik.json` y `noise/snow-ik.json` salen de esos mismos originales (iguales
SHA-256, descargados de nuevo el 2026-12-16) y conservan solo la entrada
`Noise_IK_25519_ChaChaPoly_SHA256`. Solo los usa `unbound-mesh` (`tests/noise_vectors.rs`):
el patrón IK es de los canales de salida por la malla, no de meshcore ni de Neo Mambí.

Descargados el 2026-12-13. Cada archivo conserva, sin modificar, solo las
entradas `Noise_XX_25519_ChaChaPoly_SHA256` y `Noise_X_25519_ChaChaPoly_SHA256`
del original (más los campos `source_url`, `license`, `original_sha256`,
`retrieved`). `NoiseVectorsTest` fija las efímeras del vector, reproduce cada
mensaje de handshake y de transporte byte a byte (en XX los mensajes alternan
iniciador/respondedor; en X todos van del iniciador), descifra en el otro lado y
compara el hash del handshake cuando el vector lo incluye.

## 2. Vectores cruzados con la referencia Kotlin (`vectors/neomambi-v2.json`)

Producidos por freedom-mesh 0.1.0 (commit `57e8332cfb1ab9718e2fbc29e8f0c4e4affc6749`),
la implementación de referencia de Neo Mambí, **sin modificar ninguno de sus
archivos**:

1. Copia del repositorio a un directorio temporal (el original no se toca):

   ```sh
   rsync -a --exclude .git --exclude build --exclude .gradle --exclude .kotlin \
     /Volumes/Data/repository/neomambi/oss/freedom-mesh/ "$SCRATCH/fm/freedom-mesh/"
   ```

2. Se añade un único archivo de prueba, copiado aquí en
   [`tools/vectorgen/UnboundVectorGenTest.kt`](tools/vectorgen/UnboundVectorGenTest.kt),
   en `mesh/src/androidHostTest/kotlin/com/neomambi/freedom/mesh/vectors/`.

3. Se ejecuta con el wrapper de la copia (Gradle 9.9.3, JDK 21, prueba de host
   Android en la JVM; no hace falta dispositivo):

   ```sh
   cd "$SCRATCH/fm/freedom-mesh"
   UNBOUND_VECTORS_OUT="$SCRATCH/fm/neomambi-v2.json" \
     ./gradlew :mesh:testAndroidHostTest \
       --tests 'com.neomambi.freedom.mesh.vectors.UnboundVectorGenTest'
   cp "$SCRATCH/fm/neomambi-v2.json" src/test/resources/vectors/neomambi-v2.json
   ```

   SHA-256 del archivo incluido:
   `79c42a4892cb31fc6f64ee7bb503dc1986dfa9e4adb36de06cc085f7041c2340`.

### Qué contiene

| Sección | Cómo se genera (lado Kotlin) | Qué comprueba meshcore |
| --- | --- | --- |
| `identities` | `DeviceIdentity` con claves fijas `SHA-256("unbound-vectors/<nombre>/noise|sign")`, apodos con tildes (`José Martí`, `Bárbara Ñ 2.0`) | claves públicas, PeerID, huella y URL `neomambi://contact` idénticas; `parseVerified` |
| `packets` (11) | `BinaryProtocol.encode` de ANNOUNCE (con/sin capacidades, comprimido), LEAVE, MESSAGE (firmado, comprimido, dirigido TTL 3, v1 firmado, v1 TTL 15), FILE_TRANSFER, REQUEST_SYNC TTL 0 | todos los campos, payload lógico, packetId, preimagen de firma, firma (y re-firma idéntica), decodificar ⇄ re-codificar byte a byte |
| `fragmentation` | `FragmentManager` sobre un FILE_TRANSFER firmado (7 fragmentos) | mismos fragmentos con el mismo fragmentID; reensamblado en orden inverso |
| `tlv8_split`, `compression` | `Tlv.encode8` con valor de 300 bytes; `PayloadCompression.maybeCompress` | bytes idénticos y decodificación |
| `noise_xx` | `HandshakeState` real de Kotlin con efímeras aleatorias, leídas después por reflexión (`localEphemeral`) | Java reproduce msg1/msg2/msg3 (32/96/64 bytes), hash del handshake y 5 cifrados de transporte (PRIVATE_MESSAGE, DELIVERED, READ_RECEIPT, PRIVATE_MESSAGE largo, FILE_TRANSFER); paquetes NOISE_HANDSHAKE |
| `meshservice_transcript` (31 tramas) | dos `MeshService` reales sobre `InMemoryNet`; un transporte que graba cada trama emitida (también los reenvíos) y, en las de handshake, la efímera del emisor leída por reflexión de la `NoiseSession` | cada trama se decodifica y re-codifica igual; firmas de ANNOUNCE/LEAVE/MESSAGE; cada reenvío = original con TTL−1; **un Bob Java completa el handshake contra la Alice Kotlin y una Alice Java contra el Bob Kotlin**, descifra el PRIVATE_MESSAGE, reproduce los cifrados de DELIVERED/READ_RECEIPT, reensambla los 13 fragmentos del mensaje largo y los vuelve a generar idénticos; un `MeshNode` Java acepta el ANNOUNCE y el MESSAGE de Kotlin y su reenvío es idéntico al del Bob Kotlin |

Valores aleatorios registrados en el archivo (por eso regenerar produce otro
archivo igualmente válido): efímeras Noise, fragmentIDs, tiempos del
`MeshService` y el ID interno de los mensajes no fijados.

### Límites

- La re-codificación idéntica de los paquetes comprimidos usa `java.util.zip`
  en ambos lados (mismo zlib en la JVM). En Android otro zlib podría dar bytes
  comprimidos distintos; la decodificación no depende de ello.
- Los vectores no cubren la extensión 0x30: Neo Mambí no la implementa (ver
  `EXTENSION.md`). Lo que sí se comprueba es que un decodificador sin extensiones
  rechaza el tipo 0x30.
- No se ha probado contra la app Neo Mambí Mesh Chat en dispositivos (BLE); la
  interoperabilidad verificada es la del protocolo, con la biblioteca de referencia.
