//! unbound-ui: interfaz declarativa de Unbound OS (§21–§23 de la Parte II).
//!
//! La app describe la pantalla como función de su estado ([`App::view`]); el
//! motor la compara con el árbol publicado y emite solo los cambios como
//! [`Patch`]es para el dibujante. Los eventos vuelven como mensajes tipados al
//! reductor ([`App::update`]), que deja efectos cancelables para trabajar
//! fuera del hilo de interfaz. La medida y colocación de contenedores sigue la
//! semántica de Compose (`unbound-ui-layout`); las hojas las mide el anfitrión.
//!
//! El primer dibujante son las vistas de Android (`apps/uihost`): texto,
//! teclado y accesibilidad son los de la plataforma desde el primer día.

mod env;
mod id;
pub mod material;
pub mod patch;
pub mod platform;
mod props;
mod runtime;
mod semantics;
pub mod storage;
mod tree;
mod ui;

pub use env::{Appearance, DirectionMode, Env, ThemeMode};
pub use id::NodeId;
pub use material::{AlertDialog, DialogButton};
pub use patch::{Patch, decode, encode};
pub use props::{
    Alignment, Arrangement, ButtonStyle, Capitalization, Color, ColorRole, ContainerParams, Dp,
    Horizontal, ImeAction, KeyboardOptions, KeyboardType, Kind, LazyParams, Mod, Modifier,
    PaneTitle, Prop, Props, TextStyle, Vertical, dp,
};
pub use runtime::{
    App, CallResult, CancelToken, Ctx, Executor, HostSink, PlatformEvent, Runtime, ScrollRequest,
    Stats, Subscription, ThreadPool,
};
pub use semantics::{Role, SemanticsNode};
pub use tree::{ComposeError, EventKind, Tree};
pub use ui::{Key, NodeBuilder, Ui};
