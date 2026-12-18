//! Virtualized results grid powered by `El::virtual_rows`.

use std::borrow::Cow;
use std::rc::Rc;

use pgnative_results::store::StoreState;
use pgnative_results::value::{CellValue, Row};
use pgnative_results::viewport::ViewportState;
use rune::{col, el, row, spacer, text, Align, Color, Cursor, El, GrowthSpec, TextStyle};
use rune_kit::{Button, ButtonVariant, Callout, CalloutVariant, ControlSize, Kit, ScrollBar};

use crate::ui::icons;
use crate::ui::theme::{Theme, SPRING_PRESS_DOWN, SPRING_PRESS_UP};
use crate::{AppCommand, ExportFormat, PgnativeApp};

const GUTTER_WIDTH: f32 = 44.0;
const ROW_HEIGHT: f32 = 30.0;

fn column_width(header: &str, sample: Option<&CellValue>) -> f32 {
    let base: f32 = match sample {
        Some(
            CellValue::Bool(_)
            | CellValue::SmallInt(_)
            | CellValue::Int(_)
            | CellValue::BigInt(_)
            | CellValue::Float(_)
            | CellValue::Double(_)
            | CellValue::Numeric(_),
        ) => 96.0,
        Some(
            CellValue::Date(_)
            | CellValue::Time(_)
            | CellValue::Timestamp(_)
            | CellValue::TimestampTz(_),
        ) => 164.0,
        Some(CellValue::Uuid(_)) => 220.0,
        Some(
            CellValue::Text(b)
            | CellValue::Json(b)
            | CellValue::Jsonb(b)
            | CellValue::Array(b)
            | CellValue::Enum(b)
            | CellValue::Other(b),
        ) => {
            if b.len() > 14
                || header.contains("email")
                || header.contains("name")
                || header.contains("url")
            {
                184.0
            } else {
                144.0
            }
        }
        Some(CellValue::Null | CellValue::Bytea(_)) | None => {
            if header.contains("email") || header.contains("name") {
                184.0
            } else {
                132.0
            }
        }
    };
    #[allow(clippy::cast_precision_loss)]
    let header_min = (header.len() as f32) * 8.0 + 28.0;
    base.max(header_min).clamp(76.0, 260.0)
}

fn compute_column_widths(columns: &[String], first_row: Option<&Row>) -> Vec<f32> {
    columns
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let sample = first_row.and_then(|r| r.cells.get(i));
            column_width(name, sample)
        })
        .collect()
}

fn view_empty_state(s: &PgnativeApp, k: &Kit, t: &Theme) -> El {
    if s.active_query.is_some() {
        return col()
            .key("results-empty")
            .w_full()
            .grow(1.0)
            .shrink()
            .min_h(0.0)
            .center()
            .px(16.0)
            .child(
                text("Running query...")
                    .font(TextStyle::new(13.0, 500.0).lh(18.0))
                    .color(t.text_secondary),
            );
    }

    if s.active_connection.is_none() {
        let cta_label = if s.saved_connections.is_empty() {
            "New Connection"
        } else {
            "Connect"
        };
        return col()
            .key("results-empty")
            .w_full()
            .grow(1.0)
            .shrink()
            .min_h(0.0)
            .center()
            .px(24.0)
            .gap(16.0)
            .child(
                col()
                    .center_y()
                    .gap(6.0)
                    .child(
                        text("No Active Connection")
                            .font(TextStyle::new(17.0, 600.0).lh(22.0))
                            .color(t.text_primary)
                            .align(Align::Center),
                    )
                    .child(
                        text(
                            "Connect to a PostgreSQL database to run queries and inspect results.",
                        )
                        .font(TextStyle::new(13.0, 400.0).lh(19.0))
                        .color(t.text_secondary)
                        .align(Align::Center),
                    ),
            )
            .child(
                Button::new(cta_label)
                    .control_size(ControlSize::Large)
                    .skin(t.primary_button_skin(k))
                    .on_press(|app: &mut PgnativeApp| {
                        app.open_connections_modal();
                    })
                    .build(k)
                    .radius(999.0)
                    .gradient(Color::srgba_u8(255, 255, 255, 42), Color::TRANSPARENT)
                    .shadow(4.0, 14.0, t.accent_shadow)
                    .press_scale(0.97)
                    .press_motion(SPRING_PRESS_DOWN, SPRING_PRESS_UP),
            )
            .child(
                text("Ctrl+Enter to run · F5 to refresh · Esc to cancel")
                    .font(TextStyle::new(12.0, 400.0).lh(16.0))
                    .color(t.text_faint)
                    .align(Align::Center),
            );
    }

    col()
        .key("results-empty")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .center()
        .px(24.0)
        .gap(6.0)
        .child(
            text("Ready to query")
                .font(TextStyle::new(15.0, 500.0).lh(20.0))
                .color(t.text_primary),
        )
        .child(
            text("Press Ctrl+Enter or click Run to execute the active tab.")
                .font(TextStyle::new(13.0, 400.0).lh(19.0))
                .color(t.text_secondary),
        )
}

