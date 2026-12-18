//! Rune view layer: pure rendering over application state.
//!
//! These modules never run SQL or block on I/O; they emit commands and read
//! snapshots owned by the application layer.

/// Connection form and saved-connection controls.
pub mod connections;
/// SQL editor tabs and completion popup.
pub mod editor;
/// Schema tree explorer.
pub mod explorer;
/// Real GPU-refracting Apple Liquid Glass compositor.
pub mod glass_compositor;
/// Query history panel.
pub mod history_panel;
/// Crisp geometric vector icons.
pub mod icons;
/// Panel layout and shared [`UiState`](layout::UiState).
pub mod layout;
/// Virtualized results grid.
pub mod results;
/// Visual theme (light/dark) and `rune-kit` token bridge.
pub mod theme;
