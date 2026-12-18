//! Floating Apple Liquid Glass right-hand Query History sidebar backed by FTS search.

use rune::{
    col, el, row, spacer, text, BackdropBlur, Color, Cursor, El, ScrollSpec, Span, TextStyle,
};
use rune_kit::syntax::Highlighter;
use rune_kit::{Kit, TextInput};

use crate::ui::theme::{Theme, SPRING_PRESS_DOWN, SPRING_PRESS_UP};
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

/// Highlight all history entries once per `(history_results_gen, is_dark)` change.
#[must_use]
pub(crate) fn highlight_history_entries(
    entries: &[String],
    is_dark: bool,
) -> Vec<(String, Vec<Span>)> {
    let syntax_theme = Theme::cached_syntax_theme(is_dark);
    let highlighter = Highlighter::builtin();
    entries
        .iter()
        .map(|entry| {
            let preview = truncate_preview(entry);
            let highlights = highlighter.highlight(Some("sql"), &preview);
            let spans = syntax_theme.spans(&highlights, 0);
            (preview, spans)
        })
        .collect()
}

/// Render the floating right-hand query history squircle card.
#[must_use]
pub fn view_history(s: &PgnativeApp, k: &Kit) -> El {
    let t = Theme::for_kit(k);

    let mut header = row()
        .key("history-header")
        .w_full()
        .h(46.0)
        .px(14.0)
        .center_y()
        .child(
            text("History")
                .font(TextStyle::new(13.5, 600.0).lh(18.0))
                .color(t.text_primary),
        );

    if !s.history_results.is_empty() {
        header = header.child(spacer()).child(
            row()
                .h(20.0)
                .px(8.0)
                .center_y()
                .radius(999.0)
                .fill(t.field_bg)
                .child(
                    text(format!("{}", s.history_results.len()))
                        .font(TextStyle::new(11.0, 500.0).mono().lh(14.0))
                        .color(t.text_secondary),
                ),
        );
    }

    let search_input = TextInput::new(&s.history_edit)
        .label("Search query history")
        .placeholder("Search history...")
        .width(None)
        .clear_button()
        .on_edit(|app: &mut PgnativeApp| &mut app.history_edit)
        .on_change(|app: &mut PgnativeApp, _| {
            app.history_query.clone_from(&app.history_edit.text);
            app.bump_history();
            app.controller.send_command(AppCommand::HistorySearch {
                query: app.history_query.clone(),
            });
        })
        .on_action(|app: &mut PgnativeApp, _| {
            app.history_edit.replace_text("");
            app.history_query.clear();
            app.bump_history();
            app.controller.send_command(AppCommand::HistorySearch {
                query: String::new(),
            });
        })
        .build(k)
        .radius(999.0);

    let search = col()
        .key("history-search-wrap")
        .px(12.0)
        .pb(10.0)
        .child(search_input);

    let content = if s.history_results.is_empty() {
        let msg = if s.history_query.is_empty() {
            "No history yet. Run a query to record it here."
        } else {
            "No matching queries."
        };
        col().key("history-empty").px(14.0).py(12.0).child(
            text(msg)
                .font(TextStyle::new(12.0, 400.0).lh(18.0))
                .color(t.text_faint)
                .wrap(),
        )
    } else {
        let cached_previews = s.highlighted_history_previews(t.is_dark);
        let mut list = col().key("history-list").w_full().px(8.0).pb(12.0);
        for (idx, (entry, (preview, spans))) in s
            .history_results
            .iter()
            .zip(cached_previews.iter())
            .enumerate()
        {
            if idx > 0 {
                list = list.child(
                    col()
                        .px(10.0)
                        .py(2.0)
                        .a11y_hidden()
                        .child(el().w_full().h(1.0).fill(t.border.alpha(0.55))),
                );
            }
            let full_sql = entry.clone();
            let item = col()
                .key(format!("history-item-{idx}"))
                .w_full()
                .fill(Color::TRANSPARENT)
                .hover_fill(t.hover_surface)
                .press_scale(0.98)
                .press_motion(SPRING_PRESS_DOWN, SPRING_PRESS_UP)
                .radius(t.radius_sm)
                .continuous_corners()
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
                    text(preview.as_str())
                        .font(TextStyle::new(11.5, 400.0).mono().lh(17.0))
                        .color(t.text_primary)
                        .spans(spans.clone())
                        .wrap(),
                );
            list = list.child(item);
        }
        list
    };

    col()
        .w(276.0)
        .h_full()
        .min_h(0.0)
        .radius(t.radius_card)
        .continuous_corners()
        .clip_rounded(t.radius_card)
        .backdrop_blur(BackdropBlur::new(24.0))
        .fill(t.glass_sidebar_bg)
        .gradient(t.glass_sheen_top, t.glass_sheen_bottom)
        .border(1.0, t.glass_rim)
        .shadow(6.0, 24.0, t.card_shadow)
        .box_shadow(t.inset_top_highlight())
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