/// Render the query error banner, virtualized results grid, and footer bar.
#[must_use]
pub fn view_results(s: &PgnativeApp, k: &Kit, min_viewport_w: f32) -> El {
    let t = Theme::for_kit(k);
    let is_dark = k.dark;
    let store_guard = s.store.read();
    let columns = store_guard.columns();
    let total_rows = store_guard.len();
    let store_state = store_guard.state();
    let first_row = store_guard.get(0);
    drop(store_guard);

    let mut container = col()
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .fill(t.content_bg);

    if let Some(err) = &s.query_error {
        container = container.child(
            col().key("query-error-wrap").px(12.0).pt(10.0).child(
                Callout::new()
                    .variant(CalloutVariant::Danger)
                    .role("alert")
                    .title("Query error")
                    .description(err.clone())
                    .build(k),
            ),
        );
    }

    if total_rows == 0 && columns.is_empty() {
        if s.query_error.is_none() {
            container = container.child(view_empty_state(s, k, &t));
        } else {
            container = container.child(
                col()
                    .key("results-error-spacer")
                    .w_full()
                    .grow(1.0)
                    .shrink()
                    .min_h(0.0),
            );
        }
    } else {
        let col_widths: Rc<[f32]> = Rc::from(compute_column_widths(&columns, first_row.as_deref()));
        let content_width: f32 = GUTTER_WIDTH + col_widths.iter().sum::<f32>();
        let grid_width: f32 = content_width.max(min_viewport_w);

        // Sticky column header band (32pt, clean Numbers/Sheets typography without vertical grid clutter)
        let mut header_row = row()
            .key("results-header-row")
            .w(grid_width)
            .h(32.0)
            .fill(t.row_stripe)
            .border_sides([0.0, 0.0, 1.0, 0.0], t.border)
            .sticky_top(0.0)
            .center_y()
            .child(
                row().w(GUTTER_WIDTH).h_full().px(10.0).center_y().child(
                    text("#")
                        .font(TextStyle::new(11.5, 500.0).mono().lh(16.0))
                        .color(t.text_faint)
                        .align(Align::End)
                        .w_full(),
                ),
            );

        for (idx, name) in columns.iter().enumerate() {
            let w = col_widths[idx];
            header_row = header_row.child(
                row()
                    .key(format!("col-hdr-{idx}"))
                    .w(w)
                    .h_full()
                    .px(10.0)
                    .center_y()
                    .child(
                        text(name.as_str())
                            .font(TextStyle::new(12.0, 500.0).lh(16.0))
                            .color(t.text_secondary)
                            .truncate(),
                    ),
            );
        }

        // Trailing spacer cell so header border & surface span 100% width
        header_row = header_row.child(el().grow(1.0).h_full().a11y_hidden());

        let widths_for_rows = Rc::clone(&col_widths);
        let virtual_rows = col()
            .key("results-vrows")
            .w(grid_width)
            .growth(GrowthSpec::default())
            .virtual_rows::<PgnativeApp>(
                total_rows,
                ROW_HEIGHT,
                |_app, idx| Cow::Owned(format!("row-{idx}")),
                move |app, idx| build_result_row(app, is_dark, idx, &widths_for_rows, grid_width),
            );

        let grid_viewport = col()
            .key("results-viewport")
            .w_full()
            .grow(1.0)
            .shrink()
            .min_h(0.0)
            .scroll_xy()
            .child(header_row)
            .child(virtual_rows)
            .scroll_bars_xy(k);

        container = container.child(grid_viewport);
    }

    // Clean 36pt bottom footer bar
    let status_label = match store_state {
        StoreState::Streaming => {
            if s.active_query.is_some() {
                format!("Streaming: {total_rows} rows")
            } else {
                format!("{total_rows} rows")
            }
        }
        StoreState::Complete { total } => {
            if usize::try_from(total).unwrap_or(usize::MAX) > total_rows {
                format!("Showing {total_rows} of {total} rows (truncated: export CSV for all)")
            } else {
                format!("{total_rows} rows")
            }
        }
        StoreState::Error => "Query failed".to_owned(),
        StoreState::Cancelled { received } => format!("Cancelled: {received} rows"),
    };

    let export_target = s.active_query.or(s.last_completed_query);
    let can_export = export_target.is_some() && total_rows > 0;
    let mut footer = row()
        .key("results-footer")
        .w_full()
        .h(36.0)
        .px(16.0)
        .gap(10.0)
        .center_y()
        .fill(t.content_bg)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.border)
        .child(
            text(status_label)
                .font(TextStyle::new(11.5, 500.0).mono().lh(16.0))
                .color(t.text_secondary),
        );

    if let Some(export_msg) = &s.export_status {
        footer = footer.child(
            text(export_msg.as_str())
                .font(TextStyle::new(11.5, 400.0).lh(16.0))
                .color(t.text_faint),
        );
    }

    let export_btn = if can_export {
        Button::new("Export CSV")
            .control_size(ControlSize::Small)
            .icon(&icons::DOWNLOAD)
            .skin(t.tonal_button_skin(k))
            .on_press(move |app: &mut PgnativeApp| {
                if let Some(qid) = export_target {
                    app.export_status = None;
                    app.bump_results();
                    app.controller.send_command(AppCommand::Export {
                        query_id: qid,
                        format: ExportFormat::Csv,
                    });
                }
            })
            .build(k)
            .press_scale(0.97)
            .press_motion(SPRING_PRESS_DOWN, SPRING_PRESS_UP)
    } else {
        Button::new("Export CSV")
            .control_size(ControlSize::Small)
            .icon(&icons::DOWNLOAD)
            .variant(ButtonVariant::Ghost)
            .disabled(true)
            .on_press(|_: &mut PgnativeApp| {})
            .build(k)
    };

    footer = footer.child(spacer()).child(export_btn);

    container.child(footer)
}

