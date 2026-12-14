//! Reconciliación: los casos del prototipo de la Parte II (§24) y R-01.

use unbound_ui::{EventKind, Kind, Modifier, NodeId, Patch, Prop, Role, Tree, Ui};

#[derive(Clone, Debug, PartialEq)]
enum Msg {
    A,
    B,
    Toggled(bool),
}

fn tree_with(view: impl FnOnce(&mut Ui<Msg>)) -> (Tree<Msg>, Vec<Patch>) {
    let mut t = Tree::new();
    let p = t.compose(view).unwrap();
    (t, p)
}

fn counter(n: u32) -> impl FnOnce(&mut Ui<Msg>) {
    move |ui| {
        ui.column("main", |ui| {
            ui.text("count", format!("Contador · {n}"))
                .test_tag("count");
            ui.button("add", "Sumar", Msg::A).test_tag("add");
        });
    }
}

fn id(t: &Tree<Msg>, tag: &str) -> NodeId {
    t.find_by_tag(tag).unwrap_or_else(|| panic!("sin {tag}"))
}

#[test]
fn first_composition_creates_then_orders() {
    let (t, p) = tree_with(counter(0));
    let kinds: Vec<_> = p
        .iter()
        .filter_map(|x| match x {
            Patch::Create { kind, .. } => Some(*kind),
            _ => None,
        })
        .collect();
    assert_eq!(kinds, vec![Kind::Column, Kind::Text, Kind::Button]);
    assert!(matches!(p.last(), Some(Patch::Layout)));
    let main = t.children(NodeId::ROOT)[0];
    assert_eq!(t.children(main), &[id(&t, "count"), id(&t, "add")]);
    assert_eq!(t.version(), 1);
}

#[test]
fn identical_composition_emits_nothing() {
    let (mut t, _) = tree_with(counter(0));
    assert_eq!(t.compose(counter(0)).unwrap(), vec![]);
    assert_eq!(t.version(), 1, "sin cambios la versión no avanza");
}

#[test]
fn label_change_is_a_single_property_update() {
    let (mut t, _) = tree_with(counter(0));
    let p = t.compose(counter(1)).unwrap();
    assert_eq!(
        p,
        vec![
            Patch::Update {
                id: id(&t, "count"),
                props: vec![Prop::Text("Contador · 1".into())]
            },
            Patch::Layout,
        ]
    );
}

#[test]
fn move_only_keeps_identity() {
    let (mut t, _) = tree_with(counter(0));
    let (count, add) = (id(&t, "count"), id(&t, "add"));
    let p = t
        .compose(|ui| {
            ui.column("main", |ui| {
                ui.button("add", "Sumar", Msg::A).test_tag("add");
                ui.text("count", "Contador · 0").test_tag("count");
            });
        })
        .unwrap();
    let main = t.children(NodeId::ROOT)[0];
    assert_eq!(
        p,
        vec![
            Patch::Order {
                parent: main,
                children: vec![add, count]
            },
            Patch::Layout
        ]
    );
    assert_eq!(id(&t, "count"), count);
}

#[test]
fn duplicate_key_is_rejected_atomically() {
    let (mut t, _) = tree_with(counter(0));
    let before = t.semantics();
    let err = t
        .compose(|ui| {
            ui.column("main", |ui| {
                ui.text("count", "X");
                ui.column("inner", |ui| {
                    ui.text("dup", "1");
                    ui.text("dup", "2");
                });
            });
        })
        .unwrap_err();
    assert_eq!(err.to_string(), "clave repetida «dup» en «root/main/inner»");
    assert_eq!(t.semantics(), before, "el árbol publicado no cambia");
    assert_eq!(t.version(), 1);
    assert_eq!(t.handler(id(&t, "add"), &EventKind::Click), Some(Msg::A));
}

#[test]
fn removal_drops_the_subtree_and_its_events() {
    let (mut t, _) = tree_with(|ui| {
        ui.column("main", |ui| {
            ui.row("row", |ui| {
                ui.button("x", "X", Msg::A).test_tag("x");
                ui.button("y", "Y", Msg::B);
            });
            ui.text("t", "T");
        });
    });
    let x = id(&t, "x");
    let row = t.children(t.children(NodeId::ROOT)[0])[0];
    let live = t.len();
    let p = t
        .compose(|ui| {
            ui.column("main", |ui| {
                ui.text("t", "T");
            });
        })
        .unwrap();
    assert!(p.contains(&Patch::Remove { id: row }));
    assert!(
        !p.iter()
            .any(|q| matches!(q, Patch::Remove { id } if *id == x)),
        "una sola baja por subárbol"
    );
    assert_eq!(t.len(), live - 3);
    assert_eq!(t.handler(x, &EventKind::Click), None);
}

#[test]
fn same_key_other_kind_is_remove_plus_create() {
    let (mut t, _) = tree_with(|ui| {
        ui.text("k", "texto").test_tag("k");
    });
    let old = id(&t, "k");
    let p = t
        .compose(|ui| {
            ui.button("k", "botón", Msg::A).test_tag("k");
        })
        .unwrap();
    let new = id(&t, "k");
    assert_ne!(old, new);
    assert_eq!(p[0], Patch::Remove { id: old });
    assert!(matches!(&p[1], Patch::Create { id, kind: Kind::Button, .. } if *id == new));
}

