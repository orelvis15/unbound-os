//! APP-1 (Parte II §25): estado de Unbound en solo lectura.
//!
//! Prueba decisiva: el indicador nunca muestra protección tras una
//! desconexión. Reglas:
//!
//! - Solo se muestra «Protegido» con una instantánea de la vinculación vigente.
//! - Al perder la vinculación (muerte del servicio, desvinculación o fallo al
//!   vincular) la pantalla pasa a «Sin verificar» enseguida.
//! - Cada vinculación tiene una época creciente. Un evento de una época ya
//!   perdida o anterior a la última vista es atrasado y se descarta: no puede
//!   devolver «Protegido».
//! - El estado verificado nunca se guarda: tras rotar o tras la muerte del
//!   proceso se vuelve a «Sin verificar» hasta la siguiente instantánea.
//!
//! Los textos son los de la app Java (`apps/settings`), comprobados uno a uno.

pub mod status;

use unbound_ui::{App, Ctx, Modifier, PlatformEvent, Subscription, TextStyle, Ui};

use status::{Event, TunnelStatus};

/// Fuente de la plataforma con el estado del túnel.
pub const SOURCE: &str = "unbound.tunnel.status";

pub const UNVERIFIED: &str = "Sin verificar";
/// `R.string.tunnel_missing` de la app Java.
pub const TUNNEL_MISSING: &str = "El servicio de túnel no está disponible.";
pub const WAITING: &str = "Conectando con el servicio de túnel…";
pub const ISOLATION_YES: &str = "Circuitos Tor separados por aplicación.";
pub const ISOLATION_NO: &str = "Sin separación fiable de circuitos por aplicación.";
pub const NO_ENGINE: &str = "El motor de red no está instalado: el tráfico permanece bloqueado.";
pub const NO_LOCKDOWN: &str = "El sistema no está bloqueando conexiones sin VPN. Actívalo en Ajustes → Red → VPN → Unbound: «VPN siempre activa» y «Bloquear conexiones sin VPN».";

#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Platform(PlatformEvent),
}

/// Qué sabe la pantalla del túnel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    /// Aún no llegó nada de la fuente.
    Waiting,
    /// Instantánea de la vinculación vigente.
    Verified { epoch: u32, status: TunnelStatus },
    /// Se perdió la vinculación: lo mostrado no está comprobado.
    Unverified,
}

#[derive(Debug)]
pub struct Settings {
    pub link: Link,
    /// Épocas menores que esta son atrasadas.
    pub floor: u32,
    /// Eventos descartados por atrasados o ilegibles (diagnóstico).
    pub stale: u64,
}

impl Settings {
    fn apply(&mut self, ev: PlatformEvent) {
        match ev {
            PlatformEvent::Lost => self.link = Link::Unverified,
            PlatformEvent::Data(bytes) => match status::decode(&bytes) {
                Ok(Event::Lost { epoch }) => {
                    self.floor = self.floor.max(epoch.saturating_add(1));
                    self.link = Link::Unverified;
                }
                Ok(Event::Status { epoch, status }) => {
                    if epoch < self.floor {
                        self.stale += 1;
                        return;
                    }
                    if let Link::Verified { epoch: current, .. } = &self.link
                        && epoch < *current
                    {
                        self.stale += 1;
                        return;
                    }
                    self.floor = epoch;
                    self.link = Link::Verified { epoch, status };
                }
                // Formato desconocido: no se puede afirmar nada.
                Err(_) => {
                    self.stale += 1;
                    self.link = Link::Unverified;
                }
            },
        }
    }

    /// Lo que anuncia el indicador.
    pub fn headline(&self) -> &'static str {
        match &self.link {
            Link::Verified { status, .. } => status::label(status.state),
            _ => UNVERIFIED,
        }
    }
}

impl App for Settings {
    type Msg = Msg;

    fn init(_saved: Option<&[u8]>, _ctx: &mut Ctx<Msg>) -> Self {
        // Nada verificado sobrevive a la recreación.
        Settings {
            link: Link::Waiting,
            floor: 0,
            stale: 0,
        }
    }

    fn update(&mut self, msg: Msg, _ctx: &mut Ctx<Msg>) {
        match msg {
            Msg::Platform(ev) => self.apply(ev),
        }
    }

