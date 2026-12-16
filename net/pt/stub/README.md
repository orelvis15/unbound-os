Sustitutos de dependencias de snowflake que no deben llegar al túnel. `go.mod`
los pone con `replace`; el código de snowflake no se toca.

- `aws*`: el encuentro por una cola SQS de Amazon. Su cliente abre conexiones
  que no pasan por `protect()`, y el SDK son 3,3 MB por arquitectura.
  `sqsqueue` se rechaza en `shim/snowflake.go`, así que nada de esto se llama.
- `anet`: las interfaces de red del teléfono. Sin ellas WebRTC no conoce las
  direcciones locales, que snowflake descarta igualmente de su oferta. La
  biblioteca original necesita además `-checklinkname=0`.

Si una versión nueva de snowflake usa algo más de ellas, no compila.
