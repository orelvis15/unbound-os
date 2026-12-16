//! Máquina de estados del túnel (§5): puerto de `core/TunnelController.java`.
//!
//! Misma lógica, mismo orden de llamadas al entorno y mismos campos leídos en
//! cada punto, para que el registro de llamadas sea idéntico al de Java paso a
//! paso (lo comprueba la prueba diferencial de la JVM). Reglas que garantiza:
//!
//! - Arranca en BLOCKED y vuelve a BLOCKED ante cualquier fallo, pérdida o
//!   cambio de red, muerte del motor o revocación.
//! - El bloqueo se aplica antes de reemplazar rutas: primero se detiene el
//!   motor anterior y después se instala la interfaz nueva.
//! - Cada intento crea una generación nueva. Solo la generación vigente puede
//!   activar READY (NET-08).
//! - READY solo se acepta si coincide con el modo pedido: nunca hay cambio
//!   silencioso entre Tor y VPN (NET-05).
//! - Reintentos con espera exponencial de 1 a 60 s con variación aleatoria.
//!
//! # Reentrada y errores
//!
//! Como en Java, el entorno puede volver a llamar al controlador desde dentro
//! de una llamada (el servicio lee `state()` al publicar un cambio). Por eso
//! los métodos toman `&self`, los campos son celdas y nunca se mantiene un
//! préstamo durante una llamada al entorno: una lectura reentrante ve los
//! mismos valores que vería Java en ese punto.
//!
//! Cada llamada al entorno devuelve `Result`: un error (en JNI, una excepción
//! de Java) corta el método en ese mismo punto, con los campos ya cambiados
//! hasta ahí, igual que una excepción en Java.

use core::cell::{Cell, RefCell};

use crate::backoff::Backoff;
use crate::jlang::{utf16, JavaString};

/// `TunnelController.MODE_BLOCK`.
pub const MODE_BLOCK: i32 = 0;
/// `TunnelController.MODE_TOR`.
pub const MODE_TOR: i32 = 1;
/// `TunnelController.MODE_VPN`.
pub const MODE_VPN: i32 = 2;
/// `TunnelController.MODE_LOCAL`.
pub const MODE_LOCAL: i32 = 3;

/// `TunnelController.STATE_BLOCKED`.
pub const STATE_BLOCKED: i32 = 0;
/// `TunnelController.STATE_CONNECTING`.
pub const STATE_CONNECTING: i32 = 1;
/// `TunnelController.STATE_VERIFYING`.
pub const STATE_VERIFYING: i32 = 2;
/// `TunnelController.STATE_READY_TOR`.
pub const STATE_READY_TOR: i32 = 3;
/// `TunnelController.STATE_READY_VPN`.
pub const STATE_READY_VPN: i32 = 4;
/// `TunnelController.STATE_LOCAL_ONLY`.
pub const STATE_LOCAL_ONLY: i32 = 5;

/// `TunnelController.NO_CONFIG`: causa del bloqueo si el modo no está configurado.
pub const NO_CONFIG: &str = "sin configuración";

/// Entorno de ejecución: espejo de `TunnelController.Env` (lo implementa el
/// servicio VPN a través de JNI, o un doble en pruebas).
pub trait Env {
    /// Configuración del motor tal como la devuelve [`Env::engine_config`]
    /// y la recibe [`Env::start_engine`] (en JNI, el `String` de Java sin
    /// copiarlo).
    type Config;
    /// Error de una llamada (en JNI, una excepción de Java pendiente).
    type Error;

    /// Instala la interfaz TUN del modo indicado (`MODE_BLOCK` = sin salida).
    fn establish_tun(&mut self, mode: i32) -> Result<bool, Self::Error>;

    /// Configuración JSON del motor o `None` si el modo no está configurado.
    fn engine_config(
        &mut self,
        mode: i32,
        generation: i64,
    ) -> Result<Option<Self::Config>, Self::Error>;

