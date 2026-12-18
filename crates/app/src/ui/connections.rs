//! Floating Apple macOS Tahoe Liquid Glass Connections modal sheet:
//! - Saved Connections picker (when saved connections exist)
//! - New Connection creation form with matched sliding segmented switcher (`Connection URL` | `Manual`)
//! - Interruptible spring sheet presence transitions & tactile pointer-down `press_scale`.

use rune::{col, el, icon, row, spacer, text, Color, Cursor, El, TextEdit, TextStyle, Transition};
use rune_kit::{
    Button, Callout, CalloutVariant, ControlSize, Kit, Select, SelectAppearance, TextInput,
};

use crate::ui::glass_compositor::{GLASS_MODAL_MARK, MODAL_SCRIM_MARK};
use crate::ui::icons;
use crate::ui::theme::{
    Theme, SPRING_PILL, SPRING_PRESS_DOWN, SPRING_PRESS_UP, SPRING_SHEET_ENTER, SPRING_SHEET_EXIT,
};
use crate::PgnativeApp;

const SSL_MODES: [&str; 5] = ["disable", "prefer", "require", "verify-ca", "verify-full"];

/// Plain data snapshot of the connection form fields.
///
/// Kept free of UI widget state so connection parsing and unit tests remain
/// independent of Rune.
#[derive(Debug, Clone)]
pub struct ConnectionForm {
    /// Full `postgres://user:pass@host:port/db?sslmode=` URL.
    /// When non-empty, individual fields below are ignored.
    pub url: String,
    /// Password kept ephemeral in memory only (never logged); persisted to
    /// the OS keychain on connect, never to SQLite.
    pub password: String,
    /// Optional human-readable connection label.
    pub name: String,
    /// PostgreSQL server hostname.
    pub host: String,
    /// PostgreSQL server TCP port.
    pub port: u16,
    /// Target database name.
    pub dbname: String,
    /// Database user name.
    pub username: String,
    /// TLS mode (`disable`, `prefer`, `require`, `verify-ca`, `verify-full`).
    pub ssl_mode: String,
}

impl Default for ConnectionForm {
    fn default() -> Self {
        Self {
            url: String::new(),
            password: String::new(),
            name: String::new(),
            host: "localhost".into(),
            port: 5432,
            dbname: String::new(),
            username: String::new(),
            ssl_mode: "prefer".into(),
        }
    }
}

/// Interactive Rune `TextEdit` models backing [`ConnectionForm`].
#[derive(Clone, Debug)]
pub struct ConnectionFormEdits {
    /// Connection URL edit buffer.
    pub url: TextEdit,
    /// Password edit buffer (rendered masked).
    pub password: TextEdit,
    /// Display name edit buffer.
    pub name: TextEdit,
    /// Host edit buffer.
    pub host: TextEdit,
    /// Port edit buffer.
    pub port: TextEdit,
    /// Database name edit buffer.
    pub dbname: TextEdit,
    /// Username edit buffer.
    pub username: TextEdit,
    /// Whether the SSL mode select listbox is currently open.
    pub ssl_open: bool,
}

impl Default for ConnectionFormEdits {
    fn default() -> Self {
        Self::from_form(&ConnectionForm::default())
    }
}

impl ConnectionFormEdits {
    /// Create edit buffers initialized from a [`ConnectionForm`].
    #[must_use]
    pub fn from_form(form: &ConnectionForm) -> Self {
        Self {
            url: TextEdit::new(&form.url),
            password: TextEdit::new(&form.password),
            name: TextEdit::new(&form.name),
            host: TextEdit::new(&form.host),
            port: TextEdit::new(form.port.to_string()),
            dbname: TextEdit::new(&form.dbname),
            username: TextEdit::new(&form.username),
            ssl_open: false,
        }
    }

    /// Overwrite every edit buffer from `form`.
    pub fn sync_from_form(&mut self, form: &ConnectionForm) {
        self.url.replace_text(&form.url);
        self.password.replace_text(&form.password);
        self.name.replace_text(&form.name);
        self.host.replace_text(&form.host);
        self.port.replace_text(form.port.to_string());
        self.dbname.replace_text(&form.dbname);
        self.username.replace_text(&form.username);
    }

