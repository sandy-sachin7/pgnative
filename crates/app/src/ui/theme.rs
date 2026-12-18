//! Design tokens and dark/light themes for Rune and `rune-kit`.
//!
//! Apple Liquid Glass (macOS Tahoe) × Google Material 3 Expressive:
//! soft ambient outer canvas, floating continuous-corner squircle cards with
//! specular rims and translucent blurred glass overlays, and a single
//! restrained accent for primary pills, focus rings, and row selection.

use std::sync::OnceLock;

use rune::{Color, Shadow, TextStyle};
use rune_kit::syntax::{Syntax, SyntaxTheme};
use rune_kit::{
    ButtonMetrics, ButtonSkin, ButtonVariant, BySize, FieldMetrics, Kit, PaletteFocus, PaletteSeed,
    TextAreaMetrics,
};

/// Full design token set for pgNative's Rune UI.
#[derive(Debug, Clone)]
pub struct Theme {
    /// Soft ambient outer window canvas behind floating cards and sidebar.
    pub app_bg: Color,
    /// Elevated floating workspace and history card surface.
    pub panel: Color,
    /// Main editor and results workspace surface inside floating cards.
    pub input: Color,
    /// Active pill tab surface and elevated inner surfaces.
    pub elevated: Color,
    /// Recessed tonal background for search pills, segmented tracks, and form fields.
    pub field_bg: Color,
    /// Whisper-subtle zebra stripe on the results grid surface.
    pub row_stripe: Color,
    /// Selected row tint in the results grid.
    pub row_selected: Color,
    /// Soft tonal hover fill for interactive rows and ghost controls.
    pub hover_surface: Color,
    /// Neutral tonal fill for active toolbar toggles.
    pub active_toggle_bg: Color,
    /// Whisper-quiet 1pt hairlines and internal separators.
    pub border: Color,
    /// Apple Liquid Glass specular 1px rim for floating workspace cards and pills.
    pub glass_border: Color,
    /// Translucent Liquid Glass fill for floating capsules in headers.
    pub glass_pill_bg: Color,
    /// Luminous 1px specular border for Liquid Glass modals and popovers.
    pub glass_modal_border: Color,
    /// Translucent Liquid Glass fill for modal sheets (paired with `BackdropBlur`).
    pub glass_modal_bg: Color,
    /// Translucent Liquid Glass fill for floating popovers (completions).
    pub glass_popover_bg: Color,
    /// Top stop of subtle vertical glass specular sheen.
    pub glass_sheen_top: Color,
    /// Subtle 1px inset top specular highlight for floating cards and sheets.
    pub glass_inset_highlight: Color,
    /// Dimmed backdrop scrim behind modal sheets.
    pub scrim: Color,
    /// Soft ambient shadow under floating workspace cards.
    pub card_shadow: Color,
    /// Deep ambient shadow under Liquid Glass modal sheets and popovers.
    pub modal_shadow: Color,
    /// Soft neutral elevation shadow.
    pub shadow: Color,
    /// Primary text.
    pub text_primary: Color,
    /// Secondary text (labels, headers, metadata).
    pub text_secondary: Color,
    /// Muted text (counts, hints, null markers, line numbers).
    pub text_faint: Color,
    /// Single restrained accent (primary CTA, focus ring, selected row).
    pub accent: Color,
    /// Accent hover tint.
    pub accent_hover: Color,
    /// Translucent accent tint.
    pub accent_dim: Color,
    /// Soft accent glow under primary CTA pills.
    pub accent_shadow: Color,
    /// Live connected status dot and active transaction dot.
    pub success: Color,
    /// Warning status.
    pub warn: Color,
    /// Errors and destructive rollback actions.
    pub danger: Color,
    /// Corner radius for small interactive rows.
    pub radius_sm: f32,
    /// Corner radius for form inputs and completion items.
    pub radius_md: f32,
    /// Corner radius for floating workspace cards.
    pub radius_lg: f32,
    /// Whether this theme is dark mode.
    pub is_dark: bool,
}

