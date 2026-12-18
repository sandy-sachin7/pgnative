//! Layout preferences and persisted [`UiState`], separate from domain `AppState`.

use serde::{Deserialize, Serialize};

/// Persisted UI layout and search state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiState {
    /// Currently selected SQL editor tab id.
    pub active_tab: Option<String>,
    /// Horizontal splitter proportion.
    pub splitter: f32,
    /// Schema tree nodes expanded by the user.
    pub expanded_nodes: Vec<String>,
    /// Last vertical scroll offset.
    pub scroll_y: f32,
    /// Explorer relation filter text.
    pub search: String,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            active_tab: None,
            splitter: 0.3,
            expanded_nodes: vec![],
            scroll_y: 0.0,
            search: String::new(),
        }
    }
}
