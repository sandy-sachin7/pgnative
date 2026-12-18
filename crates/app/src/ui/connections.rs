//! Connection form UI: URL-first input, password field, and manual fields.

use rune::{col, el, row, spacer, text, El, TextEdit, TextStyle};
use rune_kit::{
    Button, ButtonVariant, Callout, CalloutVariant, ControlSize, Kit, Select, SelectAppearance,
    TextInput,
};

use crate::ui::icons;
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

fn field_label(label: &str, color: rune::Color) -> El {
    text(label)
        .font(TextStyle::new(11.5, 500.0).lh(16.0))
        .color(color)
}

fn labeled_field(key: &str, label: &str, color: rune::Color, input: El) -> El {
    col()
        .key(key)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(5.0)
        .child(field_label(label, color))
        .child(input)
}

/// Render the collapsible bottom connections drawer.
#[must_use]
pub fn view_connections(s: &PgnativeApp, k: &Kit, layer: &mut Vec<El>) -> El {
    let t = crate::ui::theme::Theme::for_kit(k);
    let label_color = t.text_secondary;

    let url_input = TextInput::new(&s.connection_edits.url)
        .label("Connection URL")
        .placeholder("postgres://user:pass@localhost:5432/mydb?sslmode=prefer")
        .width(None)
        .on_edit(|app: &mut PgnativeApp| &mut app.connection_edits.url)
        .on_change(|app: &mut PgnativeApp, _| app.sync_connection_form_from_edits())
        .build(k);

    let password_input = TextInput::new(&s.connection_edits.password)
        .label("Password")
        .placeholder("Stored in OS keychain, never in SQLite")
        .secure()
        .width(None)
        .on_edit(|app: &mut PgnativeApp| &mut app.connection_edits.password)
        .on_change(|app: &mut PgnativeApp, _| app.sync_connection_form_from_edits())
        .build(k);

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
        .build(k, layer);

    let header = row()
        .key("conn-header")
        .w_full()
        .center_y()
        .gap(10.0)
        .pb(2.0)
        .child(
            text("Connections")
                .font(TextStyle::new(13.0, 600.0).lh(18.0))
                .color(t.text_primary),
        )
        .child(
            text("Paste a PostgreSQL URL or fill individual fields.")
                .font(TextStyle::new(11.5, 400.0).lh(16.0))
                .color(t.text_faint),
        )
        .child(spacer())
        .child(
            Button::new("Close")
                .control_size(ControlSize::Small)
                .icon(&icons::CLOSE)
                .variant(ButtonVariant::Ghost)
                .on_press(|app: &mut PgnativeApp| {
                    app.connections_open = false;
                    app.connection_edits.ssl_open = false;
                })
                .build(k),
        );

    let fields_divider = row()
        .key("conn-fields-divider")
        .w_full()
        .center_y()
        .gap(10.0)
        .py(2.0)
        .child(el().grow(1.0).h(1.0).fill(t.border).a11y_hidden())
        .child(
            text("or fill connection fields")
                .font(TextStyle::new(11.0, 500.0).lh(14.0))
                .color(t.text_faint),
        )
        .child(el().grow(1.0).h(1.0).fill(t.border).a11y_hidden());

    let mut action_row = row().key("conn-actions").pt(2.0).gap(8.0).center_y().child(
        Button::new("Connect")
            .control_size(ControlSize::Regular)
            .icon(&icons::DATABASE)
            .skin(t.primary_button_skin(k))
            .on_press(|app: &mut PgnativeApp| app.connect_from_form())
            .build(k),
    );

    if let Some(id) = s.active_connection {
        action_row = action_row.child(
            Button::new("Disconnect")
                .control_size(ControlSize::Regular)
                .variant(ButtonVariant::Outline)
                .on_press(move |app: &mut PgnativeApp| app.request_disconnect(id))
                .build(k),
        );
    }

    let mut panel = col()
        .key("connections-drawer")
        .w_full()
        .fill(t.panel)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.border)
        .px(16.0)
        .py(14.0)
        .gap(10.0)
        .child(header)
        .child(
            row()
                .key("conn-row-top")
                .w_full()
                .gap(12.0)
                .child(labeled_field(
                    "conn-url-field",
                    "Connection URL (recommended)",
                    label_color,
                    url_input,
                ))
                .child(labeled_field(
                    "conn-pw-field",
                    "Password (OS keychain)",
                    label_color,
                    password_input,
                )),
        )
        .child(fields_divider)
        .child(
            row()
                .key("conn-row-mid")
                .w_full()
                .gap(12.0)
                .child(labeled_field("conn-name", "Name", label_color, name_input))
                .child(labeled_field("conn-host", "Host", label_color, host_input))
                .child(labeled_field("conn-port", "Port", label_color, port_input)),
        )
        .child(
            row()
                .key("conn-row-bot")
                .w_full()
                .gap(12.0)
                .child(labeled_field("conn-db", "Database", label_color, db_input))
                .child(labeled_field(
                    "conn-user",
                    "Username",
                    label_color,
                    user_input,
                ))
                .child(labeled_field(
                    "conn-ssl",
                    "SSL mode",
                    label_color,
                    ssl_select,
                )),
        );

    if let Some(err) = &s.connect_error {
        panel = panel.child(
            Callout::new()
                .variant(CalloutVariant::Danger)
                .role("alert")
                .title("Connection failed")
                .description(err.clone())
                .build(k),
        );
    }

    panel.child(action_row)
}
