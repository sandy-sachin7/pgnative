//! SQL editor tabs, line-number gutter, syntax highlighting, and schema-aware completion popup.

use std::collections::HashMap;

use pgnative_schema::completion::{
    extract_aliases_with_model, CompletionEngine, CompletionItem, CompletionKind,
};
use pgnative_schema::model::types::RelationId;
use rune::{col, icon, row, spacer, text, Align, Cursor, El, TextEdit, TextStyle};
use rune_kit::syntax::Highlighter;
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, TextArea};

use crate::ui::icons;
use crate::PgnativeApp;

/// State of a single SQL editor tab.
#[derive(Clone, Debug)]
pub struct EditorTab {
    /// Stable tab identifier (e.g. `"tab-1"`).
    pub id: String,
    /// Current SQL buffer text (kept synced with `edit.text`).
    pub content: String,
    /// Current caret byte offset (kept synced with `edit.focus`).
    pub cursor: usize,
    /// Rune interactive text edit state.
    pub edit: TextEdit,
}

impl EditorTab {
    /// Create an empty editor tab with the given id.
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            content: String::new(),
            cursor: 0,
            edit: TextEdit::default(),
        }
    }

    /// Create an editor tab pre-filled with `sql` and caret at the end.
    #[must_use]
    pub fn with_content(id: impl Into<String>, sql: impl Into<String>) -> Self {
        let content = sql.into();
        let cursor = content.len();
        let edit = TextEdit::new(&content);
        Self {
            id: id.into(),
            content,
            cursor,
            edit,
        }
    }

    /// Replace buffer text and move caret to the end.
    pub fn set_content(&mut self, sql: impl Into<String>) {
        self.content = sql.into();
        self.cursor = self.content.len();
        self.edit.replace_text(&self.content);
        self.edit.set_caret(self.cursor);
    }

    /// Sync `content` and `cursor` from the Rune [`TextEdit`] after user edits.
    pub fn sync_from_edit(&mut self) {
        self.content.clone_from(&self.edit.text);
        self.cursor = self.edit.focus.min(self.content.len());
    }
}

/// Compute 1-based `(line, col)` for a UTF-8 byte offset `caret` in `text`.
#[must_use]
pub fn caret_line_col(text: &str, caret: usize) -> (usize, usize) {
    let mut end = caret.min(text.len());
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    let before = &text[..end];
    let line = before.bytes().filter(|&b| b == b'\n').count() + 1;
    let col = before.rsplit('\n').next().map_or(0, |s| s.chars().count()) + 1;
    (line, col)
}

/// Split text-before-cursor into `(prefix, dot_target)`.
///
/// Scans back over identifier chars (`alphanumeric + _ $ "`) and dots:
/// - `us` -> `("us", None)`
/// - `u.` -> `("", Some("u"))` (list all columns)
/// - `u.em` -> `("em", Some("u"))`
/// - `a.b.c` -> `("c", Some("b"))` (engine resolves single-level targets)
/// - trailing whitespace / empty -> `("", None)`
///
/// Surrounding double quotes are stripped (quoted identifiers).
#[must_use]
pub fn completion_target(before: &str) -> (String, Option<String>) {
    let mut start = before.len();
    for (idx, ch) in before.char_indices().rev() {
        if ch.is_alphanumeric() || ch == '_' || ch == '$' || ch == '.' || ch == '"' {
            start = idx;
        } else {
            break;
        }
    }
    let run = &before[start..];
    if run.is_empty() {
        return (String::new(), None);
    }
    if let Some(dot) = run.rfind('.') {
        let target = run[..dot]
            .rsplit('.')
            .next()
            .unwrap_or("")
            .trim_matches('"');
        let prefix = run[dot + 1..].trim_matches('"');
        if target.is_empty() {
            return (prefix.to_string(), None);
        }
        return (prefix.to_string(), Some(target.to_string()));
    }
    (run.trim_matches('"').to_string(), None)
}

/// Compute schema-aware completions for `prefix` and optional `dot_target`.
#[must_use]
#[allow(clippy::implicit_hasher)]
pub fn completions_for(
    engine: &CompletionEngine,
    prefix: &str,
    aliases: &HashMap<String, RelationId>,
    dot_target: Option<&str>,
) -> Vec<CompletionItem> {
    engine.complete(prefix, aliases, dot_target)
}

/// Convert a char-based cursor index to a UTF-8 byte offset into `text`.
#[must_use]
pub fn char_to_byte(text: &str, char_idx: usize) -> usize {
    text.char_indices()
        .nth(char_idx)
        .map_or(text.len(), |(b, _)| b)
}

