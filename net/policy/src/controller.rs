//! Máquina de estados del motor y control de generaciones (§4, §5, NET-08).
//!
//! Cada cambio de modo crea una generación nueva que empieza en BLOCKED. Un
//! evento solo se aplica si pertenece a la generación vigente: una
//! confirmación tardía del túnel anterior nunca puede activar READY.

use crate::mode::{Mode, Proto, Route, State};
use crate::route::route;

/// Número de generación de política. Crece con cada cambio de modo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Generation(pub u64);

impl Generation {
    /// Generación siguiente (satura en `u64::MAX`).
    pub const fn next(self) -> Generation {
        Generation(self.0.saturating_add(1))
    }
}

/// Resultado de un evento aceptado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transition {
    /// El estado cambió.
    Changed {
        /// Estado anterior.
        from: State,
        /// Estado nuevo.
        to: State,
    },
    /// Mismo estado (por ejemplo, progreso de arranque); solo cambia la causa.
    Unchanged(State),
}

/// Motivo por el que se descartó un evento.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rejected {
    /// El evento pertenece a otra generación (NET-08).
    StaleGeneration {
        /// Generación vigente.
        current: Generation,
        /// Generación del evento.
        event: Generation,
    },
    /// La transición no está en la tabla de §5.
    NotAllowed {
        /// Estado actual.
        from: State,
        /// Estado pedido.
        to: State,
    },
    /// Se intentó una generación que no es posterior a la vigente.
    NotNewer {
        /// Generación vigente.
        current: Generation,
        /// Generación propuesta.
        proposed: Generation,
    },
}

/// Estado verificado de una instancia del motor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Controller {
    generation: Generation,
    mode: Mode,
    state: State,
}

impl Controller {
    /// Controlador nuevo en BLOCKED para la generación y modo indicados.
    pub const fn new(generation: Generation, mode: Mode) -> Controller {
        Controller {
            generation,
            mode,
            state: State::Blocked,
        }
    }

    /// Generación vigente.
    pub const fn generation(&self) -> Generation {
        self.generation
    }

    /// Modo solicitado en la generación vigente.
    pub const fn mode(&self) -> Mode {
        self.mode
    }

    /// Estado actual.
    pub const fn state(&self) -> State {
        self.state
    }

    /// `setMode`: abre una generación nueva en BLOCKED y la devuelve.
    pub fn new_generation(&mut self, mode: Mode) -> Generation {
        self.generation = self.generation.next();
        self.mode = mode;
        self.state = State::Blocked;
        self.generation
    }

    /// Adopta una generación concreta, solo si es posterior a la vigente.
    pub fn adopt_generation(&mut self, generation: Generation, mode: Mode) -> Result<(), Rejected> {
        if generation <= self.generation {
            return Err(Rejected::NotNewer {
                current: self.generation,
                proposed: generation,
            });
        }
        self.generation = generation;
        self.mode = mode;
        self.state = State::Blocked;
        Ok(())
    }

    /// Aplica un evento de estado de la generación `generation`.
    ///
    /// Los eventos de otras generaciones se rechazan sin modificar nada.
    pub fn apply(&mut self, generation: Generation, to: State) -> Result<Transition, Rejected> {
        if generation != self.generation {
            return Err(Rejected::StaleGeneration {
                current: self.generation,
                event: generation,
            });
        }
        let from = self.state;
        if !Self::is_allowed(self.mode, from, to) {
            return Err(Rejected::NotAllowed { from, to });
        }
        self.state = to;
        if from == to {
            Ok(Transition::Unchanged(to))
        } else {
            Ok(Transition::Changed { from, to })
        }
    }

    /// Tabla de transiciones permitidas (§5).
    ///
    /// - Cualquier estado puede volver a BLOCKED (fallo, cambio de red).
    /// - BLOCKED → CONNECTING → VERIFYING → READY_{TOR,VPN}, y el READY debe
    ///   coincidir con el modo solicitado.
    /// - BLOCKED ⇄ LOCAL_ONLY; LOCAL_ONLY → CONNECTING.
    /// - Repetir el estado actual se acepta (actualiza la causa).
    pub fn is_allowed(mode: Mode, from: State, to: State) -> bool {
        use State::*;
        if to == Blocked || from == to {
            return true;
        }
        match (from, to) {
            (Blocked | LocalOnly, Connecting) => mode != Mode::Block,
            (Blocked, LocalOnly) => true,
            (Connecting, Verifying) => true,
            (Verifying, ReadyTor) => mode == Mode::Tor,
            (Verifying, ReadyVpn) => mode == Mode::Vpn,
            _ => false,
        }
    }

