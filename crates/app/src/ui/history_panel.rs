//! Query history panel backed by FTS search via `AppCommand::HistorySearch`.

use rune::{col, el, row, spacer, text, Cursor, El, ScrollSpec, TextStyle};
use rune_kit::syntax::Highlighter;
use rune_kit::{Kit, TextInput};

use crate::{AppCommand, PgnativeApp};

/// Truncate a SQL history preview at 300 bytes on a valid UTF-8 char boundary.
#[must_use]
fn truncate_preview(entry: &str) -> String {
    if entry.len() <= 300 {
        return entry.to_owned();
    }
    let mut end = 300;
    while end > 0 && !entry.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...", &entry[..end])
}

/// Render the right-hand query history sidebar.
#[must_use]
pub fn view_history(s: &PgnativeApp, k: &Kit) -> El {
    let t = crate::ui::theme::Theme::for_kit(k);
    let syntax_theme = t.syntax_theme();

    let mut header = row()
        .key("history-header")
        .w_full()
        .px(12.0)
        .pt(12.0)
        .pb(8.0)
        .center_y()
        .child(
            text("History")
                .font(TextStyle::new(12.0, 500.0).lh(16.0))
                .color(t.text_secondary),
        );

    if !s.history_results.is_empty() {
        header = header.child(spacer()).child(
            text(format!("{}", s.history_results.len()))
                .font(TextStyle::new(11.0, 500.0).mono().lh(16.0))
                .color(t.text_faint),
        );
    }

    let search = col().key("history-search-wrap").px(10.0).pb(8.0).child(
        TextInput::new(&s.history_edit)
            .label("Search query history")
            .placeholder("Search history...")
            .width(None)
            .clear_button()
            .on_edit(|app: &mut PgnativeApp| &mut app.history_edit)
            .on_change(|app: &mut PgnativeApp, _| {
                app.history_query.clone_from(&app.history_edit.text);
                app.controller.send_command(AppCommand::HistorySearch {
                    query: app.history_query.clone(),
                });
            })
            .on_action(|app: &mut PgnativeApp, _| {
                app.history_edit.replace_text("");
                app.history_query.clear();
                app.controller.send_command(AppCommand::HistorySearch {
                    query: String::new(),
                });
            })
            .build(k),
    );

    let content = if s.history_results.is_empty() {
        let msg = if s.history_query.is_empty() {
            "No history yet. Run a query to record it here."
        } else {
            "No matching queries."
        };
        col().key("history-empty").px(12.0).py(12.0).child(
            text(msg)
                .font(TextStyle::new(12.0, 400.0).lh(18.0))
                .color(t.text_faint)
                .wrap(),
        )
    } else {
        let mut list = col().key("history-list").w_full().px(6.0).pb(12.0);
        for (idx, entry) in s.history_results.iter().enumerate() {
            if idx > 0 {
                list = list.child(
                    col()
                        .px(10.0)
                        .py(2.0)
                        .a11y_hidden()
                        .child(el().w_full().h(1.0).fill(t.border.alpha(0.65))),
                );
            }
            let preview = truncate_preview(entry);
            let highlights = Highlighter::builtin().highlight(Some("sql"), &preview);
            let spans = syntax_theme.spans(&highlights, 0);
            let full_sql = entry.clone();
            let item = col()
                .key(format!("history-item-{idx}"))
                .w_full()
                .fill(rune::Color::TRANSPARENT)
                .hover_fill(t.hover_surface)
                .radius(t.radius_sm)
                .px(10.0)
                .py(8.0)
                .cursor(Cursor::Pointer)
                .role("button")
                .label(format!("Load query: {preview}"))
                .hit()
                .on_press(move |app: &mut PgnativeApp| {
                    app.load_history_entry(&full_sql);
                })
                .child(
                    text(preview)
                        .font(TextStyle::new(11.5, 400.0).mono().lh(17.0))
                        .color(t.text_primary)
                        .spans(spans)
                        .wrap(),
                );
            list = list.child(item);
        }
        list
    };

    col()
        .key("history-panel")
        .w(272.0)
        .h_full()
        .min_h(0.0)
        .fill(t.panel)
        .child(header)
        .child(search)
        .child(
            col()
                .key("history-scroll")
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(content),
        )
}