fn build_result_row(
    app: &PgnativeApp,
    is_dark: bool,
    idx: usize,
    col_widths: &[f32],
    grid_width: f32,
) -> El {
    let t = if is_dark {
        Theme::dark()
    } else {
        Theme::light()
    };
    let is_selected = app.selected_row == Some(idx);
    let bg = if is_selected {
        t.row_selected
    } else if idx.is_multiple_of(2) {
        t.row_stripe
    } else {
        t.content_bg
    };

    let row_data = app.store.read().get(idx);

    let gutter_cell = row()
        .w(GUTTER_WIDTH)
        .h_full()
        .px(10.0)
        .center_y()
        .border_sides(
            if is_selected {
                [0.0, 0.0, 0.0, 2.0]
            } else {
                [0.0; 4]
            },
            t.accent,
        )
        .child(
            text(format!("{}", idx + 1))
                .font(
                    TextStyle::new(11.5, if is_selected { 500.0 } else { 400.0 })
                        .mono()
                        .lh(16.0),
                )
                .color(if is_selected { t.accent } else { t.text_faint })
                .align(Align::End)
                .w_full(),
        );

    let mut r = row()
        .w(grid_width)
        .h(ROW_HEIGHT)
        .fill(bg)
        .hover_fill(if is_selected {
            t.row_selected
        } else {
            t.hover_surface
        })
        .border_sides([0.0, 0.0, 1.0, 0.0], t.border.alpha(0.35))
        .center_y()
        .cursor(Cursor::Pointer)
        .role("row")
        .a11y_selected(is_selected)
        .hit()
        .on_press(move |state: &mut PgnativeApp| {
            state.selected_row = if state.selected_row == Some(idx) {
                None
            } else {
                Some(idx)
            };
            state.bump_results();
        })
        .child(gutter_cell);

    if let Some(row_data) = row_data {
        for (col_idx, cell) in row_data.cells.iter().enumerate() {
            let w = col_widths.get(col_idx).copied().unwrap_or(132.0);
            let cell_child = match cell {
                CellValue::Null => text("null")
                    .font(TextStyle::new(12.0, 400.0).mono().italic().lh(16.0))
                    .color(t.text_faint)
                    .align(Align::Start)
                    .w_full()
                    .truncate(),
                CellValue::Bool(b) => text(if *b { "true" } else { "false" })
                    .font(TextStyle::new(12.0, 400.0).mono().lh(16.0))
                    .color(if *b { t.text_primary } else { t.text_secondary })
                    .align(Align::Start)
                    .w_full()
                    .truncate(),
                _ => {
                    let display = format_cell(cell);
                    let align = if cell.is_textual() {
                        Align::Start
                    } else {
                        Align::End
                    };
                    text(display)
                        .font(TextStyle::new(12.0, 400.0).mono().lh(16.0))
                        .color(t.text_primary)
                        .align(align)
                        .w_full()
                        .truncate()
                }
            };

            r = r.child(row().w(w).h_full().px(10.0).center_y().child(cell_child));
        }
    } else {
        for &w in col_widths {
            r = r.child(
                row().w(w).h_full().px(10.0).center_y().child(
                    text("...")
                        .font(TextStyle::new(12.0, 400.0).mono().lh(16.0))
                        .color(t.text_faint),
                ),
            );
        }
    }

    // Trailing spacer cell so row fill and divider span 100% width
    r.child(el().grow(1.0).h_full().a11y_hidden())
}

