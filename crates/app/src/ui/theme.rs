//! Design tokens and dark/light themes for Rune and `rune-kit`.
//!
//! Neutral graphite surfaces in dark mode (Apple macOS / Google Material Dark)
//! and crisp alabaster + pure white surfaces in light mode (Apple macOS /
//! Google Workspace), with a single restrained accent reserved for primary
//! actions, active tab indicator, focus rings, and row selection.

use rune::{Color, TextStyle};
use rune_kit::syntax::{Syntax, SyntaxTheme};
use rune_kit::{
    ButtonMetrics, ButtonSkin, ButtonVariant, BySize, FieldMetrics, Kit, PaletteFocus, PaletteSeed,
    TextAreaMetrics,
};

/// Full design token set for pgNative's Rune UI.
#[derive(Debug, Clone)]
pub struct Theme {
    /// Farthest background (window chrome, behind panels).
    pub app_bg: Color,
    /// Unified quiet sidebar, top bar, grid header, and footer surface.
    pub panel: Color,
    /// Main editor and results workspace surface (subtle tonal step from chrome).
    pub input: Color,
    /// Floating popovers, completion menu, modals, and bottom sheets.
    pub elevated: Color,
    /// Soft tonal background for search bars, form fields, and switcher pills.
    pub field_bg: Color,
    /// Whisper-subtle zebra stripe on the workspace surface.
    pub row_stripe: Color,
    /// Selected row tint in the results grid.
    pub row_selected: Color,
    /// Soft tonal hover fill for interactive rows and ghost controls.
    pub hover_surface: Color,
    /// Neutral tonal fill for active toolbar toggles (never accent-colored).
    pub active_toggle_bg: Color,
    /// Whisper-quiet 1pt hairlines and separators.
    pub border: Color,
    /// Soft neutral elevation shadow for floating menus and dialogs.
    pub shadow: Color,
    /// Primary text.
    pub text_primary: Color,
    /// Secondary text (labels, headers, metadata).
    pub text_secondary: Color,
    /// Muted text (counts, hints, null markers, line numbers).
    pub text_faint: Color,
    /// Single restrained accent (primary CTA, active tab indicator, focus ring, selected row).
    pub accent: Color,
    /// Accent hover tint.
    pub accent_hover: Color,
    /// Translucent accent tint.
    pub accent_dim: Color,
    /// Live connected status dot and active transaction dot.
    pub success: Color,
    /// Warning status.
    pub warn: Color,
    /// Errors and destructive rollback actions.
    pub danger: Color,
    /// Corner radius for small widgets (buttons, rows).
    pub radius_sm: f32,
    /// Corner radius for inputs, popups, and menus.
    pub radius_md: f32,
    /// Corner radius for dialogs.
    pub radius_lg: f32,
    /// Whether this theme is dark mode.
    pub is_dark: bool,
}

impl Theme {
    /// Dark theme: true neutral graphite with Apple System Blue accent.
    #[must_use]
    pub fn dark() -> Self {
        let accent = Color::srgb_u8(10, 132, 255);
        Self {
            app_bg: Color::srgb_u8(22, 22, 24),
            panel: Color::srgb_u8(22, 22, 24),
            input: Color::srgb_u8(30, 30, 32),
            elevated: Color::srgb_u8(38, 38, 41),
            field_bg: Color::srgb_u8(39, 39, 42),
            row_stripe: Color::srgb_u8(34, 34, 37),
            row_selected: Color::srgba_u8(10, 132, 255, 41),
            hover_surface: Color::srgb_u8(44, 44, 48),
            active_toggle_bg: Color::srgb_u8(50, 50, 54),
            border: Color::srgb_u8(46, 46, 50),
            shadow: Color::srgba_u8(0, 0, 0, 128),
            text_primary: Color::srgb_u8(245, 245, 247),
            text_secondary: Color::srgb_u8(161, 161, 166),
            text_faint: Color::srgb_u8(110, 110, 115),
            accent,
            accent_hover: Color::srgb_u8(59, 158, 255),
            accent_dim: Color::srgba_u8(10, 132, 255, 36),
            success: Color::srgb_u8(48, 209, 88),
            warn: Color::srgb_u8(255, 159, 10),
            danger: Color::srgb_u8(255, 69, 58),
            radius_sm: 6.0,
            radius_md: 8.0,
            radius_lg: 10.0,
            is_dark: true,
        }
    }

