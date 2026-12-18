//! Virtualized results grid powered by `El::virtual_rows`.

use std::borrow::Cow;
use std::rc::Rc;

use pgnative_results::store::StoreState;
use pgnative_results::value::{CellValue, Row};
use pgnative_results::viewport::ViewportState;
use rune::{col, row, spacer, text, Align, El, GrowthSpec, TextStyle};
use rune_kit::{Button, ButtonVariant, Callout, CalloutVariant, ControlSize, Kit, ScrollBar};

use crate::{AppCommand, ExportFormat, PgnativeApp};

const GUTTER_WIDTH: f32 = 44.0;
const ROW_HEIGHT: f32 = 26.0;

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
        ) => 92.0,
        Some(
            CellValue::Date(_)
            | CellValue::Time(_)
            | CellValue::Timestamp(_)
            | CellValue::TimestampTz(_),
        ) => 160.0,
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
                175.0
            } else {
                140.0
            }
        }
        Some(CellValue::Null | CellValue::Bytea(_)) | None => {
            if header.contains("email") || header.contains("name") {
                175.0
            } else {
                130.0
            }
        }
    };
    #[allow(clippy::cast_precision_loss)]
    let header_min = (header.len() as f32) * 8.0 + 24.0;
    base.max(header_min).clamp(72.0, 260.0)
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

/// Render the query error banner, virtualized results grid, and footer bar.
#[must_use]
pub fn view_results(s: &PgnativeApp, k: &Kit) -> El {
    let t = crate::ui::theme::Theme::for_kit(k);
    let is_dark = k.dark;
    let store_guard = s.store.read();
    let columns = store_guard.columns();
    let total_rows = store_guard.len();
    let store_state = store_guard.state();
    let first_snap = store_guard.snapshot_range(0, 1);
    drop(store_guard);

    let mut container = col()
        .key("results-section")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .fill(t.app_bg);

    if let Some(err) = &s.query_error {
        container = container.child(
            col().key("query-error-wrap").px(10.0).pt(8.0).child(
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
            let empty_msg = if s.active_query.is_some() {
                "Running query..."
            } else {
                "No rows yet. Connect and press Ctrl+Enter to run a query."
            };
            container = container.child(
                col()
                    .key("results-empty")
                    .w_full()
                    .grow(1.0)
                    .shrink()
                    .min_h(0.0)
                    .center()
                    .px(16.0)
                    .child(
                        text(empty_msg)
                            .font(TextStyle::new(12.5, 400.0).lh(18.0))
                            .color(t.text_faint),
                    ),
            );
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
        let col_widths: Rc<[f32]> = Rc::from(compute_column_widths(&columns, first_snap.first()));
        let grid_width: f32 = GUTTER_WIDTH + col_widths.iter().sum::<f32>();

        // Sticky column header band
        let mut header_row = row()
            .key("results-header-row")
            .w(grid_width)
            .h(28.0)
            .fill(t.panel)
            .border_sides([0.0, 0.0, 1.0, 0.0], t.border)
            .center_y()
            .child(
                row()
                    .w(GUTTER_WIDTH)
                    .h_full()
                    .px(8.0)
                    .center_y()
                    .border_sides([0.0, 1.0, 0.0, 0.0], t.border)
                    .child(
                        text("#")
                            .font(TextStyle::new(11.0, 600.0).mono().lh(16.0))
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
                    .px(8.0)
                    .center_y()
                    .border_sides([0.0, 1.0, 0.0, 0.0], t.border)
                    .child(
                        text(name.as_str())
                            .font(TextStyle::new(11.5, 600.0).lh(16.0))
                            .color(t.text_secondary)
                            .truncate(),
                    ),
            );
        }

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

    // Footer bar: row count, store state, CSV export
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
    let mut footer = row()
        .key("results-footer")
        .w_full()
        .px(10.0)
        .py(6.0)
        .gap(10.0)
        .center_y()
        .fill(t.panel)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.border)
        .child(
            text(status_label)
                .font(TextStyle::new(11.5, 500.0).lh(16.0))
                .color(t.text_secondary),
        );

    if let Some(export_msg) = &s.export_status {
        footer = footer.child(
            text(export_msg.as_str())
                .font(TextStyle::new(11.5, 400.0).lh(16.0))
                .color(t.text_faint),
        );
    }

    footer = footer.child(spacer()).child(
        Button::new("Export CSV")
            .control_size(ControlSize::Small)
            .variant(ButtonVariant::Outline)
            .disabled(export_target.is_none() || total_rows == 0)
            .on_press(move |app: &mut PgnativeApp| {
                if let Some(qid) = export_target {
                    app.export_status = None;
                    app.controller.send_command(AppCommand::Export {
                        query_id: qid,
                        format: ExportFormat::Csv,
                    });
                }
            })
            .build(k),
    );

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
        crate::ui::theme::Theme::dark()
    } else {
        crate::ui::theme::Theme::light()
    };
    let bg = if idx.is_multiple_of(2) {
        t.row_alt
    } else {
        t.app_bg
    };

    let snap = {
        let guard = app.store.read();
        guard.snapshot_range(idx, 1)
    };
    let row_data = snap.first();

    let mut r = row()
        .w(grid_width)
        .h(ROW_HEIGHT)
        .fill(bg)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.border.alpha(0.35))
        .center_y()
        .child(
            row()
                .w(GUTTER_WIDTH)
                .h_full()
                .px(8.0)
                .center_y()
                .border_sides([0.0, 1.0, 0.0, 0.0], t.border.alpha(0.5))
                .child(
                    text(format!("{}", idx + 1))
                        .font(TextStyle::new(11.0, 400.0).mono().lh(16.0))
                        .color(t.text_faint)
                        .align(Align::End)
                        .w_full(),
                ),
        );

    if let Some(row_data) = row_data {
        for (col_idx, cell) in row_data.cells.iter().enumerate() {
            let w = col_widths.get(col_idx).copied().unwrap_or(130.0);
            let is_null = cell.is_null();
            let display = format_cell(cell);
            let style = if is_null {
                TextStyle::new(12.0, 400.0).mono().italic().lh(16.0)
            } else {
                TextStyle::new(12.0, 400.0).mono().lh(16.0)
            };
            let color = if is_null {
                t.text_faint
            } else {
                t.text_primary
            };
            let align = if is_null || cell.is_textual() {
                Align::Start
            } else {
                Align::End
            };
            r = r.child(
                row()
                    .w(w)
                    .h_full()
                    .px(8.0)
                    .center_y()
                    .border_sides([0.0, 1.0, 0.0, 0.0], t.border.alpha(0.35))
                    .child(
                        text(display)
                            .font(style)
                            .color(color)
                            .align(align)
                            .w_full()
                            .truncate(),
                    ),
            );
        }
    } else {
        for &w in col_widths {
            r = r.child(
                row().w(w).h_full().px(8.0).center_y().child(
                    text("...")
                        .font(TextStyle::new(12.0, 400.0).mono().lh(16.0))
                        .color(t.text_faint),
                ),
            );
        }
    }

    r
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