    /// Decisión de encaminamiento con el estado actual.
    pub fn route(&self, proto: Proto) -> Route {
        route(
            self.mode,
            self.state.active_mode(),
            self.state.is_ready(),
            proto,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [State; 6] = [
        State::Blocked,
        State::Connecting,
        State::Verifying,
        State::ReadyTor,
        State::ReadyVpn,
        State::LocalOnly,
    ];

    fn ready_path(c: &mut Controller, g: Generation, ready: State) {
        assert!(c.apply(g, State::Connecting).is_ok());
        assert!(c.apply(g, State::Verifying).is_ok());
        assert_eq!(
            c.apply(g, ready),
            Ok(Transition::Changed {
                from: State::Verifying,
                to: ready
            })
        );
    }

    #[test]
    fn starts_blocked_and_reaches_ready_in_order() {
        let g = Generation(7);
        let mut c = Controller::new(g, Mode::Vpn);
        assert_eq!(c.state(), State::Blocked);
        assert_eq!(c.route(Proto::Tcp), Route::Block);
        ready_path(&mut c, g, State::ReadyVpn);
        assert_eq!(c.route(Proto::Udp), Route::Vpn);
    }

    #[test]
    fn cannot_skip_verification() {
        let g = Generation(1);
        let mut c = Controller::new(g, Mode::Tor);
        assert_eq!(
            c.apply(g, State::ReadyTor),
            Err(Rejected::NotAllowed {
                from: State::Blocked,
                to: State::ReadyTor
            })
        );
        c.apply(g, State::Connecting).unwrap();
        assert!(c.apply(g, State::ReadyTor).is_err());
        assert_eq!(c.state(), State::Connecting);
        assert_eq!(c.route(Proto::Tcp), Route::Block);
    }

    #[test]
    fn ready_must_match_requested_mode() {
        let g = Generation(1);
        let mut c = Controller::new(g, Mode::Tor);
        c.apply(g, State::Connecting).unwrap();
        c.apply(g, State::Verifying).unwrap();
        assert!(c.apply(g, State::ReadyVpn).is_err());
        assert_eq!(c.state(), State::Verifying);
    }

    #[test]
    fn block_mode_never_connects() {
        let g = Generation(1);
        let mut c = Controller::new(g, Mode::Block);
        assert!(c.apply(g, State::Connecting).is_err());
        assert_eq!(c.state(), State::Blocked);
    }

    #[test]
    fn any_failure_returns_to_blocked() {
        for (mode, ready) in [(Mode::Tor, State::ReadyTor), (Mode::Vpn, State::ReadyVpn)] {
            let g = Generation(3);
            let mut c = Controller::new(g, mode);
            assert!(c.apply(g, State::Blocked).is_ok());
            c.apply(g, State::Connecting).unwrap();
            assert!(c.apply(g, State::Blocked).is_ok());
            c.apply(g, State::Connecting).unwrap();
            c.apply(g, State::Verifying).unwrap();
            assert!(c.apply(g, State::Blocked).is_ok());
            ready_path(&mut c, g, ready);
            assert_eq!(
                c.apply(g, State::Blocked),
                Ok(Transition::Changed {
                    from: ready,
                    to: State::Blocked
                })
            );
            assert_eq!(c.route(Proto::Tcp), Route::Block);
        }
    }

    #[test]
    fn ready_cannot_go_back_to_connecting_without_blocking() {
        let g = Generation(1);
        let mut c = Controller::new(g, Mode::Vpn);
        ready_path(&mut c, g, State::ReadyVpn);
        assert!(c.apply(g, State::Connecting).is_err());
        assert!(c.apply(g, State::Verifying).is_err());
        assert_eq!(c.state(), State::ReadyVpn);
    }

    #[test]
    fn repeated_state_is_unchanged() {
        let g = Generation(1);
        let mut c = Controller::new(g, Mode::Tor);
        c.apply(g, State::Connecting).unwrap();
        assert_eq!(
            c.apply(g, State::Connecting),
            Ok(Transition::Unchanged(State::Connecting))
        );
    }

    /// NET-08: un READY tardío de la generación anterior se ignora.
    #[test]
    fn late_ready_from_previous_generation_is_ignored() {
        let mut c = Controller::new(Generation(0), Mode::Block);
        let old = c.new_generation(Mode::Vpn);
        c.apply(old, State::Connecting).unwrap();
        c.apply(old, State::Verifying).unwrap();
        // El usuario cambia a Tor mientras la verificación VPN sigue en curso.
        let new = c.new_generation(Mode::Tor);
        assert!(new > old);
        assert_eq!(c.state(), State::Blocked);
        // Llega la confirmación tardía del túnel VPN.
        assert_eq!(
            c.apply(old, State::ReadyVpn),
            Err(Rejected::StaleGeneration {
                current: new,
                event: old
            })
        );
        // Ni siquiera un BLOCKED antiguo altera la generación vigente.
        assert!(c.apply(old, State::Blocked).is_err());
        assert_eq!(c.state(), State::Blocked);
        assert_eq!(c.route(Proto::Tcp), Route::Block);
        // La generación vigente sigue su curso normal.
        ready_path(&mut c, new, State::ReadyTor);
    }

    #[test]
    fn future_generation_events_are_also_rejected() {
        let mut c = Controller::new(Generation(5), Mode::Tor);
        assert!(matches!(
            c.apply(Generation(6), State::Connecting),
            Err(Rejected::StaleGeneration { .. })
        ));
    }

    #[test]
    fn adopt_generation_only_moves_forward() {
        let mut c = Controller::new(Generation(5), Mode::Tor);
        assert!(c.adopt_generation(Generation(5), Mode::Vpn).is_err());
        assert!(c.adopt_generation(Generation(4), Mode::Vpn).is_err());
        assert_eq!(c.mode(), Mode::Tor);
        c.adopt_generation(Generation(9), Mode::Vpn).unwrap();
        assert_eq!(c.generation(), Generation(9));
        assert_eq!(c.state(), State::Blocked);
    }

    #[test]
    fn generation_saturates() {
        assert_eq!(Generation(u64::MAX).next(), Generation(u64::MAX));
    }

    /// Recorrido exhaustivo: ningún camino alcanza READY sin VERIFYING previo,
    /// y READY siempre coincide con el modo solicitado.
    #[test]
    fn exhaustive_table_invariants() {
        for mode in [Mode::Block, Mode::Tor, Mode::Vpn] {
            for from in ALL {
                for to in ALL {
                    let ok = Controller::is_allowed(mode, from, to);
                    if to.is_ready() && from != to {
                        assert_eq!(ok, from == State::Verifying && to.active_mode() == mode);
                    }
                    if to == State::Blocked {
                        assert!(ok);
                    }
                    if mode == Mode::Block && to == State::Connecting && from != to {
                        assert!(!ok);
                    }
                }
            }
        }
    }
}