    /// Snapshot current edit buffers into a [`ConnectionForm`].
    #[must_use]
    pub fn to_form(&self, ssl_mode: &str) -> ConnectionForm {
        let port = self.port.text.trim().parse::<u16>().unwrap_or(5432);
        ConnectionForm {
            url: self.url.text.clone(),
            password: self.password.text.clone(),
            name: self.name.text.clone(),
            host: self.host.text.clone(),
            port,
            dbname: self.dbname.text.clone(),
            username: self.username.text.clone(),
            ssl_mode: ssl_mode.to_owned(),
        }
    }
}

fn field_label(label: &str, color: Color) -> El {
    text(label)
        .font(TextStyle::new(11.5, 500.0).lh(16.0))
        .color(color)
}

fn labeled_field(key: &str, label: &str, color: Color, input: El) -> El {
    col()
        .key(key)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(5.0)
        .child(field_label(label, color))
        .child(input.radius(10.0).continuous_corners())
}

/// Push the floating Apple Liquid Glass Connections modal sheet into `layer`.
pub fn push_connections_modal(s: &PgnativeApp, k: &Kit, layer: &mut Vec<El>) {
    let t = Theme::for_kit(k);
    let show_create_form = s.saved_connections.is_empty() || s.connections_creating;

    // Slightly recessed Apple fill inside the translucent Liquid Glass sheet.
    let mut sheet_kit = k.clone();
    sheet_kit.c.bg_base = t.field_bg;
    let k = &sheet_kit;

    let close_btn = row()
        .key("conn-modal-close")
        .size(28.0, 28.0)
        .radius(999.0)
        .center()
        .fill(t.field_bg)
        .hover_fill(t.hover_surface)
        .press_scale(0.92)
        .press_motion(SPRING_PRESS_DOWN, SPRING_PRESS_UP)
        .cursor(Cursor::Pointer)
        .role("button")
        .label("Close connections dialog")
        .hit()
        .on_press(|app: &mut PgnativeApp| {
            app.connections_open = false;
            app.connection_edits.ssl_open = false;
        })
        .child(
            icon(&icons::CLOSE, 13.0)
                .color(t.text_secondary)
                .a11y_hidden(),
        );

    let title_text = if show_create_form {
        "New Connection"
    } else {
        "Connections"
    };

    let mut header = row().key("conn-header").w_full().center_y().gap(10.0);

    if show_create_form && !s.saved_connections.is_empty() {
        let back_btn = row()
            .key("conn-back-saved")
            .h(26.0)
            .px(10.0)
            .center_y()
            .radius(999.0)
            .fill(t.field_bg)
            .hover_fill(t.hover_surface)
            .press_scale(0.96)
            .press_motion(SPRING_PRESS_DOWN, SPRING_PRESS_UP)
            .cursor(Cursor::Pointer)
            .role("button")
            .label("Back to saved connections")
            .hit()
            .on_press(|app: &mut PgnativeApp| {
                app.connections_creating = false;
                app.connection_edits.ssl_open = false;
            })
            .child(
                text("Saved")
                    .font(TextStyle::new(12.0, 500.0).lh(16.0))
                    .color(t.accent_text),
            );
        header = header.child(back_btn);
    }

    header = header
        .child(
            text(title_text)
                .font(TextStyle::new(17.0, 600.0).lh(22.0))
                .color(t.text_primary),
        )
        .child(spacer())
        .child(close_btn);

    let mut select_layer: Vec<El> = Vec::new();

    let mut modal_card = col()
        .key("connections-modal-card")
        .mark(GLASS_MODAL_MARK)
        .w(520.0)
        .radius(t.radius_sheet)
        .continuous_corners()
        .clip_rounded(t.radius_sheet)
        .fill(t.glass_tint_overlay)
        .gradient(t.glass_sheen_top, t.glass_sheen_bottom)
        .border(1.0, t.glass_rim)
        .box_shadow(t.inset_top_highlight())
        .padding(22.0)
        .gap(16.0)
        .role("dialog")
        .label(title_text)
        .transition(
            Transition::opacity()
                .combined(Transition::scale(0.95))
                .combined(Transition::offset(0.0, 12.0)),
        )
        .transition_motion(SPRING_SHEET_ENTER, SPRING_SHEET_EXIT)
        .hit()
        .child(header);

    if show_create_form {
        let (mode_switcher, form_fields, action_row) =
            build_create_form(s, k, &t, &mut select_layer);
        modal_card = modal_card.child(mode_switcher).child(form_fields);
        if let Some(err) = &s.connect_error {
            modal_card = modal_card.child(
                Callout::new()
                    .variant(CalloutVariant::Danger)
                    .role("alert")
                    .title("Connection failed")
                    .description(err.clone())
                    .build(k),
            );
        }
        modal_card = modal_card.child(action_row);
    } else {
        let (saved_list, action_row) = build_saved_picker(s, k, &t);
        modal_card = modal_card.child(saved_list);
        if let Some(err) = &s.connect_error {
            modal_card = modal_card.child(
                Callout::new()
                    .variant(CalloutVariant::Danger)
                    .role("alert")
                    .title("Connection failed")
                    .description(err.clone())
                    .build(k),
            );
        }
        modal_card = modal_card.child(action_row);
    }

    let overlay = el()
        .key("connections-modal-overlay")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .child(
            el().key("connections-scrim")
                .mark(MODAL_SCRIM_MARK)
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .fill(t.scrim)
                .transition(Transition::opacity())
                .transition_motion(SPRING_SHEET_ENTER, SPRING_SHEET_EXIT)
                .hit()
                .on_press(|app: &mut PgnativeApp| {
                    app.connections_open = false;
                    app.connection_edits.ssl_open = false;
                }),
        )
        .child(
            col()
                .key("connections-modal-center")
                .w_full()
                .h_full()
                .center()
                .padding(24.0)
                .child(modal_card),
        );

    layer.push(overlay);
    layer.extend(select_layer.into_iter().map(|el| el.mark(GLASS_MODAL_MARK)));
}