    /// Causa del bloqueo cuando [`Env::engine_config`] acaba de devolver
    /// `None`; se pide justo después de esa llamada.
    fn no_config_cause(&mut self) -> Result<JavaString, Self::Error>;

    /// Arranca el motor sobre la TUN vigente. Devuelve un identificador > 0.
    fn start_engine(&mut self, config: &Self::Config, generation: i64) -> Result<i64, Self::Error>;

    /// Detiene el motor; no regresa hasta que soltó la TUN.
    fn stop_engine(&mut self, handle: i64) -> Result<(), Self::Error>;

    /// Programa un reintento. Solo hay uno pendiente a la vez.
    fn schedule_retry(&mut self, delay_millis: i64) -> Result<(), Self::Error>;

    /// Cancela el reintento pendiente.
    fn cancel_retry(&mut self) -> Result<(), Self::Error>;

    /// Publica un cambio de estado verificado.
    fn on_state_changed(
        &mut self,
        state: i32,
        cause: &[u16],
        generation: i64,
    ) -> Result<(), Self::Error>;

    /// Fuente uniforme en [0, 1) de la espera exponencial: el `DoubleSupplier`
    /// que en Java recibe `Backoff`. En Rust el controlador es dueño de su
    /// [`Backoff`] y pide aquí el número aleatorio, en el mismo momento que
    /// Java (después de contar el fallo).
    fn random(&mut self) -> Result<f64, Self::Error>;
}

/// Máquina de estados del túnel. Ver el módulo.
#[derive(Debug)]
pub struct TunnelController {
    requested_mode: Cell<i32>,
    state: Cell<i32>,
    cause: RefCell<JavaString>,
    /// Causa del último fallo; se mantiene durante los reintentos (NET-05).
    last_failure: RefCell<JavaString>,
    generation: Cell<i64>,
    engine_handle: Cell<i64>,
    network_available: Cell<bool>,
    late_events: Cell<i64>,
    backoff: Cell<Backoff>,
}

impl Default for TunnelController {
    fn default() -> Self {
        Self::new()
    }
}

impl TunnelController {
    /// Controlador nuevo: modo BLOCK, estado BLOCKED, causa «inicio».
    pub fn new() -> TunnelController {
        TunnelController {
            requested_mode: Cell::new(MODE_BLOCK),
            state: Cell::new(STATE_BLOCKED),
            cause: RefCell::new(utf16("inicio")),
            last_failure: RefCell::new(Vec::new()),
            generation: Cell::new(0),
            engine_handle: Cell::new(0),
            network_available: Cell::new(false),
            late_events: Cell::new(0),
            backoff: Cell::new(Backoff::new()),
        }
    }

    /// Modo pedido.
    pub fn requested_mode(&self) -> i32 {
        self.requested_mode.get()
    }

    /// Estado verificado.
    pub fn state(&self) -> i32 {
        self.state.get()
    }

    /// Causa del estado.
    pub fn cause(&self) -> JavaString {
        self.cause.borrow().clone()
    }

    /// Último fallo desde el último READY o cambio de modo; vacío si no hubo.
    pub fn last_failure(&self) -> JavaString {
        self.last_failure.borrow().clone()
    }

    /// Generación vigente.
    pub fn generation(&self) -> i64 {
        self.generation.get()
    }

    /// Eventos descartados por pertenecer a otra generación o llegar sin motor.
    pub fn late_events(&self) -> i64 {
        self.late_events.get()
    }

    /// Identificador del motor en marcha (0 = ninguno).
    pub fn engine_handle(&self) -> i64 {
        self.engine_handle.get()
    }

    /// Fallos consecutivos de la espera exponencial (solo diagnóstico).
    pub fn backoff_attempts(&self) -> i32 {
        self.backoff.get().attempts()
    }