/// Render the SQL editor tab strip, line-numbered syntax-highlighted editor,
/// completion popup, and integrated Run/Cancel action strip.
#[must_use]
pub fn view_editor(s: &PgnativeApp, k: &Kit, _layer: &mut Vec<El>) -> El {
    let t = crate::ui::theme::Theme::for_kit(k);
    let show_close = s.tab_order.len() > 1;

    // Sleek flush tab strip
    let mut tab_bar = row()
        .key("editor-tabs")
        .w_full()
        .h(34.0)
        .fill(t.panel)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.border)
        .center_y();

    for tab_id in &s.tab_order {
        let active = s.active_tab.as_deref() == Some(tab_id.as_str());
        let id_for_click = tab_id.clone();

        let mut tab_el = row()
            .key(format!("tab-btn-{tab_id}"))
            .h_full()
            .px(12.0)
            .gap(8.0)
            .center_y()
            .fill(if active {
                t.input
            } else {
                rune::Color::TRANSPARENT
            })
            .hover_fill(if active { t.input } else { t.hover_surface })
            .border_sides(
                if active {
                    [2.0, 0.0, 0.0, 0.0]
                } else {
                    [0.0; 4]
                },
                t.accent,
            )
            .cursor(Cursor::Pointer)
            .role("tab")
            .a11y_selected(active)
            .label(format!("SQL tab {tab_id}"))
            .hit()
            .on_press(move |app: &mut PgnativeApp| {
                app.active_tab = Some(id_for_click.clone());
                app.ui_state.active_tab = Some(id_for_click.clone());
            })
            .child(
                text(tab_id.as_str())
                    .font(TextStyle::new(12.0, if active { 600.0 } else { 400.0 }).lh(16.0))
                    .color(if active {
                        t.text_primary
                    } else {
                        t.text_secondary
                    }),
            );

        if show_close {
            let id_for_close = tab_id.clone();
            tab_el = tab_el.child(
                row()
                    .key(format!("tab-close-{tab_id}"))
                    .size(16.0, 16.0)
                    .radius(3.0)
                    .center()
                    .hover_fill(t.hover_surface)
                    .cursor(Cursor::Pointer)
                    .role("button")
                    .label(format!("Close {tab_id}"))
                    .hit()
                    .on_press(move |app: &mut PgnativeApp| {
                        app.close_tab(&id_for_close);
                    })
                    .child(icon(&icons::CLOSE, 10.0).color(t.text_faint).a11y_hidden()),
            );
        }

        tab_bar = tab_bar
            .child(tab_el)
            .child(rune::el().w(1.0).h_full().fill(t.border).a11y_hidden());
    }

    // Compact + button right next to the last tab
    let new_tab_btn = row()
        .key("tab-add-btn")
        .size(26.0, 26.0)
        .ml(4.0)
        .radius(t.radius_sm)
        .center()
        .hover_fill(t.hover_surface)
        .cursor(Cursor::Pointer)
        .role("button")
        .label("New SQL tab")
        .hit()
        .on_press(|app: &mut PgnativeApp| app.create_new_tab())
        .child(
            icon(&icons::PLUS, 13.0)
                .color(t.text_secondary)
                .a11y_hidden(),
        );
    tab_bar = tab_bar.child(new_tab_btn);

    let mut editor_col = col()
        .key("editor-section")
        .w_full()
        .fill(t.input)
        .child(tab_bar);

    let Some(active_id) = s.active_tab.as_deref() else {
        return editor_col.child(
            col().px(16.0).py(20.0).child(
                text("No open tabs. Click + to start writing SQL.")
                    .font(TextStyle::new(12.5, 400.0).lh(18.0))
                    .color(t.text_faint),
            ),
        );
    };

    let Some(tab) = s.editor_tabs.get(active_id) else {
        return editor_col;
    };

    let tab_id_for_edit = tab.id.clone();
    let tab_id_for_change = tab.id.clone();

    let highlights = Highlighter::builtin().highlight(Some("sql"), &tab.edit.text);
    let spans = t.syntax_theme().spans(&highlights, 0);

    // Line-number gutter aligned with TextAreaMetrics { padding: 10.0, lh: 20.0 }
    let actual_lines = tab.edit.text.bytes().filter(|&b| b == b'\n').count() + 1;
    let gutter_lines = actual_lines.clamp(7, 9);
    let mut gutter = col()
        .key("editor-line-gutter")
        .w(36.0)
        .py(10.0)
        .pr(8.0)
        .pl(4.0)
        .fill(t.panel)
        .border_sides([0.0, 1.0, 0.0, 0.0], t.border)
        .a11y_hidden();

    for line_no in 1..=gutter_lines {
        gutter = gutter.child(
            text(line_no.to_string())
                .font(TextStyle::new(12.0, 400.0).mono().lh(20.0))
                .color(t.text_faint)
                .align(Align::End)
                .w_full(),
        );
    }

    let sql_area = TextArea::new(&tab.edit)
        .plain()
        .label("SQL query editor")
        .placeholder("SELECT * FROM ...")
        .width(None)
        .rows(7)
        .max_height(200.0)
        .scroll_bar(true)
        .return_inserts_newline(true)
        .spans(spans)
        .on_edit_opt(move |app: &mut PgnativeApp| {
            app.editor_tabs
                .get_mut(&tab_id_for_edit)
                .map(|tab| &mut tab.edit)
        })
        .on_change(move |app: &mut PgnativeApp, _| {
            app.on_editor_changed(&tab_id_for_change);
        })
        .on_submit(|app: &mut PgnativeApp, _| {
            app.execute_active_tab();
        })
        .build(k);

    let editor_surface = row()
        .key("editor-surface")
        .w_full()
        .fill(t.input)
        .child(gutter)
        .child(
            col()
                .key("editor-input-wrap")
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(sql_area),
        );

    editor_col = editor_col.child(editor_surface);

    // Schema-aware completion popup
    if let Some(popup) = build_completion_popup(s, &t, tab) {
        editor_col = editor_col.child(
            col()
                .key("completion-wrap")
                .pl(44.0)
                .pr(12.0)
                .pb(8.0)
                .fill(t.input)
                .child(popup),
        );
    }

    // Integrated Editor Action Strip
    let is_running = s.active_query.is_some();
    let run_btn = Button::new("Run")
        .control_size(ControlSize::Small)
        .icon(&icons::PLAY)
        .skin(t.primary_button_skin(k))
        .disabled(s.active_connection.is_none())
        .shortcut("Ctrl+Enter")
        .show_shortcut()
        .on_press(|app: &mut PgnativeApp| app.execute_active_tab())
        .build(k);

    let cancel_btn = if is_running {
        Button::new("Cancel")
            .control_size(ControlSize::Small)
            .icon(&icons::STOP)
            .skin(t.danger_button_skin(k))
            .shortcut("Esc")
            .on_press(|app: &mut PgnativeApp| app.cancel_active_query())
            .build(k)
    } else {
        Button::new("Cancel")
            .control_size(ControlSize::Small)
            .icon(&icons::STOP)
            .variant(ButtonVariant::Ghost)
            .disabled(true)
            .shortcut("Esc")
            .on_press(|app: &mut PgnativeApp| app.cancel_active_query())
            .build(k)
    };

    let (ln, col_pos) = caret_line_col(&tab.edit.text, tab.edit.focus);
    let caret_readout = format!("Ln {ln}, Col {col_pos}");

    let mut action_bar = row()
        .key("editor-action-bar")
        .w_full()
        .h(38.0)
        .px(12.0)
        .gap(8.0)
        .center_y()
        .fill(t.panel)
        .border_sides([1.0, 0.0, 1.0, 0.0], t.border)
        .child(run_btn)
        .child(cancel_btn)
        .child(spacer());

    if is_running {
        action_bar = action_bar
            .child(
                text("Running query...")
                    .font(TextStyle::new(11.5, 500.0).lh(16.0))
                    .color(t.accent),
            )
            .child(rune::el().w(1.0).h(12.0).fill(t.border).a11y_hidden());
    } else if s.active_connection.is_none() {
        action_bar = action_bar
            .child(
                text("Not connected")
                    .font(TextStyle::new(11.5, 400.0).lh(16.0))
                    .color(t.text_faint),
            )
            .child(rune::el().w(1.0).h(12.0).fill(t.border).a11y_hidden());
    }

    action_bar = action_bar.child(
        text(caret_readout)
            .font(TextStyle::new(11.5, 400.0).mono().lh(16.0))
            .color(t.text_faint),
    );

    editor_col.child(action_bar)
}

