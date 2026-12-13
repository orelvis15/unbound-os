# Propuesta de extensión: `0x30 UNBOUND_ENVELOPE` (versión 1)

Estado: implementada en meshcore; **propuesta** para freedom-mesh / Neo Mambí.

## Motivación

En Neo Mambí los mensajes privados viajan en sesiones Noise XX que exigen a los
dos extremos conectados a la vez y se pierden si el enlace cae. Unbound OS
necesita entrega diferida A → B → C (§6 pasos 4–5): A y C nunca coinciden; B
guarda el mensaje cifrado, sin poder leerlo, y lo entrega más tarde.

## Compatibilidad

- Un nodo Neo Mambí actual rechaza en la decodificación cualquier tipo
  desconocido: **descarta las tramas 0x30, no las muestra y no las reenvía**.
  Un `FRAGMENT` cuyo tipo original es 0x30 también es inválido para él.
- Las tramas 0x30 van con TTL 1: aunque un nodo futuro las aceptara, la regla
  de relé de Neo Mambí (TTL > 1) no las inundaría.
- Por tanto la extensión no interopera con Neo Mambí hasta que freedom-mesh la
  adopte. Entre nodos Unbound convive con el resto del protocolo, y el
  `PRIVATE_MESSAGE` por Noise XX sigue funcionando con nodos Neo Mambí.

## Trama de enlace

Paquete Neo Mambí v2 normal con `type = 0x30`, difusión, `TTL = 1`, sin firma,
`sender` = identificador aleatorio de 8 bytes **por enlace** (no el PeerID), y
fragmentación estándar si supera el umbral del enlace. Tope de payload: 20 KiB.
Se exime de la ventana temporal −120/+30 s (reproducir estas tramas es inocuo;
ver «Validación»). Payload:

```
u8 ext_version = 1 | u8 subtipo | cuerpo
```

| Subtipo | Cuerpo | Uso |
| --- | --- | --- |
| `0x01 OFFER` | `u8 n (1..8)` + n × (`id[16]`, `destino[16]`, `u16 ct_len`, `u64 expires`, `u8 hops_left`) | anunciar sobres retenidos |
| `0x02 REQUEST` | `u8 n (1..8)` + n × `id[16]` | pedir los que interesan |
| `0x03 ENVELOPE` | un sobre | transferir |
| `0x04 HOP_ACK` | `u8 n (1..8)` + n × (`id[16]`, `u8 código`) | 0 ACCEPTED, 1 DUPLICATE, 2 REJECTED_POLICY, 3 REJECTED_INVALID |

Un `ext_version` o subtipo desconocido se ignora.

## Sobre

```
cabecera inmutable (42 bytes, autenticada):
  u8 version = 1 | id[16] aleatorio | destino[16] | u64 expires_ms | u8 max_hops (1..4)
parte mutable:
  u8 hops_left (1..max_hops)
cifrado:
  u16 ct_len (≤ 16384, comprobado antes de reservar) | ct
```

`ct` es el único mensaje de `Noise_X_25519_ChaChaPoly_SHA256` (`<- s` conocida;
`-> e, es, s, ss`) con prólogo `"unbound/envelope/v1\0" || cabecera`. El remitente
queda autenticado por su clave estática, que viaja cifrada (los relés no la
ven); cualquier cambio en la cabecera invalida el descifrado; `hops_left` queda
fuera del AD para que cada relé lo decremente. Efímera nueva por sobre.

Carga interior, rellena con ceros hasta 128, 256, 512, …, 8192 o 16288 bytes
(un relé no distingue un recibo de un mensaje corto):

```
0x01 MESSAGE: u64 sent_at | u32 len | cuerpo (≤ 16275 bytes)
0x02 RECEIPT: ref_id[16] | u64 delivered_at
```

## Destino opaco rotatorio

Ambos extremos se emparejaron por QR y conocen la estática X25519 del otro:

```
K       = HKDF-SHA256(ikm = X25519(s_propia, S_par), salt = "unbound/pair/v1",
                      info = min(S_a, S_b) || max(S_a, S_b), L = 32)
destino = HMAC-SHA256(K, "unbound/dest/v1\0" || S_destinatario || u64 floor(t/3600000))[0..16]
```

Cambia cada hora y por sentido; no contiene ni deriva de forma pública ningún
identificador de cuenta. El destinatario precalcula los destinos de sus
contactos para `[hora − 25, hora + 1]` y reconoce los suyos.

## Flujo y estados

1. A cifra y encola: `QUEUED`.
2. Con cada enlace, A ofrece; el vecino pide lo que acepta y responde `HOP_ACK`.
   `ACCEPTED`/`DUPLICATE` de un vecino → `RELAY_ACCEPTED` (**no es entrega final**).
3. Un relé con consentimiento guarda con `hops_left − 1` (solo si `hops_left > 1`)
   y ofrece a los demás enlaces, nunca al de llegada.
4. C reconoce el destino, descifra, exige que la estática del remitente sea la
   fijada, persiste el ID como visto, entrega una vez y encola un `RECEIPT`
   (sobre cifrado para A con `ref_id`).
5. A descifra el recibo de C: `DELIVERED`. Sin recibo antes de `expires`: `EXPIRED`.

## Validación (en este orden)

1. Estructura: versión, `1 ≤ max_hops ≤ 4`, longitudes exactas, `ct_len ≤ 16384`.
2. `now < expires ≤ now + 24 h + margen de reloj (10 min)`; `1 ≤ hops_left ≤ max_hops`.
3. ID ya visto o en cola → `DUPLICATE`.
4. Destino propio → descifrar; fallo o remitente distinto del fijado →
   `REJECTED_INVALID` **sin marcar el ID como visto** (una copia falsa no bloquea
   la auténtica).
5. Ajeno → solo con consentimiento, batería suficiente, `hops_left > 1` y
   dentro de las cuotas (perfil, vecino, consentimiento); si no, `REJECTED_POLICY`.

## Privacidad: qué aprende cada parte

| Parte | Ve | No ve |
| --- | --- | --- |
| Relé | ID aleatorio, destino opaco de la hora, tamaño rellenado, caducidad, saltos, el identificador aleatorio del enlace anterior | remitente, destinatario, contenido, si es mensaje o recibo |
| Observador de radio | lo mismo que un relé | ídem |
| Destinatario | remitente autenticado y contenido | — |

Limitaciones: los sobres de un mismo par dentro de la misma hora comparten
destino; sin confidencialidad hacia adelante (Noise_X); un relé no puede
validar el cifrado.

## Pasos para adoptarla en freedom-mesh

1. Reservar `0x30` en `MessageType` y su tope de payload (20 KiB).
2. Aceptar `FRAGMENT` con tipo original 0x30.
3. Implementar las tramas de enlace y el sobre tal cual (los vectores de
   meshcore `EnvelopeTest` y `MeshScenarioTest` sirven de referencia; se
   pueden exportar como vectores JSON si se acuerda el formato).
4. Mantener el relé condicionado a consentimiento explícito del usuario.
