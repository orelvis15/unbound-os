# Salida a Internet por la malla («Tor por la malla»)

Un teléfono sin red llega a Tor a través de un contacto cercano que sí tiene conexión y acepta
compartirla. Es el primer paso hacia lo que pidió la persona: que los datos vayan de teléfono en
teléfono hasta alguien con Internet y vuelvan por el mismo camino.

## Alcance de la primera versión

- **Un salto.** Cliente y pasarela están enlazados directamente (Bluetooth LE o, en el
  laboratorio, el simulador de enlaces). Varios saltos son la siguiente versión.
- **Solo Tor.** Por la malla solo viajan las conexiones que Tor abre hacia sus relés. Nada de
  reenvío IP, NAT ni proxy general: la pasarela no puede servir de salida a otra cosa.
- **Solo contactos verificados**, los mismos de la malla (QR en persona).
- **Las dos partes lo eligen**, y viene apagado:
  - la pasarela, con «Compartir mi conexión con mis contactos», con cuota de bytes y fecha de
    fin, como el reenvío de sobres (`allowRelay`);
  - el cliente, con «Sin red, salir a Tor por un contacto».
- Sin puentes por la malla: si el cliente tiene puentes, no usa la malla.

## Recorrido de una conexión

```
Cliente (sin red)                                  Pasarela (con red, Tor listo)
Arti ─ motor: ¿red física? no ─ egressDial(ip:puerto)
        │ socket local (socketpair)
   servicio de malla ── canal cifrado sobre el enlace ── servicio de malla
                                                            │ relayEgress(fd, ip:puerto)
                                                        túnel: ¿es un relé de Tor? ─ socket protegido ─ relé
```

1. El motor del cliente abre cada conexión de Arti (directorios, guardias) con
   `egressDial` en lugar de un socket protegido. Recibe un extremo de un `socketpair`; el otro lo
   lleva el servicio de malla.
2. El servicio de malla abre un canal con un contacto (patrón Noise IK, abajo) y le pide
   `ip:puerto`.
3. La pasarela comprueba que el contacto está verificado, que comparte con él y que le queda
   cuota, y pasa la petición a su túnel.
4. El túnel de la pasarela solo acepta si su Tor está listo y `ip:puerto` es el ORPort de un
   relé de su consenso o de un directorio de respaldo de Arti. Entonces abre un socket protegido,
   igual que los suyos, y copia bytes entre él y la malla.
5. Los bytes de Tor van y vuelven sin cambios: son TLS de Tor de extremo a extremo entre el
   cliente y su primer relé.

## Qué ve cada uno

| Quién | Ve | No ve |
|---|---|---|
| La pasarela | Que ese contacto usa Tor, su primer relé (guardia), cuánto y cuándo | Contenido, destinos, otros relés del circuito |
| La red de la pasarela | Tráfico de Tor de la pasarela, mezclado con el suyo | Que hay otro teléfono detrás |
| Quien escucha el Bluetooth | Tramas cifradas, tamaños y tiempos | Quiénes son las partes, el relé pedido, el contenido |
| El primer relé | La IP de la pasarela | La IP o la identidad del cliente |
| Los destinos | La salida de Tor, como siempre | La pasarela y el cliente |

Riesgos que quedan:

- La pasarela paga los datos y su IP es la que ve el primer relé.
- Una pasarela hostil conoce la guardia del cliente y puede cortarle el servicio cuando quiera.
- Si además controla relés de salida, puede intentar correlacionar tiempos, como cualquier
  observador del primer salto.
- Una pasarela solo sirve para llegar a relés de Tor: un contacto no puede usarla para salir
  con la IP de la pasarela hacia otra web.

## Protocolo sobre el enlace

Tramas de hasta 512 bytes, el mismo límite que una escritura BLE de la malla; los datos se
trocean al tamaño de trama de cada enlace (509 bytes en BLE con MTU 512, menos con una MTU
negociada menor), y un enlace de menos de 128 bytes no se usa porque no cabe el INIT. El primer byte
`0xE6` las separa de los paquetes de Neo Mambí, que empiezan por la versión (1 o 2): el
servicio de malla las desvía antes de que lleguen al nodo, y un teléfono Neo Mambí las descarta.

```
0      1      2              6
+------+------+--------------+---------------------------+
| 0xE6 | tipo | canal (u32)  | cuerpo                    |
+------+------+--------------+---------------------------+
```

| Tipo | Nombre | Cuerpo |
|---|---|---|
| 1 | INIT | Mensaje 1 de `Noise_IK_25519_ChaChaPoly_SHA256` (96 bytes) |
| 2 | RESP | Mensaje 2 de IK (48 bytes) |
| 3 | DATA | Mensaje de transporte de Noise: un mensaje interior cifrado |
| 4 | ABORT | Un byte con el código. Sin autenticar: solo cierra ese canal |