    fn view(&self, ui: &mut Ui<Msg>) {
        ui.vertical_scroll("screen", |ui| {
            ui.text("app", "Unbound")
                .style(TextStyle::Headline)
                .heading()
                .test_tag("app");
            ui.text("status-title", "Estado")
                .style(TextStyle::Title)
                .heading()
                .modifier(Modifier::new().padding_each(0.0, 24.0, 0.0, 8.0));
            ui.text("state", self.headline())
                .style(TextStyle::Title)
                .live_region()
                .test_tag("state");
            match &self.link {
                Link::Waiting => {
                    ui.text("cause", WAITING).test_tag("cause");
                }
                Link::Unverified => {
                    ui.text("cause", TUNNEL_MISSING).test_tag("cause");
                }
                Link::Verified { status: st, .. } => {
                    let cause =
                        status::describe_with_last_failure(st.state, &st.cause, &st.last_failure);
                    if !cause.is_empty() {
                        ui.text("cause", cause).test_tag("cause");
                    }
                    ui.text(
                        "counters",
                        format!(
                            "Recibido {} · Enviado {} · Descartado {} paquetes",
                            st.bytes_in_text, st.bytes_out_text, st.dropped_packets
                        ),
                    )
                    .style(TextStyle::BodySmall)
                    .test_tag("counters");
                    if st.state == status::STATE_READY_TOR {
                        ui.text(
                            "isolation",
                            if st.per_app_isolation {
                                ISOLATION_YES
                            } else {
                                ISOLATION_NO
                            },
                        )
                        .test_tag("isolation");
                    }
                    if !st.engine_available {
                        ui.text("warning", NO_ENGINE).test_tag("warning");
                    } else if !st.lockdown {
                        ui.text("warning", NO_LOCKDOWN).test_tag("warning");
                    }
                    ui.text("mode-title", "Modo")
                        .style(TextStyle::Title)
                        .heading()
                        .modifier(Modifier::new().padding_each(0.0, 24.0, 0.0, 8.0));
                    ui.text("mode", status::mode_name(st.requested_mode))
                        .test_tag("mode");
                }
            }
        })
        .modifier(Modifier::new().fill_max_size().padding(24.0))
        .arrangement(unbound_ui::Arrangement::SpacedBy(unbound_ui::dp(8.0)));
    }

    fn subscriptions(&self) -> Vec<Subscription<Msg>> {
        vec![Subscription::platform("tunnel", SOURCE, Vec::new(), |ev| {
            Some(Msg::Platform(ev))
        })]
    }
}

unbound_ui_android::export_app!(Settings);

#[cfg(test)]
mod tests {
    use super::status::tests::encode;
    use super::status::*;
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::Arc;
    use unbound_ui::{Executor, HostSink, Runtime};

    /// Proveedor falso de instantáneas (§25: primero el falso, luego el real).
    #[derive(Default)]
    struct Host {
        subs: Vec<(u64, String)>,
    }
    struct Sink(Rc<RefCell<Host>>);
    impl HostSink for Sink {
        fn apply(&mut self, _b: Vec<u8>) {}
        fn subscribe(&mut self, id: u64, source: &str, _args: &[u8]) {
            self.0.borrow_mut().subs.push((id, source.to_string()));
        }
        fn unsubscribe(&mut self, _id: u64) {}
    }
    struct NoExec;
    impl Executor for NoExec {
        fn execute(&self, _job: Box<dyn FnOnce() + Send>) {}
    }

    fn start() -> (Runtime<Settings>, u64) {
        let host = Rc::new(RefCell::new(Host::default()));
        let rt = Runtime::new(
            None,
            Box::new(Sink(host.clone())),
            Arc::new(NoExec),
            Arc::new(|| {}),
        );
        let (id, source) = host.borrow().subs[0].clone();
        assert_eq!(source, SOURCE);
        (rt, id)
    }

    fn ready_tor() -> TunnelStatus {
        TunnelStatus {
            requested_mode: MODE_TOR,
            state: STATE_READY_TOR,
            cause: "verified".into(),
            lockdown: true,
            engine_available: true,
            per_app_isolation: true,
            bytes_in_text: "12 kB".into(),
            bytes_out_text: "3,4 kB".into(),
            dropped_packets: 7,
            ..TunnelStatus::default()
        }
    }

    fn send(rt: &mut Runtime<Settings>, sub: u64, ev: Event) {
        rt.platform_event(sub, PlatformEvent::Data(encode(&ev)));
    }

    fn shown(rt: &Runtime<Settings>, tag: &str) -> Option<String> {
        rt.tree()
            .find_by_tag(tag)
            .and_then(|id| rt.tree().props(id))
            .map(|p| p.text.clone())
    }

    #[test]
    fn starts_unverified_and_shows_verified_snapshot() {
        let (mut rt, sub) = start();
        assert_eq!(shown(&rt, "state").as_deref(), Some(UNVERIFIED));
        assert_eq!(shown(&rt, "cause").as_deref(), Some(WAITING));
        send(
            &mut rt,
            sub,
            Event::Status {
                epoch: 1,
                status: ready_tor(),
            },
        );
        assert_eq!(shown(&rt, "state").as_deref(), Some("Protegido por Tor"));
        assert_eq!(
            shown(&rt, "cause").as_deref(),
            Some("Conexión comprobada. (verified)")
        );
        assert_eq!(
            shown(&rt, "counters").as_deref(),
            Some("Recibido 12 kB · Enviado 3,4 kB · Descartado 7 paquetes")
        );
        assert_eq!(shown(&rt, "isolation").as_deref(), Some(ISOLATION_YES));
        assert_eq!(shown(&rt, "warning"), None);
        assert_eq!(shown(&rt, "mode").as_deref(), Some("Tor (recomendado)"));
    }