    /// Arranque del servicio: bloqueo inmediato y modo guardado.
    pub fn start<E: Env>(
        &self,
        env: &mut E,
        saved_mode: i32,
        network_up: bool,
    ) -> Result<(), E::Error> {
        self.requested_mode.set(sanitize(saved_mode));
        self.network_available.set(network_up);
        self.block(env, utf16("inicio"))?;
        self.connect(env)
    }

    /// Cambio de modo por acción explícita del usuario (consentimiento ya validado).
    pub fn set_mode<E: Env>(&self, env: &mut E, mode: i32) -> Result<(), E::Error> {
        self.requested_mode.set(sanitize(mode));
        self.reset_backoff();
        self.last_failure.replace(Vec::new());
        self.block(env, utf16("cambio de modo"))?;
        self.connect(env)
    }

    /// Vuelve a haber red.
    pub fn on_network_available<E: Env>(&self, env: &mut E) -> Result<(), E::Error> {
        self.network_available.set(true);
        if self.state.get() == STATE_BLOCKED {
            self.reset_backoff();
            self.connect(env)?;
        }
        Ok(())
    }

    /// Se perdió la red.
    pub fn on_network_lost<E: Env>(&self, env: &mut E) -> Result<(), E::Error> {
        self.network_available.set(false);
        self.block(env, utf16("sin red"))
    }

    /// La red subyacente cambió (otra red, otra SIM, otra familia IP).
    pub fn on_network_changed<E: Env>(&self, env: &mut E) -> Result<(), E::Error> {
        self.block(env, utf16("cambio de red"))?;
        self.connect(env)
    }

    /// El sistema revocó la VPN o el servicio se detiene.
    pub fn on_revoked<E: Env>(&self, env: &mut E) -> Result<(), E::Error> {
        env.cancel_retry()?;
        self.block(env, utf16("revocada"))
    }

    /// Reintento programado por la espera exponencial.
    pub fn on_retry<E: Env>(&self, env: &mut E) -> Result<(), E::Error> {
        if self.state.get() == STATE_BLOCKED {
            self.connect(env)?;
        }
        Ok(())
    }

    /// Evento del motor. Los de generaciones anteriores se descartan.
    /// `engine_cause` es `None` cuando Java pasa `null`.
    pub fn on_engine_state<E: Env>(
        &self,
        env: &mut E,
        event_generation: i64,
        engine_state: i32,
        engine_cause: Option<&[u16]>,
    ) -> Result<(), E::Error> {
        if event_generation != self.generation.get() || self.engine_handle.get() == 0 {
            self.late_events.set(self.late_events.get().wrapping_add(1));
            return Ok(());
        }
        let c: JavaString = engine_cause.map(<[u16]>::to_vec).unwrap_or_default();
        match engine_state {
            STATE_CONNECTING | STATE_VERIFYING => self.set_state(env, engine_state, c),
            STATE_READY_TOR => {
                if self.requested_mode.get() == MODE_TOR {
                    self.reset_backoff();
                    self.last_failure.replace(Vec::new());
                    self.set_state(env, STATE_READY_TOR, c)
                } else {
                    self.fail_and_retry(env, utf16("modo inesperado"))
                }
            }
            STATE_READY_VPN => {
                if self.requested_mode.get() == MODE_VPN {
                    self.reset_backoff();
                    self.last_failure.replace(Vec::new());
                    self.set_state(env, STATE_READY_VPN, c)
                } else {
                    self.fail_and_retry(env, utf16("modo inesperado"))
                }
            }
            // STATE_BLOCKED y cualquier código desconocido.
            _ => {
                let why = if c.is_empty() {
                    utf16("fallo del motor")
                } else {
                    c
                };
                self.fail_and_retry(env, why)
            }
        }
    }

    /// El proceso del motor murió o la instancia nativa falló.
    pub fn on_engine_died<E: Env>(&self, env: &mut E) -> Result<(), E::Error> {
        self.fail_and_retry(env, utf16("motor detenido"))
    }

