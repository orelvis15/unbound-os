# Protocolo de malla de Unbound OS

UnboundMesh habla el protocolo de **Neo Mambí Mesh Chat** (biblioteca freedom-mesh, derivada de
bitchat-android, GPL-3.0-or-later). Además añade una extensión propia para la entrega diferida
A → B → C (§6, MESH-01). La documentación completa y mantenida está junto al código:

| Documento | Contenido |
|---|---|
| [`apps/meshcore/README.md`](../apps/meshcore/README.md) | API de `MeshNode`, estados de mensaje, almacén, pruebas |
| [`apps/meshcore/EXTENSION.md`](../apps/meshcore/EXTENSION.md) | Tipo `0x30` (`UNBOUND_ENVELOPE`): sobre Noise_X, destino opaco, cuotas, recibos, riesgos |
| [`apps/meshcore/VECTORS.md`](../apps/meshcore/VECTORS.md) | Cómo se generaron los vectores de freedom-mesh y su SHA-256 |
| [`apps/meshcore/NOTICE`](../apps/meshcore/NOTICE) | Procedencia y licencia |

## Resumen del cable compatible con Neo Mambí

- **BLE**: servicio `a7c1e3d4-9b2f-4e5a-8c6b-1d2e3f4a5b6c`; TX `…5b6d` (READ, NOTIFY con CCCD);
  RX `…5b6e` (WRITE, WRITE_NO_RESPONSE). Cada teléfono es periférico y central. El central escribe en
  RX y el periférico notifica por TX. Una escritura o notificación lleva un paquete, sin prefijo de
  longitud. MTU 512.
- **Anuncio**: solo el UUID de servicio de 128 bits, sin nombre ni identificadores.
- **Paquete v2** (big-endian): tipo, TTL (7 por defecto, 15 como máximo), marca de tiempo,
  remitente (PeerID de 8 bytes = SHA-256 de la clave Noise), destinatario opcional, carga y firma
  Ed25519 opcional. Se fragmenta por encima de 512 bytes en trozos de 150. La deduplicación es una
  LRU.
- **Sesiones**: `Noise_XX_25519_ChaChaPoly_SHA256`. En Unbound OS solo se aceptan con contactos
  verificados en persona por QR (`neomambi://contact?...`).

## Diferencias deliberadas respecto a Neo Mambí

- No hay contactos sin verificar: la tarjeta se escanea en persona y la huella se compara.
- El reenvío exige el consentimiento explícito del usuario, con cuota y vencimiento, también para
  el tráfico Neo Mambí.
- REQUEST_SYNC y FILE_TRANSFER no se procesan.
- El descubrimiento (ANNOUNCE) es temporal y viene apagado.
- La entrega diferida usa sobres `0x30` de un solo salto con identificador aleatorio por enlace. Un
  teléfono Neo Mambí sin la extensión los ignora.