impl Theme {
    /// Dark theme: obsidian ambient canvas, floating graphite squircle cards,
    /// Liquid Glass specular rims, and Apple System Blue accent.
    #[must_use]
    pub fn dark() -> Self {
        let accent = Color::srgb_u8(10, 132, 255);
        Self {
            app_bg: Color::srgb_u8(14, 14, 16),
            panel: Color::srgb_u8(26, 26, 29),
            input: Color::srgb_u8(26, 26, 29),
            elevated: Color::srgb_u8(40, 40, 45),
            field_bg: Color::srgb_u8(34, 34, 39),
            row_stripe: Color::srgb_u8(31, 31, 35),
            row_selected: Color::srgba_u8(10, 132, 255, 41),
            hover_surface: Color::srgba_u8(255, 255, 255, 16),
            active_toggle_bg: Color::srgba_u8(255, 255, 255, 28),
            border: Color::srgba_u8(255, 255, 255, 20),
            glass_border: Color::srgba_u8(255, 255, 255, 26),
            glass_pill_bg: Color::srgba_u8(255, 255, 255, 16),
            glass_modal_border: Color::srgba_u8(255, 255, 255, 46),
            glass_modal_bg: Color::srgba_u8(30, 30, 34, 209),
            glass_popover_bg: Color::srgba_u8(32, 32, 37, 214),
            glass_sheen_top: Color::srgba_u8(255, 255, 255, 18),
            glass_inset_highlight: Color::srgba_u8(255, 255, 255, 22),
            scrim: Color::srgba_u8(0, 0, 0, 107),
            card_shadow: Color::srgba_u8(0, 0, 0, 96),
            modal_shadow: Color::srgba_u8(0, 0, 0, 115),
            shadow: Color::srgba_u8(0, 0, 0, 128),
            text_primary: Color::srgb_u8(245, 245, 247),
            text_secondary: Color::srgb_u8(161, 161, 168),
            text_faint: Color::srgb_u8(112, 112, 120),
            accent,
            accent_hover: Color::srgb_u8(59, 158, 255),
            accent_dim: Color::srgba_u8(10, 132, 255, 36),
            accent_shadow: Color::srgba_u8(10, 132, 255, 64),
            success: Color::srgb_u8(48, 209, 88),
            warn: Color::srgb_u8(255, 159, 10),
            danger: Color::srgb_u8(255, 69, 58),
            radius_sm: 10.0,
            radius_md: 12.0,
            radius_lg: 16.0,
            is_dark: true,
        }
    }

    /// Light theme: cool porcelain ambient canvas, crisp white floating squircle
    /// cards, luminous Liquid Glass modals, and Google Blue accent.
    #[must_use]
    pub fn light() -> Self {
        let accent = Color::srgb_u8(26, 115, 232);
        Self {
            app_bg: Color::srgb_u8(236, 238, 242),
            panel: Color::WHITE,
            input: Color::WHITE,
            elevated: Color::WHITE,
            field_bg: Color::srgb_u8(227, 230, 236),
            row_stripe: Color::srgb_u8(247, 248, 251),
            row_selected: Color::srgba_u8(26, 115, 232, 26),
            hover_surface: Color::srgba_u8(15, 23, 42, 14),
            active_toggle_bg: Color::srgba_u8(15, 23, 42, 24),
            border: Color::srgba_u8(15, 23, 42, 20),
            glass_border: Color::srgba_u8(0, 0, 0, 18),
            glass_pill_bg: Color::srgba_u8(15, 23, 42, 10),
            glass_modal_border: Color::srgba_u8(255, 255, 255, 217),
            glass_modal_bg: Color::srgba_u8(255, 255, 255, 214),
            glass_popover_bg: Color::srgba_u8(255, 255, 255, 220),
            glass_sheen_top: Color::srgba_u8(255, 255, 255, 128),
            glass_inset_highlight: Color::srgba_u8(255, 255, 255, 180),
            scrim: Color::srgba_u8(15, 23, 42, 56),
            card_shadow: Color::srgba_u8(15, 23, 42, 22),
            modal_shadow: Color::srgba_u8(0, 0, 0, 41),
            shadow: Color::srgba_u8(0, 0, 0, 28),
            text_primary: Color::srgb_u8(24, 24, 28),
            text_secondary: Color::srgb_u8(98, 102, 112),
            text_faint: Color::srgb_u8(136, 140, 150),
            accent,
            accent_hover: Color::srgb_u8(21, 87, 176),
            accent_dim: Color::srgba_u8(26, 115, 232, 26),
            accent_shadow: Color::srgba_u8(26, 115, 232, 48),
            success: Color::srgb_u8(30, 142, 62),
            warn: Color::srgb_u8(227, 116, 0),
            danger: Color::srgb_u8(217, 48, 37),
            radius_sm: 10.0,
            radius_md: 12.0,
            radius_lg: 16.0,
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

    /// Subtle 1px inset top specular highlight for floating cards and glass sheets.
    #[must_use]
    pub fn inset_top_highlight(&self) -> Shadow {
        Shadow {
            x: 0.0,
            y: 1.0,
            blur: 0.0,
            spread: 0.0,
            color: self.glass_inset_highlight,
            inset: true,
        }
    }

    /// Build a `rune-kit` [`Kit`] customized with pgNative's tonal surfaces,
    /// rounded fields, Material 3 Expressive pill buttons, and monospace editor metrics.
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
            height: 34.0,
            large_height: 38.0,
            padding_x: 12.0,
            radius: 12.0,
            ..field
        });