    fn reset_backoff(&self) {
        let mut b = self.backoff.get();
        b.reset();
        self.backoff.set(b);
    }

    fn connect<E: Env>(&self, env: &mut E) -> Result<(), E::Error> {
        env.cancel_retry()?;
        let requested = self.requested_mode.get();
        if requested == MODE_BLOCK {
            return self.set_state(env, STATE_BLOCKED, utf16("bloqueo elegido"));
        }
        if requested == MODE_LOCAL {
            return self.set_state(env, STATE_LOCAL_ONLY, utf16("solo malla"));
        }
        if !self.network_available.get() {
            return self.set_state(env, STATE_BLOCKED, utf16("sin red"));
        }
        let next = self.generation.get().wrapping_add(1);
        let config = env.engine_config(self.requested_mode.get(), next)?;
        let Some(config) = config else {
            self.generation.set(next);
            let why = env.no_config_cause()?;
            return self.set_state(env, STATE_BLOCKED, why);
        };
        self.generation.set(next);
        if !env.establish_tun(self.requested_mode.get())? {
            env.establish_tun(MODE_BLOCK)?;
            return self.fail_and_retry(env, utf16("interfaz no disponible"));
        }
        let handle = env.start_engine(&config, self.generation.get())?;
        if handle <= 0 {
            env.establish_tun(MODE_BLOCK)?;
            return self.fail_and_retry(env, utf16("motor no disponible"));
        }
        self.engine_handle.set(handle);
        self.set_state(env, STATE_CONNECTING, utf16("arrancando"))
    }

    /// Detiene el motor e instala la interfaz de bloqueo antes de cualquier ruta nueva.
    fn block<E: Env>(&self, env: &mut E, why: JavaString) -> Result<(), E::Error> {
        if self.engine_handle.get() != 0 {
            let h = self.engine_handle.get();
            self.engine_handle.set(0);
            env.stop_engine(h)?;
        }
        env.establish_tun(MODE_BLOCK)?;
        self.set_state(env, STATE_BLOCKED, why)
    }

    fn fail_and_retry<E: Env>(&self, env: &mut E, why: JavaString) -> Result<(), E::Error> {
        self.last_failure.replace(why.clone());
        self.block(env, why)?;
        let requested = self.requested_mode.get();
        if (requested == MODE_TOR || requested == MODE_VPN) && self.network_available.get() {
            // Java: backoff.nextDelayMillis() cuenta el fallo y después pide el
            // número aleatorio; una lectura reentrante ya ve el fallo contado.
            let mut b = self.backoff.get();
            let base = b.begin_attempt();
            self.backoff.set(b);
            let r = env.random()?;
            env.schedule_retry(Backoff::delay_for(base, r))?;
        }
        Ok(())
    }

    fn set_state<E: Env>(
        &self,
        env: &mut E,
        new_state: i32,
        new_cause: JavaString,
    ) -> Result<(), E::Error> {
        let changed = new_state != self.state.get() || *self.cause.borrow() != new_cause;
        self.state.set(new_state);
        self.cause.replace(new_cause);
        if changed {
            let cause = self.cause.borrow().clone();
            env.on_state_changed(self.state.get(), &cause, self.generation.get())?;
        }
        Ok(())
    }
}

fn sanitize(mode: i32) -> i32 {
    match mode {
        MODE_TOR | MODE_VPN | MODE_LOCAL => mode,
        _ => MODE_BLOCK,
    }
}

#[cfg(test)]
mod tests {
    //! Casos de `TunnelControllerTest.java`, uno a uno.
    use super::*;
    use crate::jlang::lossy;

    /// Doble del servicio que registra el orden de operaciones.
    struct FakeEnv {
        log: Vec<String>,
        configured: bool,
        tun_ok: bool,
        next_handle: i64,
        running: i64,
        retry_delay: Option<i64>,
        tun_mode: i32,
    }