fn build_completion_popup(
    s: &PgnativeApp,
    t: &crate::ui::theme::Theme,
    tab: &EditorTab,
) -> Option<El> {
    let schema = s.schema.as_deref()?;
    let engine = s.completion_engine_for(schema);
    let cursor_bytes = tab.edit.focus.min(tab.edit.text.len());
    let before = tab.edit.text.get(..cursor_bytes)?;
    let (prefix, dot_target) = completion_target(before);
    if prefix.is_empty() && dot_target.is_none() {
        return None;
    }

    let aliases = extract_aliases_with_model(&tab.edit.text, cursor_bytes, schema);
    let completions = completions_for(&engine, &prefix, &aliases, dot_target.as_deref());
    if completions.is_empty() {
        return None;
    }

    let tab_id = tab.id.clone();
    let prefix_len = prefix.len();

    let mut box_el = col()
        .key("completion-popup")
        .w_full()
        .max_w(380.0)
        .fill(t.elevated)
        .border(1.0, t.border)
        .radius(t.radius_md)
        .shadow(8.0, 24.0, t.shadow)
        .px(6.0)
        .py(6.0)
        .gap(2.0)
        .role("listbox")
        .label("SQL completions");

    for (idx, item) in completions.iter().take(8).enumerate() {
        let (kind_chip, kind_label, kind_color) = match item.kind {
            CompletionKind::Column => ("Col", "Column", t.accent),
            CompletionKind::Table => ("Tbl", "Table", t.badge_table),
            CompletionKind::Schema => ("Sch", "Schema", t.badge_mview),
            CompletionKind::Function => ("Fn", "Function", t.text_secondary),
        };
        let insert_text = item.insert_text.clone();
        let tab_for_pick = tab_id.clone();
        let item_row = row()
            .key(format!("completion-item-{idx}"))
            .w_full()
            .px(8.0)
            .py(4.0)
            .radius(t.radius_sm)
            .center_y()
            .fill(if idx == 0 {
                t.accent_dim
            } else {
                rune::Color::TRANSPARENT
            })
            .hover_fill(t.hover_surface)
            .cursor(Cursor::Pointer)
            .role("option")
            .a11y_selected(idx == 0)
            .label(format!("{} ({kind_label})", item.label))
            .hit()
            .on_press(move |app: &mut PgnativeApp| {
                app.apply_completion(&tab_for_pick, cursor_bytes, prefix_len, &insert_text);
            })
            .child(
                text(item.label.as_str())
                    .font(TextStyle::new(12.0, 600.0).mono().lh(16.0))
                    .color(t.text_primary),
            )
            .child(spacer())
            .child(
                row()
                    .px(6.0)
                    .py(1.0)
                    .radius(3.0)
                    .fill(kind_color.alpha(0.14))
                    .child(
                        text(kind_chip)
                            .font(TextStyle::new(10.5, 600.0).mono().lh(14.0))
                            .color(kind_color),
                    ),
            );
        box_el = box_el.child(item_row);
    }

    if completions.len() > 8 {
        box_el = box_el.child(
            col().px(8.0).pt(2.0).child(
                text(format!("+{} more", completions.len() - 8))
                    .font(TextStyle::new(11.0, 400.0).lh(15.0))
                    .color(t.text_faint),
            ),
        );
    }

    Some(box_el)
}

