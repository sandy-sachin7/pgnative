//! Design tokens and dark/light themes for Rune and `rune-kit`.
//!
//! Deep ink-slate surfaces in dark mode and crisp alabaster surfaces in light
//! mode, both calibrated for WCAG AA text and border contrast.

use rune::{Color, TextStyle};
use rune_kit::syntax::SyntaxTheme;
use rune_kit::{ButtonSkin, ButtonVariant, Kit, PaletteFocus, PaletteSeed, TextAreaMetrics};

/// Full design token set for pgNative's Rune UI.
#[derive(Debug, Clone)]
pub struct Theme {
    /// Farthest background (window gutters, behind panels).
    pub app_bg: Color,
    /// Panel surfaces (sidebars, top bar, grid header, footers).
    pub panel: Color,
    /// Popups, menus, modal dialogs, completion list, pills.
    pub elevated: Color,
    /// Text inputs and SQL editor surface.
    pub input: Color,
    /// Subtle alternating row fill in the results grid.
    pub row_alt: Color,
    /// Selected row highlight fill in the results grid.
    pub row_selected: Color,
    /// Subtle hover surface tint for interactive rows and ghost buttons.
    pub hover_surface: Color,
    /// Soft pill background behind `NULL` tags and keycaps.
    pub null_bg: Color,
    /// 1pt borders, separators, inactive widget outlines.
    pub border: Color,
    /// Elevation shadow color for floating popups and modals.
    pub shadow: Color,
    /// Primary text.
    pub text_primary: Color,
    /// Secondary text (labels, footers, metadata).
    pub text_secondary: Color,
    /// Muted text (counts, hints, NULL markers, line numbers).
    pub text_faint: Color,
    /// Primary accent (active tab, focus rings, primary actions).
    pub accent: Color,
    /// Accent hover/pressed tint.
    pub accent_hover: Color,
    /// Translucent accent for selection and active backgrounds.
    pub accent_dim: Color,
    /// Success / connected / active transaction.
    pub success: Color,
    /// Warning / materialized view / schema badge.
    pub warn: Color,
    /// Danger / errors / failed transaction.
    pub danger: Color,
    /// Semantic tint for table chips.
    pub badge_table: Color,
    /// Semantic tint for view chips.
    pub badge_view: Color,
    /// Semantic tint for materialized view chips.
    pub badge_mview: Color,
    /// Corner radius for small widgets (buttons, inputs, chips).
    pub radius_sm: f32,
    /// Corner radius for cards and popups.
    pub radius_md: f32,
    /// Corner radius for modals.
    pub radius_lg: f32,
    /// Whether this theme is dark mode.
    pub is_dark: bool,
}

impl Theme {
    /// Dark-first default theme: deep ink-slate surfaces with crisp blue accent.
    #[must_use]
    pub fn dark() -> Self {
        let accent = Color::srgb_u8(79, 156, 249);
        let accent_dim = Color::srgba_u8(79, 156, 249, 41);
        let success = Color::srgb_u8(52, 211, 153);
        let warn = Color::srgb_u8(245, 158, 11);
        Self {
            app_bg: Color::srgb_u8(11, 15, 23),
            panel: Color::srgb_u8(17, 22, 34),
            elevated: Color::srgb_u8(23, 30, 46),
            input: Color::srgb_u8(13, 18, 28),
            row_alt: Color::srgb_u8(15, 20, 31),
            row_selected: accent_dim,
            hover_surface: Color::srgba_u8(148, 163, 184, 24),
            null_bg: Color::srgba_u8(148, 163, 184, 28),
            border: Color::srgb_u8(36, 46, 66),
            shadow: Color::srgba_u8(3, 6, 12, 140),
            text_primary: Color::srgb_u8(230, 237, 247),
            text_secondary: Color::srgb_u8(148, 163, 184),
            text_faint: Color::srgb_u8(124, 141, 166),
            accent,
            accent_hover: Color::srgb_u8(116, 178, 251),
            accent_dim,
            success,
            warn,
            danger: Color::srgb_u8(248, 113, 113),
            badge_table: success,
            badge_view: accent,
            badge_mview: warn,
            radius_sm: 4.0,
            radius_md: 6.0,
            radius_lg: 10.0,
            is_dark: true,
        }
    }