        k.metrics.button = Some(BySize {
            mini: ButtonMetrics {
                height: 24.0,
                padding_x: 10.0,
                radius: 999.0,
                icon: 12.0,
            },
            small: ButtonMetrics {
                height: 30.0,
                padding_x: 12.0,
                radius: 999.0,
                icon: 14.0,
            },
            regular: ButtonMetrics {
                height: 34.0,
                padding_x: 16.0,
                radius: 999.0,
                icon: 14.0,
            },
            large: ButtonMetrics {
                height: 38.0,
                padding_x: 20.0,
                radius: 999.0,
                icon: 15.0,
            },
            extra_large: ButtonMetrics {
                height: 42.0,
                padding_x: 22.0,
                radius: 999.0,
                icon: 16.0,
            },
        });

        k.metrics.text_area = Some(TextAreaMetrics {
            style: TextStyle::new(13.0, 400.0).mono().lh(21.0),
            padding: 12.0,
        });
        k
    }

    /// Return a cached `rune-kit` [`Kit`] for dark or light mode with zero per-frame allocation.
    #[must_use]
    pub fn cached_kit(is_dark: bool) -> &'static Kit {
        static DARK_KIT: OnceLock<Kit> = OnceLock::new();
        static LIGHT_KIT: OnceLock<Kit> = OnceLock::new();
        if is_dark {
            DARK_KIT.get_or_init(|| Self::dark().kit())
        } else {
            LIGHT_KIT.get_or_init(|| Self::light().kit())
        }
    }

    /// Return a cached SQL [`SyntaxTheme`] for dark or light mode with zero per-frame allocation.
    #[must_use]
    pub fn cached_syntax_theme(is_dark: bool) -> &'static SyntaxTheme {
        static DARK_SYNTAX: OnceLock<SyntaxTheme> = OnceLock::new();
        static LIGHT_SYNTAX: OnceLock<SyntaxTheme> = OnceLock::new();
        if is_dark {
            DARK_SYNTAX.get_or_init(|| Self::dark().syntax_theme())
        } else {
            LIGHT_SYNTAX.get_or_init(|| Self::light().syntax_theme())
        }
    }

    /// Restrained SQL syntax highlighting aligned with Xcode / Google Cloud Console.
    #[must_use]
    pub fn syntax_theme(&self) -> SyntaxTheme {
        let base = SyntaxTheme::from_kit(Self::cached_kit(self.is_dark));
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

    /// Solid accent primary pill button skin (`Run`, `Connect`, `Commit`) with crisp white ink.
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

    /// Soft tonal pill button skin (`Cancel`, `Keep open`, secondary actions).
    #[must_use]
    pub fn tonal_button_skin(&self, k: &Kit) -> ButtonSkin {
        let mut skin = ButtonSkin::for_variant(k, ButtonVariant::Ghost)
            .fill(self.field_bg)
            .hover(self.active_toggle_bg)
            .ink(self.text_primary)
            .icon(self.text_secondary);
        skin.sheen = None;
        skin.shadows.clear();
        skin
    }

    /// Destructive action pill button skin (`Rollback + disconnect`, active `Cancel`, `Disconnect`).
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