    impl FakeEnv {
        fn new() -> FakeEnv {
            FakeEnv {
                log: Vec::new(),
                configured: true,
                tun_ok: true,
                next_handle: 1,
                running: 0,
                retry_delay: None,
                tun_mode: -1,
            }
        }
    }

    impl Env for FakeEnv {
        type Config = String;
        type Error = String;

        fn establish_tun(&mut self, mode: i32) -> Result<bool, String> {
            self.log.push(format!("tun:{mode}"));
            if mode != MODE_BLOCK && !self.tun_ok {
                return Ok(false);
            }
            self.tun_mode = mode;
            Ok(true)
        }
        fn engine_config(&mut self, _mode: i32, generation: i64) -> Result<Option<String>, String> {
            Ok(self
                .configured
                .then(|| format!("{{\"generation\":{generation}}}")))
        }
        fn no_config_cause(&mut self) -> Result<JavaString, String> {
            Ok(utf16(NO_CONFIG))
        }
        fn start_engine(&mut self, _config: &String, generation: i64) -> Result<i64, String> {
            if self.running != 0 {
                return Err("solo un motor a la vez".into());
            }
            self.running = self.next_handle;
            self.next_handle += 1;
            self.log.push(format!("start:{generation}"));
            Ok(self.running)
        }
        fn stop_engine(&mut self, handle: i64) -> Result<(), String> {
            if handle != self.running {
                return Err(format!("parada de {handle} con {} en marcha", self.running));
            }
            self.running = 0;
            self.log.push("stop".into());
            Ok(())
        }
        fn schedule_retry(&mut self, delay_millis: i64) -> Result<(), String> {
            self.retry_delay = Some(delay_millis);
            Ok(())
        }
        fn cancel_retry(&mut self) -> Result<(), String> {
            self.retry_delay = None;
            Ok(())
        }
        fn on_state_changed(
            &mut self,
            state: i32,
            _cause: &[u16],
            _generation: i64,
        ) -> Result<(), String> {
            self.log.push(format!("state:{state}"));
            Ok(())
        }
        fn random(&mut self) -> Result<f64, String> {
            Ok(0.5)
        }
    }

    fn setup() -> (FakeEnv, TunnelController) {
        (FakeEnv::new(), TunnelController::new())
    }

    fn cause(c: &TunnelController) -> String {
        lossy(&c.cause())
    }

    fn last_failure(c: &TunnelController) -> String {
        lossy(&c.last_failure())
    }

    fn ev(c: &TunnelController, env: &mut FakeEnv, generation: i64, state: i32, why: &str) {
        c.on_engine_state(env, generation, state, Some(&utf16(why)))
            .unwrap();
    }

    #[test]
    fn starts_blocked_without_saved_mode() {
        let (mut env, c) = setup();
        c.start(&mut env, MODE_BLOCK, true).unwrap();
        assert_eq!(c.state(), STATE_BLOCKED);
        assert_eq!(env.running, 0);
        assert_eq!(env.tun_mode, MODE_BLOCK);
    }

    #[test]
    fn no_network_stays_blocked() {
        let (mut env, c) = setup();
        c.start(&mut env, MODE_TOR, false).unwrap();
        assert_eq!(c.state(), STATE_BLOCKED);
        assert_eq!(env.running, 0);
        c.on_network_available(&mut env).unwrap();
        assert_eq!(c.state(), STATE_CONNECTING);
    }

    #[test]
    fn ready_only_from_current_generation() {
        let (mut env, c) = setup();
        c.start(&mut env, MODE_TOR, true).unwrap();
        let g1 = c.generation();
        c.on_network_changed(&mut env).unwrap();
        let g2 = c.generation();
        assert!(g2 > g1);
        ev(&c, &mut env, g1, STATE_READY_TOR, "tardío");
        assert_eq!(c.state(), STATE_CONNECTING);
        assert_eq!(c.late_events(), 1);
        ev(&c, &mut env, g2, STATE_READY_TOR, "ok");
        assert_eq!(c.state(), STATE_READY_TOR);
    }