#[cfg(test)]
mod tests {
    use super::{caret_line_col, completion_target};

    #[test]
    fn caret_position_tracks_lines_and_columns() {
        assert_eq!(caret_line_col("SELECT 1;", 0), (1, 1));
        assert_eq!(caret_line_col("SELECT 1;", 9), (1, 10));
        assert_eq!(caret_line_col("SELECT *\nFROM users;", 9), (2, 1));
        assert_eq!(caret_line_col("SELECT *\nFROM users;", 14), (2, 6));
    }

    #[test]
    fn target_plain_prefix() {
        assert_eq!(completion_target("SELECT us"), ("us".into(), None));
    }

    #[test]
    fn target_dot_lists_all_columns() {
        assert_eq!(
            completion_target("SELECT u."),
            (String::new(), Some("u".into()))
        );
    }

    #[test]
    fn target_dot_with_prefix() {
        assert_eq!(completion_target("SELECT u.em WHERE 1"), ("1".into(), None));
        assert_eq!(
            completion_target("SELECT u.em"),
            ("em".into(), Some("u".into()))
        );
    }

    #[test]
    fn target_trailing_space_is_empty() {
        assert_eq!(
            completion_target("SELECT * FROM users u WHERE "),
            (String::new(), None)
        );
    }

    #[test]
    fn target_chained_dots_take_innermost() {
        assert_eq!(
            completion_target("SELECT a.b.c"),
            ("c".into(), Some("b".into()))
        );
    }

    #[test]
    fn target_strips_quotes() {
        assert_eq!(completion_target("SELECT \"my"), ("my".into(), None));
    }

    #[test]
    fn target_empty_is_empty() {
        assert_eq!(completion_target(""), (String::new(), None));
    }
}
