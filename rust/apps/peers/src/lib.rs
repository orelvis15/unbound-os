//! APP-3 (Parte II §25): lista de pares y conversaciones.
//!
//! Prueba decisiva: 10 000 filas con desplazamiento fluido, y la posición y
//! el foco estables cuando llegan mensajes o pares nuevos por encima. Reglas:
//!
//! - La lista es una `lazy_column` con la clave de cada par: solo se componen
//!   las filas visibles, y al insertar por encima la lista conserva la
//!   posición por clave, como `LazyColumn` con `items(key = …)`.
//! - El estado es un registro de operaciones ([`data::PeerList`]) que se
//!   guarda entero: tras rotar o morir el proceso, el orden es el mismo. La
//!   posición de la lista la guarda la ventana, como `rememberLazyListState`.
//! - Igual que la referencia (`tests/reference/peers-compose`): «Mensaje» sube
//!   un par lejano a la cabeza, «Nuevo» inserta uno arriba y pulsar un par lo
//!   marca como leído.

pub mod data;

use std::rc::Rc;

use data::{ARRIVAL, NEW, PeerList};
use unbound_ui::{
    Alignment, App, Arrangement, ColorRole, Ctx, Horizontal, Modifier, TextStyle, Ui, Vertical, dp,
};

#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    /// Llega un mensaje: el par sube arriba con uno más sin leer.
    Arrive,
    /// Par nuevo arriba.
    Add,
    /// Par leído.
    Read(u32),
}

pub struct Peers {
    list: PeerList,
    /// Claves de la lista en orden (el id de cada par); se rehacen solo al
    /// cambiar la lista, no en cada composición.
    keys: Rc<[u64]>,
}

impl Peers {
    fn with(list: PeerList) -> Peers {
        let keys = list.order().iter().map(|&id| id as u64).collect();
        Peers { list, keys }
    }

    pub fn list(&self) -> &PeerList {
        &self.list
    }
}

impl App for Peers {
    type Msg = Msg;

    fn init(saved: Option<&[u8]>, _ctx: &mut Ctx<Msg>) -> Self {
        Peers::with(saved.and_then(PeerList::decode).unwrap_or_default())
    }

    fn update(&mut self, msg: Msg, _ctx: &mut Ctx<Msg>) {
        let op = match msg {
            Msg::Arrive => ARRIVAL,
            Msg::Add => NEW,
            Msg::Read(id) => {
                if self.list.unread(id) == 0 {
                    return;
                }
                id as i32
            }
        };
        *self = Peers::with(self.list.with(op));
    }

    fn view(&self, ui: &mut Ui<Msg>) {
        let list = &self.list;
        ui.column("screen", |ui| {
            ui.row("header", |ui| {
                ui.text("title", "Pares")
                    .style(TextStyle::Headline)
                    .heading()
                    .test_tag("title")
                    .modifier(Modifier::new().weight(1.0));
                ui.button("arrive", "Mensaje", Msg::Arrive)
                    .test_tag("arrive");
                ui.button("add", "Nuevo", Msg::Add).test_tag("add");
            })
            .modifier(Modifier::new().fill_max_width().padding_xy(16.0, 8.0))
            .vertical(Vertical::CenterVertically)
            .arrangement(Arrangement::SpacedBy(dp(8.0)));
            let order = list.order();
            ui.lazy_column("peers", self.keys.clone(), |ui, i| {
                let id = order[i];
                peer_row(ui, id, list.unread(id));
            })
            .modifier(Modifier::new().fill_max_width().weight(1.0))
            .test_tag("peers");
        })
        .modifier(Modifier::new().fill_max_size());
    }

    fn save(&self) -> Option<Vec<u8>> {
        Some(self.list.encode())
    }
}

