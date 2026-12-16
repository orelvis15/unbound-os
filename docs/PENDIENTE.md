# Lo pendiente y cómo retomarlo

Mapa del 16 de diciembre de 2026, al dejar el trabajo en pausa. Lo verificado está en
[ESTADO.md](ESTADO.md); aquí, lo que falta y desde dónde seguir.

## Dónde quedó

- Todo está subido a `main`; no hay trabajo a medias en el árbol.
- Lo último fue la salida a Tor por la malla ([SALIDA-MALLA.md](SALIDA-MALLA.md)), con sus
  cuatro fases hechas:
  - `5d27d95c`: el motor sale por la malla;
  - `f26c9fdb`: canales unidos a sockets locales;
  - `7f472a7e`: Android y el ensayo con dos emuladores;
  - `88228dfb`: los interruptores de Ajustes;
  - `d8979f43`: la malla solo cuenta como red mientras tiene enlaces.
- `d822f620` deja escrita la propuesta de varios saltos, sin implementar.
- Primera etapa: todas las pruebas son en el emulador del Mac.

## 1. Espera una decisión

| Qué | Dónde está | Al decidir |
|---|---|---|
| Salida por la malla con varios saltos: (1) el permiso del relevo (¿un tercer interruptor o lo cubre «Compartir mi conexión»?), (2) si la pasarela puede ser un contacto de un contacto o solo un contacto propio, (3) si se acepta la lentitud de BLE o se espera a Wi-Fi Aware o Wi-Fi Direct | [SALIDA-MALLA.md](SALIDA-MALLA.md), «Varios saltos (propuesta, por decidir)» | Ver «Varios saltos» en la sección 4 |
| Validación de red y hora (NTP) fuera del túnel: ¿propias, desactivadas o las de GrapheneOS? | [ESTADO.md](ESTADO.md) §2, «Excepciones del sistema observadas fuera del túnel» | Cambio en la ROM (overlays de NetworkStack y hora) y un ensayo con captura desde el arranque |
| Pausar Windows Update en el portátil de compilación: lo reinició tres noches seguidas y cortó la compilación | [COMPILACION.md](COMPILACION.md) §1, paso 6 | Pausarlo antes de lanzar la compilación |

## 2. Necesita el portátil de compilación

El portátil no estaba disponible al hacer la pausa. Se retoma cuando la persona avise de que
vuelve a estar en la red.

- **Recompilar la ROM con el código actual.** La imagen probada viene de `d58f45a`, sin
  snowflake ni salida por la malla. Antes hay que copiar al portátil `vendor/unbound` y el
  `build-image.sh` nuevo, y medir cuánta memoria pide la compilación con snowflake.
  Instrucciones en [COMPILACION.md](COMPILACION.md).
- **Ensayos que faltan en la ROM** ([ESTADO.md](ESTADO.md) §2 bis):
  - modo VPN, puentes, malla y salida por la malla;
  - varios usuarios, el PIN antes del primer desbloqueo y el uso prolongado;
  - la causa del aborto de `bootanimation` en el primer arranque.
- **Abrir la ROM en el Mac:** `emulator -avd UnboundOS -no-snapshot -feature -Uwb`.

## 3. Necesita teléfonos reales (segunda etapa)

- Malla por Bluetooth real e interoperabilidad con la app Neo Mambí Mesh Chat: el protocolo está
  verificado byte a byte y el transporte entre dos emuladores, pero no por radio.
- Salida por la malla por Bluetooth real: velocidad, cortes y batería.
- Un transporte Wi-Fi Aware o Wi-Fi Direct para que la salida por la malla sea rápida (ver la
  decisión 3 de la sección 1).
- Doze y permisos de dispositivos cercanos en la ROM (MESH-03, MESH-04).
- Motor `armeabi-v7a`: compilado pero nunca ejecutado, porque Apple Silicon no ejecuta ARM de
  32 bits.
- Productos GSI y Pixel: escritos, sin compilar ni arrancar.
- Puentes en una red censurada de verdad.

## 4. Se puede hacer en el Mac sin decidir nada

- **`e2e_mode` intermitente.** Desde que Ajustes tiene la sección de salida por la malla, falló
  dos veces de cuatro:
  - en el paso 5 en Rust y en el paso 9 en Compose, el diálogo no se abrió tras el toque;
  - después pasó 62/62 dos veces seguidas;
  - a mano no se reproduce.

  Para investigarlo: ejecutarlo varias veces en `UnboundUi35`, guardando una captura y la
  ventana con foco cuando falle. Ver [RUST-NATIVO.md](RUST-NATIVO.md), «Salida a Tor por la
  malla en Ajustes».
- **Diferencias de accesibilidad frente a Compose** ([RUST-NATIVO.md](RUST-NATIVO.md)):
  - De un botón que asoma a medias por el borde, Compose da al lector la zona táctil mínima y
    unbound-ui solo la parte visible. Pendiente de igualar.
  - La fila `toggleable` de Compose no publica el papel de interruptor. Es una diferencia
    aceptada y la prueba la aparta.
- **Varios saltos, en cuanto haya decisión:**
  - el conmutador del relevo y el enlace virtual en `rust/mesh/src/egress`, con pruebas sin
    red;
  - un ensayo de tres emuladores copiado de `tests/lab/trial-mesh-egress.sh`, con un tercer
    AVD (`UnboundLab35_2`, puerto 5564). `mesh_linksim.py` ya tiene la fase `ab,bc` y nunca
    une A con C.
- **Hoja de ruta de Rust** ([RUST-NATIVO.md](RUST-NATIVO.md)): quedan el paso 4 (dibujante
  propio) y el 5 (servicios de sistema). Son grandes; conviene acordar el alcance antes de
  empezar.
- **meek:** descartado por ahora, porque Arti exige la huella del puente y el meek público no
  la trae.

## Cómo volver a ponerlo en marcha

Compilar (detalle en [RUST-NATIVO.md](RUST-NATIVO.md) y [COMPILACION.md](COMPILACION.md)):

```
bash rust/scripts/build-android.sh arm64-v8a
for app in settings mesh counter appearance peers chat launcher; do
  bash rust/scripts/build-ui-apps.sh "$app" arm64-v8a; done
(cd apps && ./gradlew assembleDebug assembleRelease)
apps/gradlew -p tests/reference assembleDebug assembleRelease
```

| Para | Emulador | Órdenes |
|---|---|---|
| Pruebas de interfaz (`tests/ui/e2e*.py`) | `UnboundUi35`, puerto 5570 | `emulator -avd UnboundUi35 -port 5570 -no-snapshot -no-boot-anim -no-window`, `bash tests/ui/install.sh emulator-5570`, `python3 tests/ui/e2e_egress.py` (y `e2e_status`, `e2e_mode`, `e2e_setup`, `e2e_bridges`, `e2e_mesh`) |
| Salida por la malla con captura | `UnboundLab35_0` y `_1`, puertos 5560 y 5562 | `bash tests/lab/trial-mesh-egress.sh`; lo arranca todo y deja la evidencia en `tests/lab/out/trials/` |
| Otros ensayos de fugas | `UnboundLab35_*` | `tests/lab/session.sh` y `trial-*.sh` ([LABORATORIO.md](LABORATORIO.md)) |
| Pruebas sin emulador | — | Las órdenes de [ESTADO.md](ESTADO.md) §1 (`cargo test`, `./gradlew test`) |
