//! Frontera JNI entre unbound-ui y el adaptador Android fijo (apps/uihost).
//!
//! Cada app en Rust es una biblioteca `cdylib` que declara su tipo
//! [`unbound_ui::App`] y lo exporta con [`export_app!`]:
//!
//! ```ignore
//! unbound_ui_android::export_app!(Counter);
//! ```
//!
//! El anfitrión Java (`com.neomambi.unbound.ui.UnboundActivity`) carga la
//! biblioteca que declara el manifiesto, crea la ventana y aplica las órdenes
//! que devuelve cada llamada.

pub mod commands;
#[path = "jni_glue.rs"]
pub mod glue;
pub mod layout;
pub mod lazy;
pub mod window;

/// Reexportado para que [`export_app!`] no obligue a la app a depender de `jni`.
pub use jni;

pub use commands::CommandQueue;
pub use window::{AnyWindow, Screen, Window};