    #[test]
    fn late_event_from_previous_binding_never_restores_protection() {
        // El caso de §25: vinculación 1 lista, se pierde; la 2 falla; llega
        // tarde un evento de la 1. Debe seguir «Sin verificar».
        let (mut rt, sub) = start();
        send(
            &mut rt,
            sub,
            Event::Status {
                epoch: 1,
                status: ready_tor(),
            },
        );
        send(&mut rt, sub, Event::Lost { epoch: 1 });
        assert_eq!(shown(&rt, "state").as_deref(), Some(UNVERIFIED));
        assert_eq!(shown(&rt, "cause").as_deref(), Some(TUNNEL_MISSING));
        assert_eq!(shown(&rt, "counters"), None, "sin cifras no verificadas");
        send(&mut rt, sub, Event::Lost { epoch: 2 });
        send(
            &mut rt,
            sub,
            Event::Status {
                epoch: 1,
                status: ready_tor(),
            },
        );
        send(
            &mut rt,
            sub,
            Event::Status {
                epoch: 2,
                status: ready_tor(),
            },
        );
        assert_eq!(shown(&rt, "state").as_deref(), Some(UNVERIFIED));
        assert_eq!(rt.app().stale, 2);
        // La vinculación 3 sí vale.
        let mut vpn = ready_tor();
        vpn.state = STATE_READY_VPN;
        send(
            &mut rt,
            sub,
            Event::Status {
                epoch: 3,
                status: vpn,
            },
        );
        assert_eq!(shown(&rt, "state").as_deref(), Some("Protegido por VPN"));
        assert_eq!(shown(&rt, "isolation"), None, "solo en modo Tor");
    }

    #[test]
    fn older_epoch_after_newer_snapshot_is_stale() {
        let (mut rt, sub) = start();
        let mut blocked = ready_tor();
        blocked.state = STATE_BLOCKED;
        blocked.cause = "bootstrap-timeout".into();
        send(
            &mut rt,
            sub,
            Event::Status {
                epoch: 5,
                status: blocked,
            },
        );
        send(
            &mut rt,
            sub,
            Event::Status {
                epoch: 4,
                status: ready_tor(),
            },
        );
        assert_eq!(shown(&rt, "state").as_deref(), Some("Bloqueado"));
        assert_eq!(rt.app().stale, 1);
    }

    #[test]
    fn source_failure_or_garbage_means_unverified() {
        let (mut rt, sub) = start();
        send(
            &mut rt,
            sub,
            Event::Status {
                epoch: 1,
                status: ready_tor(),
            },
        );
        rt.platform_event(sub, PlatformEvent::Lost);
        assert_eq!(shown(&rt, "state").as_deref(), Some(UNVERIFIED));
        send(
            &mut rt,
            sub,
            Event::Status {
                epoch: 1,
                status: ready_tor(),
            },
        );
        assert_eq!(shown(&rt, "state").as_deref(), Some("Protegido por Tor"));
        rt.platform_event(sub, PlatformEvent::Data(vec![9, 9, 9]));
        assert_eq!(shown(&rt, "state").as_deref(), Some(UNVERIFIED));
    }

    #[test]
    fn warnings_follow_the_java_screen() {
        let (mut rt, sub) = start();
        let mut st = ready_tor();
        st.lockdown = false;
        send(
            &mut rt,
            sub,
            Event::Status {
                epoch: 1,
                status: st.clone(),
            },
        );
        assert_eq!(shown(&rt, "warning").as_deref(), Some(NO_LOCKDOWN));
        st.engine_available = false;
        send(
            &mut rt,
            sub,
            Event::Status {
                epoch: 1,
                status: st,
            },
        );
        assert_eq!(
            shown(&rt, "warning").as_deref(),
            Some(NO_ENGINE),
            "el motor ausente tiene prioridad"
        );
    }

    #[test]
    fn nothing_verified_is_saved() {
        let (mut rt, sub) = start();
        send(
            &mut rt,
            sub,
            Event::Status {
                epoch: 1,
                status: ready_tor(),
            },
        );
        assert_eq!(rt.save(), None);
    }

    #[test]
    fn indicator_is_a_live_region_and_titles_are_headings() {
        let (rt, _) = start();
        let s = rt.tree().semantics();
        assert!(s.find("state").unwrap().live_region);
        assert!(s.find("app").unwrap().heading);
    }
}