- El canal lo elige al azar quien inicia; un enlace puede llevar varios a la vez.
- IK: el cliente ya conoce la clave Noise de la pasarela (está en la tarjeta del contacto) y
  manda la suya cifrada. Quien no conozca la clave de la pasarela no puede ni empezar, y una
  pasarela que no reconoce al cliente descarta el INIT sin responder. El prólogo
  `unbound-egress/1` separa estos canales de las sesiones de chat, que usan las mismas claves.
- El cliente no sabe qué enlace lleva a qué contacto: manda INIT por todos los enlaces y se
  queda con el que responde. Un teléfono que no es esa pasarela no puede descifrarlo y lo
  descarta en silencio.
- La pasarela no actúa con el INIT, que se podría repetir: espera al primer DATA, que prueba
  que el cliente terminó el apretón de manos.
- Los mensajes de transporte se descifran en orden; si uno falla, se cierra el canal y Tor
  vuelve a conectar.

Mensajes interiores (dentro de DATA):

| Tipo | Nombre | Contenido | Sentido |
|---|---|---|---|
| 1 | OPEN | familia (4 o 6), IP, puerto (u16) | cliente → pasarela, el primero |
| 2 | OPENED | código | pasarela → cliente |
| 3 | BYTES | datos de Tor | los dos |
| 4 | CREDIT | bytes que se pueden enviar de más (u32) | los dos |
| 5 | CLOSE | código | los dos |

Códigos: 0 OK, 1 no comparte con ese contacto, 2 el destino no es un relé de Tor, 3 no se pudo
conectar, 4 la pasarela no tiene Tor listo, 5 demasiados canales, 6 cuota agotada, 7 tiempo
agotado, 8 error de protocolo.

Control de flujo por créditos: cada lado empieza pudiendo recibir 64 KiB y devuelve crédito a
medida que entrega los datos al socket local. Así ni la pasarela ni el cliente acumulan en
memoria más de lo que el otro puede vaciar.

Límites de la pasarela: 8 canales por contacto y 32 en total; 15 s para completar el apretón y
el OPEN; los bytes en los dos sentidos cuentan para la cuota.

## Varios saltos (propuesta, por decidir)

La primera versión exige que cliente y pasarela estén al alcance el uno del otro. Para llegar
más lejos, un contacto intermedio (relevo) lleva el canal del cliente hasta una pasarela que el
relevo sí alcanza:

```
Cliente C ── canal de salto (IK con R) ── Relevo R ── tramas sin abrir ── Pasarela G
   └──────────────── canal de extremo a extremo (IK con G), el de ahora ─────────────┘
```

- **De extremo a extremo no cambia nada.** C abre con G el mismo canal Noise IK de ahora
  (OPEN, BYTES, créditos); G comprueba que C es su contacto y que comparte con él. R no puede
  leer ni alterar ese canal.
- **Cada salto, entre contactos.** C abre con R un canal de salto (IK con la clave de R, otro
  prólogo) y le pide FORWARD con los saltos que quedan. R acepta solo si C es su contacto y R
  dio su permiso, y con cuota. Así nadie lleva tráfico de desconocidos, y quien escucha el
  enlace C–R solo ve tramas cifradas dos veces.
- **Para C, el salto es un enlace más.** Aceptado el FORWARD, el canal con R se presenta como
  un enlace virtual con tramas algo menores (unos 480 bytes en BLE). La apertura de ahora lo
  prueba como cualquier otro: manda el INIT para cada contacto por todos los enlaces y se queda
  con el que responde.
- **R conmuta tramas sin abrirlas.** Envía el INIT de C por sus otros enlaces, con canales
  nuevos en cada uno, y deja de usar los que no responden. Si le quedan saltos, puede pedir él
  mismo FORWARD a otro contacto: la misma pieza, encadenada.
- **Límites.** Como mucho 3 saltos. R no reenvía por el enlace de entrada y tiene topes de
  sesiones por contacto y en total, como la pasarela. Lo que R guarda está acotado por los
  créditos de extremo a extremo (64 KiB por conexión).

Qué ve cada uno, además de lo de la primera versión:

| Quién | Ve | No ve |
|---|---|---|
| El relevo | Que su contacto C usa Tor por la malla, cuánto y cuándo, y por qué vecino sale | Quién es la pasarela (solo su enlace), el relé pedido, el contenido |
| La pasarela | Un contacto que llega por otro teléfono | Por qué relevos pasó |

Decisiones abiertas:

1. **Permiso del relevo.** Lo propuesto: un tercer interruptor, «Llevar la conexión de mis
   contactos hasta otro» (24 h y una cuota, como compartir), porque gasta batería y
   Bluetooth pero no datos. Otra opción: que lo cubra «Compartir mi conexión».
