//! Crisp geometric 16x16 SVG vector icons for pgNative's workbench chrome.
//!
//! All icons use `stroke="currentColor"` with `stroke-width="1.35"` so Rune
//! tints them seamlessly across dark and light themes.

use rune::Icon;

/// Play triangle for running SQL queries.
pub static PLAY: Icon = Icon {
    name: "play",
    view: 16.0,
    body: r#"<path d="M4.75 3.25L12.5 8L4.75 12.75V3.25Z" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round"/>"#,
};

/// Rounded stop square for cancelling an active query.
pub static STOP: Icon = Icon {
    name: "stop",
    view: 16.0,
    body: r#"<rect x="4" y="4" width="8" height="8" rx="1.5" fill="none" stroke="currentColor" stroke-width="1.35"/>"#,
};

/// Circular arrows for refreshing database schema metadata.
pub static REFRESH: Icon = Icon {
    name: "refresh",
    view: 16.0,
    body: r#"<path d="M13 8A5 5 0 1 1 11.54 4.46L13 6M13 3V6H10" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// Layered database cylinder for connections and branding.
pub static DATABASE: Icon = Icon {
    name: "database",
    view: 16.0,
    body: r#"<ellipse cx="8" cy="4.25" rx="4.75" ry="1.75" fill="none" stroke="currentColor" stroke-width="1.35"/><path d="M3.25 4.25V11.75C3.25 12.72 5.38 13.5 8 13.5C10.62 13.5 12.75 12.72 12.75 11.75V4.25M3.25 8C3.25 8.97 5.38 9.75 8 9.75C10.62 9.75 12.75 8.97 12.75 8" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round"/>"#,
};

/// Sun glyph for switching to light mode.
pub static SUN: Icon = Icon {
    name: "sun",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="2.75" fill="none" stroke="currentColor" stroke-width="1.35"/><path d="M8 2.25V3.5M8 12.5V13.75M2.25 8H3.5M12.5 8H13.75M3.93 3.93L4.82 4.82M11.18 11.18L12.07 12.07M12.07 3.93L11.18 4.82M4.82 11.18L3.93 12.07" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round"/>"#,
};

/// Crescent moon glyph for switching to dark mode.
pub static MOON: Icon = Icon {
    name: "moon",
    view: 16.0,
    body: r#"<path d="M12.75 9.6A4.85 4.85 0 1 1 6.4 3.25A3.9 3.9 0 0 0 12.75 9.6Z" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// Left sidebar panel toggle icon for Schema Explorer.
pub static SIDEBAR_LEFT: Icon = Icon {
    name: "sidebar-left",
    view: 16.0,
    body: r#"<rect x="2.25" y="2.75" width="11.5" height="10.5" rx="1.75" fill="none" stroke="currentColor" stroke-width="1.35"/><path d="M6.25 2.75V13.25" fill="none" stroke="currentColor" stroke-width="1.35"/>"#,
};

/// Right sidebar panel toggle icon for Query History.
pub static SIDEBAR_RIGHT: Icon = Icon {
    name: "sidebar-right",
    view: 16.0,
    body: r#"<rect x="2.25" y="2.75" width="11.5" height="10.5" rx="1.75" fill="none" stroke="currentColor" stroke-width="1.35"/><path d="M9.75 2.75V13.25" fill="none" stroke="currentColor" stroke-width="1.35"/>"#,
};

/// Downward tray arrow for CSV export.
pub static DOWNLOAD: Icon = Icon {
    name: "download",
    view: 16.0,
    body: r#"<path d="M8 2.75V10.25M5.25 7.5L8 10.25L10.75 7.5M3 12.75H13" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// Downward chevron for closed drawers.
pub static CHEVRON_DOWN: Icon = Icon {
    name: "chevron-down",
    view: 16.0,
    body: r#"<path d="M4.5 6.25L8 9.75L11.5 6.25" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// Upward chevron for open drawers.
pub static CHEVRON_UP: Icon = Icon {
    name: "chevron-up",
    view: 16.0,
    body: r#"<path d="M4.5 9.75L8 6.25L11.5 9.75" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// Plus glyph for adding a new SQL editor tab.
pub static PLUS: Icon = Icon {
    name: "plus",
    view: 16.0,
    body: r#"<path d="M8 3.5V12.5M3.5 8H12.5" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round"/>"#,
};

/// Close X glyph for closing tabs and drawers.
pub static CLOSE: Icon = Icon {
    name: "close",
    view: 16.0,
    body: r#"<path d="M4.5 4.5L11.5 11.5M11.5 4.5L4.5 11.5" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round"/>"#,
};

/// Diagonal arrow for quick-querying a relation from the explorer.
pub static ARROW_UP_RIGHT: Icon = Icon {
    name: "arrow-up-right",
    view: 16.0,
    body: r#"<path d="M5 11L11 5M6.25 5H11V9.75" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// Minimal 2x2 grid outline for database tables.
pub static TABLE: Icon = Icon {
    name: "table",
    view: 16.0,
    body: r#"<rect x="2.5" y="3" width="11" height="10" rx="1.5" fill="none" stroke="currentColor" stroke-width="1.25"/><path d="M2.5 6.75H13.5M7.25 6.75V13" fill="none" stroke="currentColor" stroke-width="1.25"/>"#,
};

/// Layered diamond outline for views and materialized views.
pub static VIEW: Icon = Icon {
    name: "view",
    view: 16.0,
    body: r#"<path d="M8 2.75L13.25 5.75L8 8.75L2.75 5.75L8 2.75Z" fill="none" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round"/><path d="M2.75 9.25L8 12.25L13.25 9.25" fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// Minimal key glyph for primary key columns.
pub static KEY: Icon = Icon {
    name: "key",
    view: 16.0,
    body: r#"<circle cx="5.75" cy="8" r="2.5" fill="none" stroke="currentColor" stroke-width="1.25"/><path d="M8.25 8H13.25M11.5 8V10M13.25 8V9.75" fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round"/>"#,
};
