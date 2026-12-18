//! Design tokens and dark/light themes for Rune and `rune-kit`.
//!
//! Layered slate surfaces in dark mode and cool neutral surfaces in light mode,
//! both calibrated for WCAG AA text and border contrast.

use rune::{Color, TextStyle};
use rune_kit::syntax::SyntaxTheme;
use rune_kit::{ButtonSkin, ButtonVariant, Kit, PaletteFocus, PaletteSeed, TextAreaMetrics};

/// Full design token set for pgNative's Rune UI.
#[derive(Debug, Clone)]
pub struct Theme {
    /// Farthest background (window gutters, behind panels).
    pub app_bg: Color,
    /// Panel surfaces (side bars, top bar, cards).
    pub panel: Color,
    /// Popups, menus, modal dialogs, completion list.
    pub elevated: Color,
    /// Text inputs and editor surface.
    pub input: Color,
    /// Subtle alternating row fill in the results grid.
    pub row_alt: Color,
    /// 1pt borders, separators, inactive widget outlines.
    pub border: Color,
    /// Primary text.
    pub text_primary: Color,
    /// Secondary text (labels, footers, metadata).
    pub text_secondary: Color,
    /// Muted text (counts, hints, NULL markers).
    pub text_faint: Color,
    /// Primary accent (active tab, focus rings, primary actions).
    pub accent: Color,
    /// Accent hover/pressed tint.
    pub accent_hover: Color,
    /// Translucent accent for selection and active backgrounds.
    pub accent_dim: Color,
    /// Success / connected / active transaction.
    pub success: Color,
    /// Warning / schema badge.
    pub warn: Color,
    /// Danger / errors / failed transaction.
    pub danger: Color,
    /// Corner radius for small widgets (buttons, inputs).
    pub radius_sm: f32,
    /// Corner radius for cards and popups.
    pub radius_md: f32,
    /// Corner radius for modals.
    pub radius_lg: f32,
    /// Whether this theme is dark mode.
    pub is_dark: bool,
}

impl Theme {
    /// Dark-first default theme: layered slate fills with blue accent.
    #[must_use]
    pub fn dark() -> Self {
        Self {
            app_bg: Color::srgb_u8(13, 16, 22),
            panel: Color::srgb_u8(19, 24, 33),
            elevated: Color::srgb_u8(27, 34, 46),
            input: Color::srgb_u8(15, 19, 27),
            row_alt: Color::srgb_u8(22, 28, 39),
            border: Color::srgb_u8(48, 58, 76),
            text_primary: Color::srgb_u8(226, 232, 240),
            text_secondary: Color::srgb_u8(148, 163, 184),
            text_faint: Color::srgb_u8(139, 155, 176),
            accent: Color::srgb_u8(96, 165, 250),
            accent_hover: Color::srgb_u8(125, 184, 252),
            accent_dim: Color::srgba_u8(96, 165, 250, 48),
            success: Color::srgb_u8(52, 211, 153),
            warn: Color::srgb_u8(251, 191, 36),
            danger: Color::srgb_u8(248, 113, 113),
            radius_sm: 4.0,
            radius_md: 6.0,
            radius_lg: 10.0,
            is_dark: true,
        }
    }

    /// Light theme mirroring the same token structure.
    #[must_use]
    pub fn light() -> Self {
        Self {
            app_bg: Color::srgb_u8(241, 245, 249),
            panel: Color::WHITE,
            elevated: Color::WHITE,
            input: Color::srgb_u8(248, 250, 252),
            row_alt: Color::srgb_u8(248, 250, 252),
            border: Color::srgb_u8(203, 213, 225),
            text_primary: Color::srgb_u8(23, 32, 44),
            text_secondary: Color::srgb_u8(71, 85, 105),
            text_faint: Color::srgb_u8(100, 116, 139),
            accent: Color::srgb_u8(37, 99, 235),
            accent_hover: Color::srgb_u8(29, 78, 216),
            accent_dim: Color::srgba_u8(37, 99, 235, 36),
            success: Color::srgb_u8(5, 150, 105),
            warn: Color::srgb_u8(180, 83, 9),
            danger: Color::srgb_u8(220, 38, 38),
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

        // Primary button ink: dark slate on bright blue in dark mode, white on deep blue in light mode.
        let primary_ink = if self.is_dark {
            Color::srgb_u8(13, 16, 22)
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
            Color::srgb_u8(13, 16, 22)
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
            Color::srgb_u8(13, 16, 22)
        } else {
            Color::WHITE
        };
        ButtonSkin::for_variant(k, ButtonVariant::Contrast)
            .fill(self.danger)
            .ink(ink)
            .icon(ink)
    }
}