2. **Quién puede ser pasarela.** Lo propuesto: solo un contacto del cliente, como ahora.
   Aceptar contactos de contactos ampliaría el alcance, pero la pasarela llevaría tráfico de
   quien no conoce.
3. **El transporte.** Por BLE cada salto reparte poco más de decenas de KB/s. Con caché, Tor
   arranca con unos cientos de KB; en frío necesita unos 13 MB, que tardarían minutos. Que
   la salida sea rápida depende más de un enlace Wi-Fi Aware o Wi-Fi Direct que de los
   saltos, y eso solo se puede probar con teléfonos reales.

Plan, si se aprueba:
- el conmutador del relevo y el enlace virtual en `rust/mesh/src/egress`, con pruebas sin
  red;
- un ensayo de tres emuladores con `mesh_linksim.py`, que nunca une A con C:
  - A es el cliente sin red, B el relevo y C la pasarela;
  - A llega a Tor por B y C;
  - las capturas no muestran fugas.

## Estado

Por fases, cada una con sus pruebas:

1. Patrón IK con los vectores oficiales y el protocolo del canal en `rust/mesh` (pruebas sin
   red). **Hecha**.
2. En el motor: conexiones de Arti por `egressDial` y reenvío en la pasarela con la lista de
   relés (prueba en vivo en el Mac). **Hecha**: el 2026-12-16, en el Mac, un motor sin red
   propia y con el estado vacío llegó a READY_TOR en 7,7 s a través de otro que hacía de
   pasarela: 4 conexiones, todas a relés, ninguna por la red
   (`net/engine/tests/mesh_egress_live.rs`).
3. En Android: servicio de malla, comunicación entre apps y ensayo capturado con dos
   emuladores, uno sin red móvil. **Hecha**. `egress::driver` en `rust/mesh` une los canales
   con sockets locales (en el Mac, Arti arrancó desde cero en 8,1 s solo por tramas cifradas
   entre dos conductores). `NativeEgress` es su frontera JNI; `MeshService` desvía las tramas
   `0xE6`, abre conexiones para el túnel (`openEgress`) y entrega las de los contactos al
   túnel (`relayEgress`). El túnel trata «sin red, salida por la malla pedida y modo Tor» como
   una red. El 2026-12-16, con `tests/lab/trial-mesh-egress.sh`, un emulador sin ninguna red
   llegó a READY_TOR por la malla (13,9 s en frío, 3,2 s con caché), descargó por Tor, no sacó
   nada con el enlace cortado, se recuperó solo en 9 s al volver, y ninguna de las dos
   capturas tuvo fugas ([ESTADO.md](ESTADO.md)).

   Tor seguía «listo» un rato después de cortarse la malla, hasta notar que no salía
   nada. Ahora la malla solo cuenta como red si tiene algún enlace:
   - el servicio de malla avisa al túnel cuando sus enlaces cambian
     (`meshEgressChanged`, versión 4);
   - el túnel le pregunta cuántos hay, y con ninguno queda «sin red», igual que sin red
     propia.

   En el mismo ensayo, al cortar el enlace, el cliente pasó a «sin red» en 1,2 s; al
   volver, a READY_TOR en 3,7 s. Pendiente: probarlo por Bluetooth real.
4. Ajustes: los dos interruptores, con su cuota y su aviso. **Hecha**. En la sección de la
   malla de Ajustes (`rust/apps/settings/src/egress.rs`, y la referencia en Compose):
   - «Sin red, salir a Tor por un contacto» lee y cambia lo que guarda el túnel
     (`getMeshEgress`, `setMeshEgress`), una lectura por cada vínculo con el servicio;
   - «Compartir mi conexión con mis contactos» pregunta antes: 24 horas y hasta 200 MB, el
     gasto de datos y batería, y que la red ve más tráfico de Tor. Al confirmar llama a
     `allowEgress` del servicio de malla. Apagarlo no pregunta. Mientras comparte, debajo
     dice lo gastado («Compartiendo: 3 MB de 200 MB usados.»).
   - Sin servicio de malla, o con uno sin salida, el interruptor queda inhabilitado.

   El 2026-12-16, `tests/ui/e2e_egress.py` pasó **56/56** dos veces, contra el túnel y el
   servicio de malla de verdad:
   - una petición por toque, contada en sus registros de auditoría;
   - cancelar o atrás no piden nada; confirmar dos veces seguidas pide una vez;
   - el servicio queda compartiendo 200 MB durante 24 h;
   - la misma semántica y geometría (±2 dp) que en Compose.

   Diferencia aceptada: en Compose la fila `toggleable` no publica el papel de interruptor en
   el árbol de accesibilidad; en Rust es un `Switch` de Android.

[ESTADO.md](ESTADO.md) dice hasta dónde se ha llegado.