    #[test]
    fn no_silent_mode_switch() {
        let (mut env, c) = setup();
        c.start(&mut env, MODE_TOR, true).unwrap();
        ev(&c, &mut env, c.generation(), STATE_READY_VPN, "?");
        assert_eq!(c.state(), STATE_BLOCKED);
        assert_eq!(env.running, 0);
        assert_eq!(c.requested_mode(), MODE_TOR);
    }

    #[test]
    fn block_before_replacing_routes() {
        let (mut env, c) = setup();
        c.start(&mut env, MODE_VPN, true).unwrap();
        ev(&c, &mut env, c.generation(), STATE_READY_VPN, "ok");
        env.log.clear();
        c.on_network_changed(&mut env).unwrap();
        assert_eq!(env.log[0], "stop");
        assert_eq!(env.log[1], format!("tun:{MODE_BLOCK}"));
        let vpn = env
            .log
            .iter()
            .position(|l| *l == format!("tun:{MODE_VPN}"))
            .unwrap();
        assert!(vpn > 1);
    }

    #[test]
    fn engine_failure_blocks_and_retries_with_backoff() {
        let (mut env, c) = setup();
        c.start(&mut env, MODE_VPN, true).unwrap();
        ev(&c, &mut env, c.generation(), STATE_BLOCKED, "handshake");
        assert_eq!(c.state(), STATE_BLOCKED);
        assert_eq!(env.running, 0);
        assert_eq!(env.retry_delay, Some(1000));
        c.on_retry(&mut env).unwrap();
        c.on_engine_died(&mut env).unwrap();
        assert_eq!(env.retry_delay, Some(2000));
        c.on_retry(&mut env).unwrap();
        assert_eq!(c.state(), STATE_CONNECTING);
    }

    #[test]
    fn network_lost_blocks_without_retry() {
        let (mut env, c) = setup();
        c.start(&mut env, MODE_TOR, true).unwrap();
        ev(&c, &mut env, c.generation(), STATE_READY_TOR, "ok");
        c.on_network_lost(&mut env).unwrap();
        assert_eq!(c.state(), STATE_BLOCKED);
        assert_eq!(env.running, 0);
        assert_eq!(env.retry_delay, None);
    }

    #[test]
    fn unconfigured_transport_stays_blocked() {
        let (mut env, c) = setup();
        env.configured = false;
        c.start(&mut env, MODE_VPN, true).unwrap();
        assert_eq!(c.state(), STATE_BLOCKED);
        assert_eq!(cause(&c), "sin configuración");
        assert_eq!(env.running, 0);
    }

    #[test]
    fn tun_failure_falls_back_to_block() {
        let (mut env, c) = setup();
        env.tun_ok = false;
        c.start(&mut env, MODE_VPN, true).unwrap();
        assert_eq!(c.state(), STATE_BLOCKED);
        assert_eq!(env.tun_mode, MODE_BLOCK);
        assert_eq!(env.running, 0);
    }

    #[test]
    fn revoke_stops_everything() {
        let (mut env, c) = setup();
        c.start(&mut env, MODE_TOR, true).unwrap();
        c.on_revoked(&mut env).unwrap();
        assert_eq!(c.state(), STATE_BLOCKED);
        assert_eq!(env.running, 0);
        ev(&c, &mut env, c.generation(), STATE_READY_TOR, "ok");
        assert_eq!(c.state(), STATE_BLOCKED);
    }

    #[test]
    fn local_only_has_no_engine() {
        let (mut env, c) = setup();
        c.start(&mut env, MODE_LOCAL, true).unwrap();
        assert_eq!(c.state(), STATE_LOCAL_ONLY);
        assert_eq!(env.running, 0);
        assert_eq!(env.tun_mode, MODE_BLOCK);
    }