    /// Light theme: crisp alabaster chrome with pure white workspace and Google Blue accent.
    #[must_use]
    pub fn light() -> Self {
        let accent = Color::srgb_u8(26, 115, 232);
        Self {
            app_bg: Color::srgb_u8(245, 245, 247),
            panel: Color::srgb_u8(245, 245, 247),
            input: Color::WHITE,
            elevated: Color::WHITE,
            field_bg: Color::srgb_u8(235, 235, 240),
            row_stripe: Color::srgb_u8(250, 250, 252),
            row_selected: Color::srgba_u8(26, 115, 232, 26),
            hover_surface: Color::srgb_u8(232, 232, 237),
            active_toggle_bg: Color::srgb_u8(226, 226, 231),
            border: Color::srgb_u8(229, 229, 234),
            shadow: Color::srgba_u8(0, 0, 0, 28),
            text_primary: Color::srgb_u8(29, 29, 31),
            text_secondary: Color::srgb_u8(110, 110, 115),
            text_faint: Color::srgb_u8(134, 134, 139),
            accent,
            accent_hover: Color::srgb_u8(21, 87, 176),
            accent_dim: Color::srgba_u8(26, 115, 232, 26),
            success: Color::srgb_u8(30, 142, 62),
            warn: Color::srgb_u8(227, 116, 0),
            danger: Color::srgb_u8(217, 48, 37),
            radius_sm: 6.0,
            radius_md: 8.0,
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

    /// Build a `rune-kit` [`Kit`] customized with pgNative's neutral tonal surfaces,
    /// borderless tonal fields, button metrics, and monospace editor metrics.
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
        k.c.bg_base = self.field_bg;
        k.c.bg_deep = self.app_bg;
        k.c.layer_01 = self.panel;
        k.c.layer_02 = self.elevated;
        k.c.hover = self.hover_surface;
        k.c.border_muted = self.border;
        k.c.border_base = self.border;
        k.c.border_focus = self.accent;
        k.c.bg_accent = self.accent;
        k.c.text_base = self.text_primary;
        k.c.text_muted = self.text_secondary;
        k.c.text_faint = self.text_faint;
        k.c.text_accent = self.accent;
        k.c.icon_accent = self.accent;

        k.c.bg_contrast = self.accent;
        k.c.bg_icon_button_contrast = self.accent;
        k.c.text_contrast = Color::WHITE;
        k.c.submit_fg = Color::WHITE;
        k.c.submit_icon = Color::WHITE;

        k.c.success.fg = self.success;
        k.c.success.icon = self.success;
        k.c.warning.fg = self.warn;
        k.c.warning.icon = self.warn;
        k.c.danger.fg = self.danger;
        k.c.danger.icon = self.danger;

        // Clean borderless tonal fields at rest; crisp accent focus ring on focus.
        k.elevation = k.elevation.with_input(Vec::new());
        let field = FieldMetrics::kit(&k);
        k.metrics.field = Some(FieldMetrics {
            height: 30.0,
            large_height: 34.0,
            padding_x: 10.0,
            radius: 8.0,
            ..field
        });

        k.metrics.button = Some(BySize {
            mini: ButtonMetrics {
                height: 22.0,
                padding_x: 8.0,
                radius: 5.0,
                icon: 12.0,
            },
            small: ButtonMetrics {
                height: 28.0,
                padding_x: 10.0,
                radius: 6.0,
                icon: 14.0,
            },
            regular: ButtonMetrics {
                height: 30.0,
                padding_x: 14.0,
                radius: 6.0,
                icon: 14.0,
            },
            large: ButtonMetrics {
                height: 32.0,
                padding_x: 16.0,
                radius: 6.0,
                icon: 15.0,
            },
            extra_large: ButtonMetrics {
                height: 36.0,
                padding_x: 18.0,
                radius: 8.0,
                icon: 16.0,
            },
        });

        k.metrics.text_area = Some(TextAreaMetrics {
            style: TextStyle::new(13.0, 400.0).mono().lh(21.0),
            padding: 10.0,
        });
        k
    }

    /// Restrained SQL syntax highlighting aligned with Xcode / Google Cloud Console.
    #[must_use]
    pub fn syntax_theme(&self) -> SyntaxTheme {
        let base = SyntaxTheme::from_kit(&self.kit());
        if self.is_dark {
            base.with(Syntax::Keyword, Color::srgb_u8(121, 184, 255))
                .with(Syntax::Type, Color::srgb_u8(121, 184, 255))
                .with(Syntax::Function, Color::srgb_u8(179, 146, 240))
                .with(Syntax::String, Color::srgb_u8(133, 232, 157))
                .with(Syntax::Number, Color::srgb_u8(255, 171, 112))
                .with(Syntax::Comment, self.text_faint)
                .with(Syntax::Operator, self.text_secondary)
                .with(Syntax::Punctuation, self.text_secondary)
                .with(Syntax::Property, self.text_primary)
                .with(Syntax::Variable, self.text_primary)
        } else {
            base.with(Syntax::Keyword, Color::srgb_u8(26, 115, 232))
                .with(Syntax::Type, Color::srgb_u8(26, 115, 232))
                .with(Syntax::Function, Color::srgb_u8(111, 66, 193))
                .with(Syntax::String, Color::srgb_u8(30, 142, 62))
                .with(Syntax::Number, Color::srgb_u8(176, 96, 0))
                .with(Syntax::Comment, self.text_faint)
                .with(Syntax::Operator, self.text_secondary)
                .with(Syntax::Punctuation, self.text_secondary)
                .with(Syntax::Property, self.text_primary)
                .with(Syntax::Variable, self.text_primary)
        }
    }

    /// Solid accent primary button skin (`Run`, `Connect`, `Commit`) with crisp white ink.
    #[must_use]
    pub fn primary_button_skin(&self, k: &Kit) -> ButtonSkin {
        let mut skin = ButtonSkin::for_variant(k, ButtonVariant::Contrast)
            .fill(self.accent)
            .hover(self.accent_hover)
            .ink(Color::WHITE)
            .icon(Color::WHITE);
        skin.sheen = None;
        skin.shadows.clear();
        skin
    }

    /// Destructive action button skin (`Rollback + disconnect`, active `Cancel`).
    #[must_use]
    pub fn danger_button_skin(&self, k: &Kit) -> ButtonSkin {
        let mut skin = ButtonSkin::for_variant(k, ButtonVariant::Contrast)
            .fill(self.danger)
            .ink(Color::WHITE)
            .icon(Color::WHITE);
        skin.sheen = None;
        skin.shadows.clear();
        skin
    }

    /// Quiet neutral toolbar toggle skin: ghost when off, neutral tonal fill when active.
    #[must_use]
    pub fn toolbar_toggle_skin(&self, k: &Kit, active: bool) -> ButtonSkin {
        if active {
            ButtonSkin::for_variant(k, ButtonVariant::Ghost)
                .fill(self.active_toggle_bg)
                .hover(self.active_toggle_bg)
                .ink(self.text_primary)
                .icon(self.text_primary)
        } else {
            ButtonSkin::for_variant(k, ButtonVariant::Ghost)
                .hover(self.hover_surface)
                .ink(self.text_secondary)
                .icon(self.text_secondary)
        }
    }
}