/// Format a cell for display with a 2 KiB render cap.
/// Large values are truncated on a valid UTF-8 boundary without duplicating full buffers.
#[must_use]
pub fn format_cell(v: &CellValue) -> String {
    match v {
        CellValue::Text(b)
        | CellValue::Json(b)
        | CellValue::Jsonb(b)
        | CellValue::Array(b)
        | CellValue::Other(b)
            if b.len() > 2048 =>
        {
            let mut end = 2048.min(b.len());
            while end > 0 && end < b.len() && (b[end] & 0b1100_0000) == 0b1000_0000 {
                end -= 1;
            }
            let s = String::from_utf8_lossy(&b[..end]);
            format!("{s}... ({} bytes: expand)", b.len())
        }
        CellValue::Bytea(b) if b.len() > 2048 => {
            format!("\\x{}... ({} bytes)", hex_snippet(b, 64), b.len())
        }
        _ => v.to_display_string(),
    }
}

fn hex_snippet(b: &[u8], n: usize) -> String {
    use std::fmt::Write;
    let mut s = String::new();
    for byte in b.iter().take(n) {
        let _ = write!(s, "{byte:02x}");
    }
    s
}

/// Sync `ViewportState.offset` from a vertical scroll position in points.
pub fn sync_viewport_from_scroll(viewport: &mut ViewportState, scroll_y: f32) {
    viewport.set_offset_from_scroll(scroll_y);
}