    #[test]
    fn invalid_mode_is_block() {
        let (mut env, c) = setup();
        c.start(&mut env, 42, true).unwrap();
        assert_eq!(c.requested_mode(), MODE_BLOCK);
        assert_eq!(env.running, 0);
    }

    #[test]
    fn thirty_network_toggles_never_leave_engine_running_unverified() {
        let (mut env, c) = setup();
        c.start(&mut env, MODE_VPN, true).unwrap();
        for _ in 0..30 {
            c.on_network_lost(&mut env).unwrap();
            assert_eq!(c.state(), STATE_BLOCKED);
            assert_eq!(env.running, 0);
            c.on_network_available(&mut env).unwrap();
            assert_eq!(c.state(), STATE_CONNECTING);
        }
    }

    #[test]
    fn last_failure_survives_retries_until_ready_or_mode_change() {
        let (mut env, c) = setup();
        c.start(&mut env, MODE_TOR, true).unwrap();
        assert_eq!(last_failure(&c), "");
        let g = c.generation();
        ev(&c, &mut env, g, STATE_BLOCKED, "bootstrap-timeout");
        assert_eq!(last_failure(&c), "bootstrap-timeout");
        assert_eq!(cause(&c), "bootstrap-timeout");
        c.on_retry(&mut env).unwrap();
        assert_eq!(c.state(), STATE_CONNECTING);
        assert_eq!(last_failure(&c), "bootstrap-timeout");
        ev(
            &c,
            &mut env,
            c.generation(),
            STATE_CONNECTING,
            "bootstrap 10%",
        );
        assert_eq!(last_failure(&c), "bootstrap-timeout");
        ev(&c, &mut env, c.generation(), STATE_READY_TOR, "verified");
        assert_eq!(last_failure(&c), "");
        ev(
            &c,
            &mut env,
            c.generation(),
            STATE_BLOCKED,
            "verify-timeout",
        );
        assert_eq!(last_failure(&c), "verify-timeout");
        c.set_mode(&mut env, MODE_VPN).unwrap();
        assert_eq!(last_failure(&c), "");
    }

    #[test]
    fn late_events_do_not_touch_last_failure() {
        let (mut env, c) = setup();
        c.start(&mut env, MODE_TOR, true).unwrap();
        let old = c.generation();
        c.on_network_changed(&mut env).unwrap();
        ev(&c, &mut env, old, STATE_BLOCKED, "bootstrap-failed");
        assert_eq!(last_failure(&c), "");
    }

    #[test]
    fn null_or_empty_engine_cause_is_engine_failure() {
        let (mut env, c) = setup();
        c.start(&mut env, MODE_TOR, true).unwrap();
        c.on_engine_state(&mut env, c.generation(), 99, None)
            .unwrap();
        assert_eq!(cause(&c), "fallo del motor");
        assert_eq!(c.state(), STATE_BLOCKED);
    }

    #[test]
    fn env_error_stops_at_the_same_point_as_a_java_exception() {
        // stopEngine falla: el identificador ya se borró y no se instala la TUN de bloqueo.
        let (mut env, c) = setup();
        c.start(&mut env, MODE_TOR, true).unwrap();
        env.running = 77;
        env.log.clear();
        assert!(c.on_network_lost(&mut env).is_err());
        assert_eq!(c.engine_handle(), 0);
        assert!(env.log.is_empty());
        assert_eq!(c.state(), STATE_CONNECTING);
    }

    #[test]
    fn generation_and_late_events_wrap_like_java_long() {
        let (mut env, c) = setup();
        c.generation.set(i64::MAX);
        c.late_events.set(i64::MAX);
        c.start(&mut env, MODE_VPN, true).unwrap();
        assert_eq!(c.generation(), i64::MIN);
        ev(&c, &mut env, 5, STATE_READY_VPN, "tardío");
        assert_eq!(c.late_events(), i64::MIN);
    }
}