#[test]
fn stale_event_never_reaches_a_node_reusing_the_slot() {
    let (mut t, _) = tree_with(|ui| {
        ui.button("a", "A", Msg::A).test_tag("a");
    });
    let a = id(&t, "a");
    t.compose(|_| {}).unwrap();
    t.compose(|ui| {
        ui.button("b", "B", Msg::B).test_tag("b");
    })
    .unwrap();
    let b = id(&t, "b");
    assert_eq!(a.index, b.index, "el hueco se reutiliza");
    assert_eq!(
        t.handler(a, &EventKind::Click),
        None,
        "el toque viejo se descarta"
    );
    assert_eq!(t.handler(b, &EventKind::Click), Some(Msg::B));
}

#[test]
fn rebinding_an_action_needs_no_patch() {
    let (mut t, _) = tree_with(|ui| {
        ui.button("a", "A", Msg::A).test_tag("a");
    });
    let p = t
        .compose(|ui| {
            ui.button("a", "A", Msg::B).test_tag("a");
        })
        .unwrap();
    assert_eq!(p, vec![]);
    assert_eq!(t.handler(id(&t, "a"), &EventKind::Click), Some(Msg::B));
}

#[test]
fn disabled_node_or_ancestor_ignores_events() {
    let (mut t, _) = tree_with(|ui| {
        ui.column("c", |ui| {
            ui.button("a", "A", Msg::A).test_tag("a");
        })
        .enabled(false);
    });
    assert_eq!(t.handler(id(&t, "a"), &EventKind::Click), None);
    let s = t.semantics();
    assert!(!s.find("a").unwrap().enabled);
    assert!(!s.find("a").unwrap().clickable);
    t.compose(|ui| {
        ui.column("c", |ui| {
            ui.button("a", "A", Msg::A).test_tag("a").enabled(false);
        });
    })
    .unwrap();
    assert_eq!(t.handler(id(&t, "a"), &EventKind::Click), None);
}

#[test]
fn modifier_only_change_requests_layout_without_view_updates() {
    let (mut t, _) = tree_with(|ui| {
        ui.text("t", "T").modifier(Modifier::new().padding(8.0));
    });
    let p = t
        .compose(|ui| {
            ui.text("t", "T").modifier(Modifier::new().padding(16.0));
        })
        .unwrap();
    assert_eq!(p, vec![Patch::Layout]);
}

#[test]
fn switch_click_requests_the_opposite_value() {
    let (t, _) = tree_with(|ui| {
        ui.switch("s", "Malla", false, Msg::Toggled).test_tag("s");
    });
    let s = id(&t, "s");
    assert_eq!(t.handler(s, &EventKind::Click), Some(Msg::Toggled(true)));
    assert_eq!(
        t.handler(s, &EventKind::Toggle(false)),
        Some(Msg::Toggled(false))
    );
    let sem = t.semantics();
    let n = sem.find("s").unwrap();
    assert_eq!(
        (n.role, n.checked, n.label.as_str()),
        (Role::Switch, Some(false), "Malla")
    );
}

#[test]
fn ten_thousand_keyed_rows_reorder_without_recreating() {
    let n = 10_000u64;
    let order: Vec<u64> = (0..n).collect();
    let (mut t, _) = tree_with(|ui| {
        ui.column("list", |ui| {
            for i in &order {
                ui.text(*i, format!("fila {i}"));
            }
        });
    });
    let list = t.children(NodeId::ROOT)[0];
    let before: Vec<NodeId> = t.children(list).to_vec();
    // Permutación determinista (multiplicador coprimo con n).
    let shuffled: Vec<u64> = (0..n).map(|i| (i * 7919) % n).collect();
    let started = std::time::Instant::now();
    let p = t
        .compose(|ui| {
            ui.column("list", |ui| {
                for i in &shuffled {
                    ui.text(*i, format!("fila {i}"));
                }
            });
        })
        .unwrap();
    let elapsed = started.elapsed();
    assert_eq!(p.len(), 2, "solo Order y Layout");
    let after = t.children(list);
    for (pos, key) in shuffled.iter().enumerate() {
        assert_eq!(after[pos], before[*key as usize]);
    }
    eprintln!("reordenar {n} filas: {elapsed:?}");
}

#[test]
fn radio_click_sends_its_message_and_reports_selection() {
    use unbound_ui::{EventKind, Role};
    let mut t: Tree<u8> = Tree::new();
    t.compose(|ui| {
        ui.column("g", |ui| {
            ui.radio("a", "Claro", true, 1).test_tag("a");
            ui.radio("b", "Oscuro", false, 2).test_tag("b");
        });
    })
    .unwrap();
    let b = t.find_by_tag("b").unwrap();
    assert_eq!(t.handler(b, &EventKind::Click), Some(2));
    let s = t.semantics();
    let a = s.find("a").unwrap();
    assert_eq!(
        (a.role, a.checked, a.clickable),
        (Role::RadioButton, Some(true), true)
    );
    assert_eq!(s.find("b").unwrap().checked, Some(false));
}
