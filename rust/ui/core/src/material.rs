//! Componentes de Material 3 compuestos con los nodos básicos, igual que en
//! androidx.compose.material3 1.4.0: misma estructura de cajas, márgenes,
//! cotas, colores y estilos de texto, para que la medida y la semántica
//! salgan iguales.

use crate::props::{ColorRole, Horizontal, Modifier, PaneTitle, TextStyle};
use crate::ui::{Key, Ui};

/// Botón de un [`AlertDialog`] (`TextButton`).
pub struct DialogButton<M> {
    pub label: String,
    pub on_click: M,
    pub test_tag: Option<String>,
}

impl<M> DialogButton<M> {
    pub fn new(label: impl Into<String>, on_click: M) -> Self {
        DialogButton {
            label: label.into(),
            on_click,
            test_tag: None,
        }
    }

    pub fn test_tag(mut self, tag: impl Into<String>) -> Self {
        self.test_tag = Some(tag.into());
        self
    }
}

/// Contenido propio del hueco `text` de un [`AlertDialog`].
type Slot<M> = Box<dyn FnOnce(&mut Ui<M>)>;

/// `AlertDialog(onDismissRequest, confirmButton, dismissButton, title, text)`.
pub struct AlertDialog<M> {
    on_dismiss: M,
    confirm: DialogButton<M>,
    dismiss: Option<DialogButton<M>>,
    title: Option<String>,
    text: Option<String>,
    content: Option<Slot<M>>,
    title_tag: Option<String>,
    text_tag: Option<String>,
}

impl<M> AlertDialog<M> {
    /// `on_dismiss` llega con atrás o un toque fuera (no con los botones).
    pub fn new(on_dismiss: M, confirm: DialogButton<M>) -> Self {
        AlertDialog {
            on_dismiss,
            confirm,
            dismiss: None,
            title: None,
            text: None,
            content: None,
            title_tag: None,
            text_tag: None,
        }
    }

    /// Etiquetas de prueba del título y del texto (`Modifier.testTag`).
    pub fn test_tags(mut self, title: impl Into<String>, text: impl Into<String>) -> Self {
        self.title_tag = Some(title.into());
        self.text_tag = Some(text.into());
        self
    }

    pub fn dismiss_button(mut self, b: DialogButton<M>) -> Self {
        self.dismiss = Some(b);
        self
    }

    pub fn title(mut self, t: impl Into<String>) -> Self {
        self.title = Some(t.into());
        self
    }

    pub fn text(mut self, t: impl Into<String>) -> Self {
        self.text = Some(t.into());
        self
    }

    /// Contenido propio en el hueco `text` (`text = { Column { … } }` de
    /// Compose), en lugar de [`AlertDialog::text`]: misma caja, con
    /// `weight(1, fill = false)` y 24 dp por debajo. Como aquí no hay
    /// `LocalContentColor` ni `LocalTextStyle`, cada texto del contenido debe
    /// llevar su estilo (`bodyMedium`) y su color (`onSurfaceVariant`).
    pub fn content(mut self, f: impl FnOnce(&mut Ui<M>) + 'static) -> Self {
        self.content = Some(Box::new(f));
        self
    }
}

// AlertDialog.kt (material3 1.4.0).
const DIALOG_MIN_WIDTH: f32 = 280.0;
const DIALOG_MAX_WIDTH: f32 = 560.0;
const DIALOG_PADDING: f32 = 24.0;
const TITLE_PADDING_BOTTOM: f32 = 16.0;
const TEXT_PADDING_BOTTOM: f32 = 24.0;
// DialogTokens.ContainerShape = ShapeKeyTokens.CornerExtraLarge.
const CONTAINER_CORNER: f32 = 28.0;

impl<M: Clone + 'static> Ui<M> {
    /// `AlertDialog` de Material 3: `BasicAlertDialog` (caja de 280 a 560 dp
    /// con `paneTitle`) → `Surface` (fondo `surfaceContainerHigh`, esquinas de
    /// 28 dp) → `Column(padding 24)` con título (`headlineSmall`, margen
    /// inferior 16), texto (`bodyMedium`, `weight(1, fill = false)`, margen
    /// inferior 24) y la fila de botones al final (primero el de cancelar).
    pub fn alert_dialog(&mut self, key: impl Into<Key>, d: AlertDialog<M>) {
        let AlertDialog {
            on_dismiss,
            confirm,
            dismiss,
            title,
            text,
            content,
            title_tag,
            text_tag,
        } = d;
        self.dialog(key, on_dismiss, move |ui| {
            ui.boxed("alert", move |ui| {
                ui.boxed("surface", move |ui| {
                    ui.column("content", move |ui| {
                        if let Some(t) = title {
                            ui.boxed("title", |ui| {
                                let n = ui
                                    .text("title", t)
                                    .style(TextStyle::Headline)
                                    .color_role(ColorRole::OnSurface);
                                if let Some(tag) = title_tag {
                                    n.test_tag(tag);
                                }
                            })
                            .modifier(
                                Modifier::new()
                                    .padding_each(0.0, 0.0, 0.0, TITLE_PADDING_BOTTOM)
                                    .align_h(Horizontal::Start),
                            );
                        }
                        if let Some(f) = content {
                            ui.boxed("text", f).modifier(
                                Modifier::new()
                                    .weight_no_fill(1.0)
                                    .padding_each(0.0, 0.0, 0.0, TEXT_PADDING_BOTTOM)
                                    .align_h(Horizontal::Start),
                            );
                        } else if let Some(t) = text {
                            ui.boxed("text", |ui| {
                                let n = ui
                                    .text("text", t)
                                    .style(TextStyle::BodyMedium)
                                    .color_role(ColorRole::OnSurfaceVariant);
                                if let Some(tag) = text_tag {
                                    n.test_tag(tag);
                                }
                            })
                            .modifier(
                                Modifier::new()
                                    .weight_no_fill(1.0)
                                    .padding_each(0.0, 0.0, 0.0, TEXT_PADDING_BOTTOM)
                                    .align_h(Horizontal::Start),
                            );
                        }
                        ui.boxed("buttons", move |ui| {
                            ui.dialog_buttons("row", move |ui| {
                                for (k, b) in [("dismiss", dismiss), ("confirm", Some(confirm))] {
                                    if let Some(b) = b {
                                        let n = ui.button(k, b.label, b.on_click).text_button();
                                        if let Some(t) = b.test_tag {
                                            n.test_tag(t);
                                        }
                                    }
                                }
                            });
                        })
                        .modifier(Modifier::new().align_h(Horizontal::End));
                    })
                    .modifier(Modifier::new().padding(DIALOG_PADDING));
                })
                .background_role(ColorRole::SurfaceContainerHigh)
                .corner_radius(CONTAINER_CORNER)
                .propagate_min_constraints();
            })
            .modifier(Modifier::new().size_in(
                Some(DIALOG_MIN_WIDTH),
                Some(DIALOG_MAX_WIDTH),
                None,
                None,
            ))
            .propagate_min_constraints()
            .pane_title(PaneTitle::Dialog);
        });
    }
}