fn build_saved_picker(s: &PgnativeApp, k: &Kit, t: &Theme) -> (El, El) {
    let active_id_str = s.active_connection.map(|id| id.0.to_string());

    let mut list_box = col()
        .key("saved-connections-group")
        .w_full()
        .radius(14.0)
        .continuous_corners()
        .clip_rounded(14.0)
        .fill(t.content_bg.alpha(if t.is_dark { 0.65 } else { 0.78 }))
        .border(1.0, t.border)
        .padding(6.0)
        .gap(4.0);

    for saved in &s.saved_connections {
        let is_active = active_id_str.as_deref() == Some(saved.id.as_str())
            || s.active_connection_name
                .as_deref()
                .is_some_and(|n| n == saved.name || n.starts_with(&saved.name));
        let saved_for_connect = saved.clone();
        let id_for_delete = saved.id.clone();

        let subtitle = if saved.username.is_empty() {
            format!("{}:{}/{}", saved.host, saved.port, saved.dbname)
        } else {
            format!(
                "{}@{}:{}/{}",
                saved.username, saved.host, saved.port, saved.dbname
            )
        };

        let delete_btn = row()
            .key(format!("saved-conn-del-{}", saved.id))
            .size(26.0, 26.0)
            .radius(999.0)
            .center()
            .hover_fill(t.hover_surface)
            .press_scale(0.90)
            .press_motion(SPRING_PRESS_DOWN, SPRING_PRESS_UP)
            .cursor(Cursor::Pointer)
            .role("button")
            .label(format!("Remove saved connection {}", saved.name))
            .hit()
            .on_press(move |app: &mut PgnativeApp| {
                app.delete_saved_connection(&id_for_delete);
            })
            .child(icon(&icons::CLOSE, 11.5).color(t.text_faint).a11y_hidden());

        let mut row_el = row()
            .key(format!("saved-conn-row-{}", saved.id))
            .w_full()
            .px(12.0)
            .py(10.0)
            .gap(10.0)
            .center_y()
            .radius(t.radius_sm)
            .continuous_corners()
            .fill(if is_active {
                t.accent_dim
            } else {
                Color::TRANSPARENT
            })
            .hover_fill(if is_active {
                t.accent_dim
            } else {
                t.hover_surface
            })
            .press_scale(0.98)
            .press_motion(SPRING_PRESS_DOWN, SPRING_PRESS_UP)
            .cursor(Cursor::Pointer)
            .role("button")
            .a11y_selected(is_active)
            .label(format!("Connect to {}", saved.name))
            .hit()
            .on_press(move |app: &mut PgnativeApp| {
                app.connect_saved(&saved_for_connect);
            })
            .child(
                el().size(8.0, 8.0)
                    .radius(4.0)
                    .fill(if is_active {
                        t.success
                    } else {
                        t.text_faint.alpha(0.55)
                    })
                    .a11y_hidden(),
            )
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        text(saved.name.as_str())
                            .font(TextStyle::new(13.0, 600.0).lh(18.0))
                            .color(t.text_primary)
                            .truncate(),
                    )
                    .child(
                        text(subtitle)
                            .font(TextStyle::new(11.5, 400.0).mono().lh(15.0))
                            .color(t.text_secondary)
                            .truncate(),
                    ),
            );

        if is_active {
            row_el = row_el.child(
                row()
                    .h(22.0)
                    .px(8.0)
                    .center_y()
                    .radius(999.0)
                    .fill(t.success.alpha(0.18))
                    .child(
                        text("Active")
                            .font(TextStyle::new(11.0, 600.0).lh(14.0))
                            .color(t.success),
                    ),
            );
        }

        row_el = row_el.child(delete_btn);
        list_box = list_box.child(row_el);
    }

    let cancel_btn = Button::new("Close")
        .control_size(ControlSize::Regular)
        .skin(t.tonal_button_skin(k))
        .on_press(|app: &mut PgnativeApp| {
            app.connections_open = false;
        })
        .build(k)
        .press_scale(0.97)
        .press_motion(SPRING_PRESS_DOWN, SPRING_PRESS_UP);

    let new_conn_btn = Button::new("New Connection")
        .control_size(ControlSize::Regular)
        .icon(&icons::PLUS)
        .skin(t.primary_button_skin(k))
        .on_press(|app: &mut PgnativeApp| {
            app.connections_creating = true;
            app.connect_error = None;
        })
        .build(k)
        .gradient(Color::srgba_u8(255, 255, 255, 42), Color::TRANSPARENT)
        .shadow(4.0, 14.0, t.accent_shadow)
        .press_scale(0.97)
        .press_motion(SPRING_PRESS_DOWN, SPRING_PRESS_UP);

    let mut action_row = row()
        .key("saved-conn-actions")
        .w_full()
        .pt(4.0)
        .gap(8.0)
        .center_y()
        .child(cancel_btn);

    if let Some(id) = s.active_connection {
        action_row = action_row.child(
            Button::new("Disconnect")
                .control_size(ControlSize::Regular)
                .skin(t.danger_button_skin(k))
                .on_press(move |app: &mut PgnativeApp| app.request_disconnect(id))
                .build(k)
                .press_scale(0.97)
                .press_motion(SPRING_PRESS_DOWN, SPRING_PRESS_UP),
        );
    }

    action_row = action_row.child(spacer()).child(new_conn_btn);
    (list_box, action_row)
}