/// Fila de un par, como `PeerRow` de la referencia. La fila exterior lleva el
/// clic y la etiqueta en todo su ancho (`clickable` antes de `padding` en
/// Compose); la interior, el relleno horizontal.
fn peer_row(ui: &mut Ui<Msg>, id: u32, unread: u32) {
    ui.row("row", |ui| {
        ui.row("content", |ui| {
            ui.boxed("avatar", |ui| {
                ui.text("initials", data::initials(id))
                    .style(TextStyle::TitleMedium)
                    .color_role(ColorRole::OnPrimaryContainer);
            })
            .modifier(Modifier::new().size(40.0, 40.0))
            .background_role(ColorRole::PrimaryContainer)
            .corner_radius(20.0)
            .content_alignment(Alignment::Center);
            ui.column("texts", |ui| {
                ui.text("name", data::name(id))
                    .style(TextStyle::Body)
                    .max_lines(1);
                ui.text("preview", data::preview(id))
                    .style(TextStyle::BodyMedium)
                    .color_role(ColorRole::OnSurfaceVariant)
                    .max_lines(1);
            })
            .modifier(
                Modifier::new()
                    .weight(1.0)
                    .padding_each(16.0, 0.0, 0.0, 0.0),
            );
            ui.column("meta", |ui| {
                ui.text("time", data::time(id))
                    .style(TextStyle::LabelSmall)
                    .color_role(ColorRole::OnSurfaceVariant);
                if unread > 0 {
                    ui.boxed("badge", |ui| {
                        ui.text("count", unread.to_string())
                            .style(TextStyle::LabelSmall)
                            .color_role(ColorRole::OnPrimary)
                            .modifier(Modifier::new().padding_xy(4.0, 0.0));
                    })
                    .modifier(Modifier::new().padding_each(0.0, 4.0, 0.0, 0.0).size_in(
                        Some(16.0),
                        None,
                        Some(16.0),
                        None,
                    ))
                    .background_role(ColorRole::Primary)
                    .corner_radius(8.0)
                    .content_alignment(Alignment::Center);
                }
            })
            .modifier(Modifier::new().padding_each(16.0, 0.0, 0.0, 0.0))
            .horizontal(Horizontal::End);
        })
        .modifier(Modifier::new().fill_max_size().padding_xy(16.0, 0.0))
        .vertical(Vertical::CenterVertically);
    })
    .modifier(Modifier::new().fill_max_width().height(72.0))
    .on_click(Msg::Read(id))
    .test_tag(format!("peer-{id}"));
}

unbound_ui_android::export_app!(Peers);

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use unbound_ui::{EventKind, HostSink, Key, Runtime};

    struct Sink;
    impl HostSink for Sink {
        fn apply(&mut self, _batch: Vec<u8>) {}
        fn subscribe(&mut self, _id: u64, _s: &str, _a: &[u8]) {}
        fn unsubscribe(&mut self, _id: u64) {}
    }
    struct Inline;
    impl unbound_ui::Executor for Inline {
        fn execute(&self, job: Box<dyn FnOnce() + Send>) {
            job();
        }
    }

    fn rt(saved: Option<&[u8]>) -> Runtime<Peers> {
        Runtime::new(saved, Box::new(Sink), Arc::new(Inline), Arc::new(|| {}))
    }

    #[test]
    fn composes_only_the_requested_rows() {
        let mut r = rt(None);
        assert!(r.tree().find_by_tag("peer-0").is_none());
        r.set_lazy_windows([(Key::from("peers"), 0..12)]);
        assert!(r.tree().find_by_tag("peer-0").is_some());
        assert!(r.tree().find_by_tag("peer-11").is_some());
        assert!(r.tree().find_by_tag("peer-12").is_none());
    }

    #[test]
    fn reading_a_peer_clears_its_badge_and_survives_a_restart() {
        let mut r = rt(None);
        r.set_lazy_windows([(Key::from("peers"), 0..12)]);
        // El par 10 empieza con 2 sin leer.
        assert!(r.tree().find_by_tag("peer-10").is_some());
        assert_eq!(r.app().list().unread(10), 2);
        let row = r.tree().find_by_tag("peer-10").unwrap();
        r.event(row.to_u64(), EventKind::Click);
        assert_eq!(r.app().list().unread(10), 0);
        r.send(Msg::Arrive);
        let saved = r.save().expect("estado");
        let back = rt(Some(&saved));
        assert_eq!(back.app().list().order(), r.app().list().order());
        assert_eq!(back.app().list().unread(10), 0);
    }
}