    /// Light theme: crisp alabaster canvas with clean white cards and deep blue accent.
    #[must_use]
    pub fn light() -> Self {
        let accent = Color::srgb_u8(29, 99, 220);
        let accent_dim = Color::srgba_u8(29, 99, 220, 31);
        let success = Color::srgb_u8(5, 150, 105);
        let warn = Color::srgb_u8(217, 119, 6);
        Self {
            app_bg: Color::srgb_u8(244, 246, 249),
            panel: Color::srgb_u8(248, 250, 252),
            elevated: Color::WHITE,
            input: Color::WHITE,
            row_alt: Color::srgb_u8(248, 250, 252),
            row_selected: accent_dim,
            hover_surface: Color::srgba_u8(15, 23, 42, 14),
            null_bg: Color::srgba_u8(100, 116, 139, 24),
            border: Color::srgb_u8(221, 227, 236),
            shadow: Color::srgba_u8(15, 23, 42, 34),
            text_primary: Color::srgb_u8(17, 24, 39),
            text_secondary: Color::srgb_u8(71, 85, 105),
            text_faint: Color::srgb_u8(100, 116, 139),
            accent,
            accent_hover: Color::srgb_u8(30, 64, 175),
            accent_dim,
            success,
            warn,
            danger: Color::srgb_u8(220, 38, 38),
            badge_table: success,
            badge_view: accent,
            badge_mview: warn,
            radius_sm: 4.0,
            radius_md: 6.0,
            radius_lg: 10.0,
            is_dark: false,
        }
    }

    /// Return the dark or light token set matching a `rune-kit` [`Kit`].
    #[must_use]
    pub fn for_kit(k: &Kit) -> Self {
        if k.dark {
            Self::dark()
        } else {
            Self::light()
        }
    }

    /// Build a `rune-kit` [`Kit`] customized with pgNative's layered palette and
    /// monospace editor metrics.
    #[must_use]
    pub fn kit(&self) -> Kit {
        let mut k = Kit::from_palette_focus(
            PaletteSeed {
                bg: self.panel,
                fg: self.text_primary,
                accent: self.accent,
            },
            PaletteFocus::Accent,
        );
        k.c.page = self.app_bg;
        k.c.bg_base = self.input;
        k.c.bg_deep = self.app_bg;
        k.c.layer_01 = self.panel;
        k.c.layer_02 = self.elevated;
        k.c.border_muted = self.border;
        k.c.border_base = self.border;
        k.c.border_focus = self.accent;
        k.c.bg_accent = self.accent;
        k.c.text_base = self.text_primary;
        k.c.text_muted = self.text_secondary;
        k.c.text_faint = self.text_faint;
        k.c.text_accent = self.accent;
        k.c.icon_accent = self.accent;

        // Primary button ink: deep ink on bright blue in dark mode, white on deep blue in light mode.
        let primary_ink = if self.is_dark {
            Color::srgb_u8(11, 15, 23)
        } else {
            Color::WHITE
        };
        k.c.bg_contrast = self.accent;
        k.c.bg_icon_button_contrast = self.accent;
        k.c.text_contrast = primary_ink;
        k.c.submit_fg = primary_ink;
        k.c.submit_icon = primary_ink;

        k.c.success.fg = self.success;
        k.c.success.icon = self.success;
        k.c.warning.fg = self.warn;
        k.c.warning.icon = self.warn;
        k.c.danger.fg = self.danger;
        k.c.danger.icon = self.danger;

        k.metrics.text_area = Some(TextAreaMetrics {
            style: TextStyle::new(13.0, 400.0).mono().lh(20.0),
            padding: 10.0,
        });
        k
    }

    /// SQL syntax highlighting theme aligned with the active palette.
    #[must_use]
    pub fn syntax_theme(&self) -> SyntaxTheme {
        SyntaxTheme::from_kit(&self.kit())
    }

    /// Button skin for primary actions (Run, Connect, Commit) with WCAG AA contrast.
    #[must_use]
    pub fn primary_button_skin(&self, k: &Kit) -> ButtonSkin {
        let ink = if self.is_dark {
            Color::srgb_u8(11, 15, 23)
        } else {
            Color::WHITE
        };
        ButtonSkin::for_variant(k, ButtonVariant::Contrast)
            .fill(self.accent)
            .ink(ink)
            .icon(ink)
    }

    /// Button skin for destructive actions (Rollback + disconnect) with WCAG AA contrast.
    #[must_use]
    pub fn danger_button_skin(&self, k: &Kit) -> ButtonSkin {
        let ink = if self.is_dark {
            Color::srgb_u8(11, 15, 23)
        } else {
            Color::WHITE
        };
        ButtonSkin::for_variant(k, ButtonVariant::Contrast)
            .fill(self.danger)
            .ink(ink)
            .icon(ink)
    }

    /// Quiet toolbar toggle skin: ghost when off, accent-tinted when active.
    #[must_use]
    pub fn toolbar_toggle_skin(&self, k: &Kit, active: bool) -> ButtonSkin {
        if active {
            ButtonSkin::for_variant(k, ButtonVariant::Ghost)
                .fill(self.accent_dim)
                .ink(self.accent)
                .icon(self.accent)
        } else {
            ButtonSkin::for_variant(k, ButtonVariant::Ghost)
                .ink(self.text_secondary)
                .icon(self.text_secondary)
        }
    }
}
