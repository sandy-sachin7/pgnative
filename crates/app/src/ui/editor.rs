//! SQL editor tabs, syntax highlighting, and schema-aware completion popup.

use std::collections::HashMap;

use pgnative_schema::completion::{
    extract_aliases_with_model, CompletionEngine, CompletionItem, CompletionKind,
};
use pgnative_schema::model::types::RelationId;
use rune::{col, row, spacer, text, El, TextEdit, TextStyle};
use rune_kit::syntax::Highlighter;
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, TextArea};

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

/// Render the SQL editor tab bar, syntax-highlighted editor, completion list,
/// and Run/Cancel action bar.
#[must_use]
pub fn view_editor(s: &PgnativeApp, k: &Kit, _layer: &mut Vec<El>) -> El {
    let t = crate::ui::theme::Theme::for_kit(k);

    // Tab strip
    let mut tab_bar = row()
        .key("editor-tabs")
        .w_full()
        .px(10.0)
        .pt(6.0)
        .gap(4.0)
        .center_y()
        .fill(t.panel)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.border);

    for tab_id in &s.tab_order {
        let active = s.active_tab.as_deref() == Some(tab_id.as_str());
        let id_for_click = tab_id.clone();
        let tab_btn = row()
            .key(format!("tab-btn-{tab_id}"))
            .px(10.0)
            .py(6.0)
            .radius(t.radius_sm)
            .fill(if active {
                t.elevated
            } else {
                rune::Color::TRANSPARENT
            })
            .border_sides(
                if active {
                    [0.0, 0.0, 2.0, 0.0]
                } else {
                    [0.0; 4]
                },
                t.accent,
            )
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
        tab_bar = tab_bar.child(tab_btn);
    }

    tab_bar = tab_bar.child(
        Button::new("+ New Tab")
            .control_size(ControlSize::Small)
            .variant(ButtonVariant::GhostMuted)
            .on_press(|app: &mut PgnativeApp| app.create_new_tab())
            .build(k),
    );

    let mut editor_col = col()
        .key("editor-section")
        .w_full()
        .fill(t.app_bg)
        .child(tab_bar);

    let Some(active_id) = s.active_tab.as_deref() else {
        return editor_col.child(
            col().px(14.0).py(16.0).child(
                text("No open tabs. Click + New Tab to start writing SQL.")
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

    let sql_area = TextArea::new(&tab.edit)
        .label("SQL query editor")
        .placeholder("SELECT * FROM ...")
        .width(None)
        .rows(7)
        .max_height(210.0)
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

    editor_col = editor_col.child(
        col()
            .key("editor-input-wrap")
            .px(10.0)
            .pt(8.0)
            .child(sql_area),
    );

    // Schema-aware completion popup
    if let Some(popup) = build_completion_popup(s, &t, tab) {
        editor_col = editor_col.child(col().key("completion-wrap").px(10.0).pt(6.0).child(popup));
    }

    // Action bar
    let is_running = s.active_query.is_some();
    let run_btn = Button::new("Run")
        .control_size(ControlSize::Regular)
        .skin(t.primary_button_skin(k))
        .disabled(s.active_connection.is_none())
        .shortcut("Ctrl+Enter")
        .on_press(|app: &mut PgnativeApp| app.execute_active_tab())
        .build(k);

    let cancel_btn = Button::new("Cancel")
        .control_size(ControlSize::Regular)
        .variant(if is_running {
            ButtonVariant::Danger
        } else {
            ButtonVariant::Outline
        })
        .disabled(!is_running)
        .shortcut("Esc")
        .on_press(|app: &mut PgnativeApp| app.cancel_active_query())
        .build(k);

    let hint_text = if is_running {
        "Query running. Press Esc to cancel."
    } else if s.active_connection.is_some() {
        "Ctrl+Enter to run. F5 to refresh schema."
    } else {
        "Not connected. Open Connections to run queries."
    };

    let action_bar = row()
        .key("editor-action-bar")
        .w_full()
        .px(10.0)
        .py(8.0)
        .gap(8.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], t.border)
        .child(run_btn)
        .child(cancel_btn)
        .child(spacer())
        .child(
            text(hint_text)
                .font(TextStyle::new(11.5, 400.0).lh(16.0))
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
        .max_w(420.0)
        .fill(t.elevated)
        .border(1.0, t.accent)
        .radius(t.radius_md)
        .px(8.0)
        .py(6.0)
        .gap(2.0)
        .role("listbox")
        .label("SQL completions");

    for (idx, item) in completions.iter().take(8).enumerate() {
        let (kind_str, kind_color) = match item.kind {
            CompletionKind::Column => ("Column", t.accent),
            CompletionKind::Table => ("Table", t.success),
            CompletionKind::Schema => ("Schema", t.warn),
            CompletionKind::Function => ("Function", t.text_secondary),
        };
        let insert_text = item.insert_text.clone();
        let tab_for_pick = tab_id.clone();
        let item_row = row()
            .key(format!("completion-item-{idx}"))
            .w_full()
            .px(6.0)
            .py(4.0)
            .radius(t.radius_sm)
            .center_y()
            .role("option")
            .label(format!("{} ({kind_str})", item.label))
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
                text(kind_str)
                    .font(TextStyle::new(11.0, 500.0).lh(14.0))
                    .color(kind_color),
            );
        box_el = box_el.child(item_row);
    }

    if completions.len() > 8 {
        box_el = box_el.child(
            text(format!("+{} more", completions.len() - 8))
                .font(TextStyle::new(11.0, 400.0).lh(15.0))
                .color(t.text_faint),
        );
    }

    Some(box_el)
}

#[cfg(test)]
mod tests {
    use super::completion_target;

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