fn build_create_form(
    s: &PgnativeApp,
    k: &Kit,
    t: &Theme,
    select_layer: &mut Vec<El>,
) -> (El, El, El) {
    let label_color = t.text_secondary;
    let is_manual = s.connect_mode_manual;

    // Apple Segmented Pill Switcher with matchedGeometryEffect sliding pill
    let seg_btn = |key: &'static str, label: &'static str, active: bool, target_manual: bool| {
        let mut el_btn = row()
            .key(key)
            .grow(1.0)
            .h(30.0)
            .px(14.0)
            .center()
            .radius(999.0)
            .hover_fill(if active {
                Color::TRANSPARENT
            } else {
                t.hover_surface
            })
            .press_scale(0.97)
            .press_motion(SPRING_PRESS_DOWN, SPRING_PRESS_UP)
            .cursor(Cursor::Pointer)
            .role("tab")
            .a11y_selected(active)
            .label(label)
            .hit()
            .on_press(move |app: &mut PgnativeApp| {
                app.connect_mode_manual = target_manual;
                app.connection_edits.ssl_open = false;
            });

        if active {
            el_btn = el_btn.child(
                el().key("conn-mode-pill-bg")
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .radius(999.0)
                    .fill(t.content_elevated)
                    .border(1.0, t.glass_rim)
                    .shadow(2.0, 8.0, t.glass_outer_shadow)
                    .matched("conn-mode-pill")
                    .matched_in_place()
                    .matched_motion(SPRING_PILL)
                    .a11y_hidden(),
            );
        }

        el_btn.child(
            text(label)
                .font(TextStyle::new(12.5, if active { 600.0 } else { 500.0 }).lh(16.0))
                .color(if active {
                    t.text_primary
                } else {
                    t.text_secondary
                }),
        )
    };

    let mode_switcher = row()
        .key("conn-mode-switcher")
        .w_full()
        .padding(3.0)
        .gap(3.0)
        .radius(999.0)
        .fill(t.field_bg)
        .child(seg_btn(
            "conn-mode-url",
            "Connection URL",
            !is_manual,
            false,
        ))
        .child(seg_btn("conn-mode-manual", "Manual", is_manual, true));

    let password_input = TextInput::new(&s.connection_edits.password)
        .label("Password")
        .placeholder("Stored in OS keychain, never in SQLite")
        .secure()
        .width(None)
        .on_edit(|app: &mut PgnativeApp| &mut app.connection_edits.password)
        .on_change(|app: &mut PgnativeApp, _| app.sync_connection_form_from_edits())
        .build(k);

    let form_fields = if is_manual {
        let name_input = TextInput::new(&s.connection_edits.name)
            .label("Connection name")
            .placeholder("Local dev")
            .width(None)
            .on_edit(|app: &mut PgnativeApp| &mut app.connection_edits.name)
            .on_change(|app: &mut PgnativeApp, _| app.sync_connection_form_from_edits())
            .build(k);

        let host_input = TextInput::new(&s.connection_edits.host)
            .label("Host")
            .placeholder("localhost")
            .width(None)
            .on_edit(|app: &mut PgnativeApp| &mut app.connection_edits.host)
            .on_change(|app: &mut PgnativeApp, _| app.sync_connection_form_from_edits())
            .build(k);

        let port_input = TextInput::new(&s.connection_edits.port)
            .label("Port")
            .placeholder("5432")
            .width(None)
            .on_edit(|app: &mut PgnativeApp| &mut app.connection_edits.port)
            .on_change(|app: &mut PgnativeApp, _| app.sync_connection_form_from_edits())
            .build(k);

        let db_input = TextInput::new(&s.connection_edits.dbname)
            .label("Database")
            .placeholder("postgres")
            .width(None)
            .on_edit(|app: &mut PgnativeApp| &mut app.connection_edits.dbname)
            .on_change(|app: &mut PgnativeApp, _| app.sync_connection_form_from_edits())
            .build(k);

        let user_input = TextInput::new(&s.connection_edits.username)
            .label("Username")
            .placeholder("postgres")
            .width(None)
            .on_edit(|app: &mut PgnativeApp| &mut app.connection_edits.username)
            .on_change(|app: &mut PgnativeApp, _| app.sync_connection_form_from_edits())
            .build(k);

        let ssl_select = Select::new("ssl-mode-select", &SSL_MODES)
            .appearance(SelectAppearance::Field)
            .fill()
            .label("SSL mode")
            .current(Some(s.connection_form.ssl_mode.as_str()))
            .open(s.connection_edits.ssl_open)
            .on_toggle(|app: &mut PgnativeApp| {
                app.connection_edits.ssl_open = !app.connection_edits.ssl_open;
            })
            .on_close(|app: &mut PgnativeApp| {
                app.connection_edits.ssl_open = false;
            })
            .on_choose(|app: &mut PgnativeApp, mode: &str, _| {
                mode.clone_into(&mut app.connection_form.ssl_mode);
                app.connection_edits.ssl_open = false;
            })
            .build(k, select_layer);

        col()
            .key("conn-manual-fields")
            .w_full()
            .gap(12.0)
            .child(labeled_field("conn-name", "Name", label_color, name_input))
            .child(
                row()
                    .key("conn-row-host")
                    .w_full()
                    .gap(12.0)
                    .child(labeled_field("conn-host", "Host", label_color, host_input))
                    .child(
                        col()
                            .key("conn-port-wrap")
                            .w(112.0)
                            .gap(5.0)
                            .child(field_label("Port", label_color))
                            .child(port_input.radius(10.0).continuous_corners()),
                    ),
            )
            .child(
                row()
                    .key("conn-row-db")
                    .w_full()
                    .gap(12.0)
                    .child(labeled_field("conn-db", "Database", label_color, db_input))
                    .child(labeled_field(
                        "conn-user",
                        "Username",
                        label_color,
                        user_input,
                    )),
            )
            .child(
                row()
                    .key("conn-row-sec")
                    .w_full()
                    .gap(12.0)
                    .child(labeled_field(
                        "conn-pw-field",
                        "Password",
                        label_color,
                        password_input,
                    ))
                    .child(
                        col()
                            .key("conn-ssl-wrap")
                            .w(156.0)
                            .gap(5.0)
                            .child(field_label("SSL mode", label_color))
                            .child(ssl_select.radius(10.0).continuous_corners()),
                    ),
            )
    } else {
        let url_input = TextInput::new(&s.connection_edits.url)
            .label("Connection URL")
            .placeholder("postgres://user:pass@localhost:5432/mydb?sslmode=prefer")
            .width(None)
            .on_edit(|app: &mut PgnativeApp| &mut app.connection_edits.url)
            .on_change(|app: &mut PgnativeApp, _| app.sync_connection_form_from_edits())
            .build(k);

        col()
            .key("conn-url-fields")
            .w_full()
            .gap(12.0)
            .child(labeled_field(
                "conn-url-field",
                "Connection URL",
                label_color,
                url_input,
            ))
            .child(labeled_field(
                "conn-pw-field",
                "Password (optional override)",
                label_color,
                password_input,
            ))
    };

    let cancel_btn = Button::new("Cancel")
        .control_size(ControlSize::Regular)
        .skin(t.tonal_button_skin(k))
        .on_press(|app: &mut PgnativeApp| {
            app.connections_open = false;
            app.connection_edits.ssl_open = false;
        })
        .build(k)
        .press_scale(0.97)
        .press_motion(SPRING_PRESS_DOWN, SPRING_PRESS_UP);

    let connect_btn = Button::new("Save & Connect")
        .control_size(ControlSize::Regular)
        .skin(t.primary_button_skin(k))
        .on_press(|app: &mut PgnativeApp| app.connect_from_form())
        .build(k)
        .gradient(Color::srgba_u8(255, 255, 255, 42), Color::TRANSPARENT)
        .shadow(4.0, 14.0, t.accent_shadow)
        .press_scale(0.97)
        .press_motion(SPRING_PRESS_DOWN, SPRING_PRESS_UP);

    let mut action_row = row()
        .key("conn-actions")
        .w_full()
        .pt(4.0)
        .gap(8.0)
        .center_y()
        .child(cancel_btn);

    if let Some(id) = s.active_connection {
        action_row = action_row.child(
            Button::new("Disconnect")
                .control_size(ControlSize::Regular)
                .skin(t.danger_button_skin(k))
                .on_press(move |app: &mut PgnativeApp| app.request_disconnect(id))
                .build(k)
                .press_scale(0.97)
                .press_motion(SPRING_PRESS_DOWN, SPRING_PRESS_UP),
        );
    }

    action_row = action_row.child(spacer()).child(connect_btn);

    (mode_switcher, form_fields, action_row)
}
