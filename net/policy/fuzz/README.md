# Fuzzing del clasificador de paquetes

Objetivo `classify`: pasa bytes arbitrarios a
`unbound_policy::packet::classify` y comprueba que nunca hay pánico y que los
desplazamientos devueltos (`total_len`, `l4_offset`) quedan dentro del búfer.

## Requisitos

```bash
rustup toolchain install nightly
cargo install cargo-fuzz
```

## Ejecución

Desde `net/policy`:

```bash
# 60 segundos de prueba rápida
cargo +nightly fuzz run classify -- -max_total_time=60

# Campaña larga con paquetes de hasta 1500 octetos
cargo +nightly fuzz run classify -- -max_len=1500 -max_total_time=3600
```

Los hallazgos quedan en `fuzz/artifacts/classify/` y el corpus en
`fuzz/corpus/classify/`; ninguno de los dos se versiona. Para reproducir un
fallo:

```bash
cargo +nightly fuzz run classify fuzz/artifacts/classify/<fichero>
```

La batería de pruebas normal (`cargo test -p unbound-policy`) incluye además
una prueba de humo sin dependencias (`never_panics_on_arbitrary_bytes`) con
200 000 entradas pseudoaleatorias y mutaciones de paquetes válidos.
