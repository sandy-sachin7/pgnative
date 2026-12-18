//! Apple macOS Tahoe (HIG) design tokens, spring motion constants,
//! and cached `rune-kit` theme bridge.
//!
//! Two-Layer macOS Tahoe surface model:
//! - Content layer (`content_bg`, `content_elevated`): opaque Apple grouped surfaces,
//!   never glass, so SQL text and data grids stay crisp and high-contrast.
//! - Floating surface layer (`glass_sidebar_bg`, `glass_regular_bg`, `modal_bg`,
//!   `BackdropBlur`): sidebars, floating toolbar pill cluster, modal sheets,
//!   and completion popovers with crisp 1px hairlines.

use std::sync::OnceLock;

use rune::{Color, Spring, TextStyle};
use rune_kit::syntax::{Syntax, SyntaxTheme};
use rune_kit::{
    ButtonMetrics, ButtonSkin, ButtonVariant, BySize, FieldMetrics, Kit, PaletteFocus, PaletteSeed,
    TextAreaMetrics,
};

/// Critically damped Apple layout/sidebar spring (`duration = 0.35s, bounce = 0.0`).
pub const SPRING_LAYOUT: Spring = Spring::new(0.35, 0.0);
/// Gentle Apple modal sheet entrance spring (`duration = 0.30s, bounce = 0.12`).
pub const SPRING_SHEET_ENTER: Spring = Spring::new(0.30, 0.12);
/// Crisp critically damped modal sheet exit spring (`duration = 0.24s, bounce = 0.0`).
pub const SPRING_SHEET_EXIT: Spring = Spring::new(0.24, 0.0);
/// Fluid matched sliding pill spring (`duration = 0.30s, bounce = 0.08`).
pub const SPRING_PILL: Spring = Spring::new(0.30, 0.08);
/// Instant pointer-down press spring (`duration = 0.14s, bounce = 0.0`).
pub const SPRING_PRESS_DOWN: Spring = Spring::new(0.14, 0.0);
/// Responsive pointer-up release spring (`duration = 0.28s, bounce = 0.15`).
pub const SPRING_PRESS_UP: Spring = Spring::new(0.28, 0.15);

/// Pure Apple macOS Tahoe Liquid Glass + HIG design token set.
#[derive(Debug, Clone)]
pub struct Theme {
    /// Authentic macOS Tahoe outer window frame (`#111113` dark / `#E8E8ED` light).
    pub outer_bg: Color,
    /// Opaque main content card (`#1E1E21` dark / `#FFFFFF` light) — never glass.
    pub content_bg: Color,
    /// Elevated opaque content surface (`#26262A` dark / `#F9F9FB` light).
    pub content_elevated: Color,
    /// Floating Tahoe toolbar capsule fill (`rgba(40,40,44,0.84)` dark / `rgba(255,255,255,0.88)` light).
    pub glass_regular_bg: Color,
    /// Floating Tahoe sidebar fill (`rgba(28,28,32,0.88)` dark / `rgba(244,244,247,0.88)` light).
    pub glass_sidebar_bg: Color,
    /// Flush right inspector fill (`#18181B` dark / `#F5F5F7` light).
    pub inspector_bg: Color,
    /// Modal sheet & completion popover fill (`rgba(34,34,38,0.94)` dark / `rgba(255,255,255,0.96)` light).
    pub modal_bg: Color,
    /// 1px floating toolbar capsule hairline (`rgba(255,255,255,0.11)` dark / `rgba(0,0,0,0.08)` light).
    pub glass_rim: Color,
    /// 1px modal sheet & popover hairline (`rgba(255,255,255,0.12)` dark / `rgba(0,0,0,0.10)` light).
    pub modal_rim: Color,
    /// 1px sidebar border (`rgba(255,255,255,0.08)` dark / `rgba(0,0,0,0.07)` light).
    pub sidebar_border: Color,
    /// Subtle shadow for active segmented pill (`rgba(0,0,0,0.35)` dark / `rgba(0,0,0,0.06)` light).
    pub glass_outer_shadow: Color,
    /// Apple `--fill-2` recessed control & field fill (`#2A2A2E` dark / `#ECECF0` light).
    pub field_bg: Color,
    /// Whisper-subtle zebra row surface inside the opaque results grid.
    pub row_stripe: Color,
    /// Selected row tint in the results grid.
    pub row_selected: Color,
    /// Soft hover tint for interactive rows and buttons.
    pub hover_surface: Color,
    /// Neutral active toggle fill.
    pub active_toggle_bg: Color,
    /// Apple separator hairline (`rgba(255,255,255,0.08)` dark / `rgba(0,0,0,0.08)` light).
    pub border: Color,
    /// Dimmed backdrop scrim behind modal sheets.
    pub scrim: Color,
    /// Soft ambient shadow under floating cards and sidebars.
    pub card_shadow: Color,
    /// Deep ambient shadow under modal sheets and popovers.
    pub modal_shadow: Color,
    /// Primary label (`#F5F5F7` dark / `#1D1D1F` light).
    pub text_primary: Color,
    /// Secondary label (`#A1A1A6` dark / `#5E5E64` light).
    pub text_secondary: Color,
    /// Tertiary/faint label (`#76767C` dark / `#86868B` light).
    pub text_faint: Color,
    /// Apple System Blue accent (`#0A84FF` dark / `#007AFF` light).
    pub accent: Color,
    /// Prominent button fill (`#007AFF`).
    pub accent_fill: Color,
    /// Accent hover tint.
    pub accent_hover: Color,
    /// Accessible accent text (`#3F9EFF` dark / `#0062CE` light).
    pub accent_text: Color,
    /// Translucent accent selection/badge tint.
    pub accent_dim: Color,
    /// Apple System Green (`#30D158` dark / `#28CD41` light).
    pub success: Color,
    /// Apple System Orange (`#FF9F0A` dark / `#FF9500` light).
    pub warn: Color,
    /// Apple System Red (`#FF453A` dark / `#FF3B30` light).
    pub danger: Color,
    /// Inner row / input concentric corner radius (`8pt`).
    pub radius_sm: f32,
    /// Outer floating card / sidebar concentric corner radius (`14pt`).
    pub radius_card: f32,
    /// Floating modal sheet concentric corner radius (`20pt`).
    pub radius_sheet: f32,
    /// Whether this theme is dark mode.
    pub is_dark: bool,
}

impl Theme {
    /// Authentic macOS Tahoe Dark theme.
    #[must_use]
    pub fn dark() -> Self {
        Self {
            outer_bg: Color::srgb_u8(17, 17, 19),
            content_bg: Color::srgb_u8(30, 30, 33),
            content_elevated: Color::srgb_u8(38, 38, 42),
            glass_regular_bg: Color::srgba_u8(40, 40, 44, 214),
            glass_sidebar_bg: Color::srgba_u8(28, 28, 32, 224),
            inspector_bg: Color::srgb_u8(24, 24, 27),
            modal_bg: Color::srgba_u8(34, 34, 38, 240),
            glass_rim: Color::srgba_u8(255, 255, 255, 28),
            modal_rim: Color::srgba_u8(255, 255, 255, 31),
            sidebar_border: Color::srgba_u8(255, 255, 255, 20),
            glass_outer_shadow: Color::srgba_u8(0, 0, 0, 89),
            field_bg: Color::srgb_u8(42, 42, 46),
            row_stripe: Color::srgb_u8(34, 34, 38),
            row_selected: Color::srgba_u8(10, 132, 255, 46),
            hover_surface: Color::srgba_u8(255, 255, 255, 18),
            active_toggle_bg: Color::srgba_u8(255, 255, 255, 32),
            border: Color::srgba_u8(255, 255, 255, 20),
            scrim: Color::srgba_u8(0, 0, 0, 143),
            card_shadow: Color::srgba_u8(0, 0, 0, 89),
            modal_shadow: Color::srgba_u8(0, 0, 0, 140),
            text_primary: Color::srgb_u8(245, 245, 247),
            text_secondary: Color::srgb_u8(161, 161, 166),
            text_faint: Color::srgb_u8(118, 118, 124),
            accent: Color::srgb_u8(10, 132, 255),
            accent_fill: Color::srgb_u8(0, 122, 255),
            accent_hover: Color::srgb_u8(24, 136, 255),
            accent_text: Color::srgb_u8(63, 158, 255),
            accent_dim: Color::srgba_u8(10, 132, 255, 46),
            success: Color::srgb_u8(48, 209, 88),
            warn: Color::srgb_u8(255, 159, 10),
            danger: Color::srgb_u8(255, 69, 58),
            radius_sm: 8.0,
            radius_card: 14.0,
            radius_sheet: 20.0,
            is_dark: true,
        }
    }

    /// Authentic macOS Tahoe Light theme.
    #[must_use]
    pub fn light() -> Self {
        Self {
            outer_bg: Color::srgb_u8(232, 232, 237),
            content_bg: Color::WHITE,
            content_elevated: Color::WHITE,
            glass_regular_bg: Color::srgba_u8(255, 255, 255, 224),
            glass_sidebar_bg: Color::srgba_u8(244, 244, 247, 224),
            inspector_bg: Color::srgb_u8(245, 245, 247),
            modal_bg: Color::srgba_u8(255, 255, 255, 245),
            glass_rim: Color::srgba_u8(0, 0, 0, 20),
            modal_rim: Color::srgba_u8(0, 0, 0, 26),
            sidebar_border: Color::srgba_u8(0, 0, 0, 18),
            glass_outer_shadow: Color::srgba_u8(0, 0, 0, 15),
            field_bg: Color::srgb_u8(236, 236, 240),
            row_stripe: Color::srgb_u8(248, 248, 250),
            row_selected: Color::srgba_u8(0, 122, 255, 31),
            hover_surface: Color::srgba_u8(0, 0, 0, 12),
            active_toggle_bg: Color::srgba_u8(0, 0, 0, 22),
            border: Color::srgba_u8(0, 0, 0, 20),
            scrim: Color::srgba_u8(0, 0, 0, 71),
            card_shadow: Color::srgba_u8(0, 0, 0, 15),
            modal_shadow: Color::srgba_u8(0, 0, 0, 46),
            text_primary: Color::srgb_u8(29, 29, 31),
            text_secondary: Color::srgb_u8(94, 94, 100),
            text_faint: Color::srgb_u8(134, 134, 139),
            accent: Color::srgb_u8(0, 122, 255),
            accent_fill: Color::srgb_u8(0, 122, 255),
            accent_hover: Color::srgb_u8(0, 108, 228),
            accent_text: Color::srgb_u8(0, 98, 206),
            accent_dim: Color::srgba_u8(0, 122, 255, 31),
            success: Color::srgb_u8(40, 205, 65),
            warn: Color::srgb_u8(255, 149, 0),
            danger: Color::srgb_u8(255, 59, 48),
            radius_sm: 8.0,
            radius_card: 14.0,
            radius_sheet: 20.0,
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

    /// Build a `rune-kit` [`Kit`] aligned with Apple macOS Tahoe HIG surfaces,
    /// `8pt` continuous-corner inputs, capsule buttons, and `13pt` mono editor metrics.
    #[must_use]
    pub fn kit(&self) -> Kit {
        let mut k = Kit::from_palette_focus(
            PaletteSeed {
                bg: self.content_bg,
                fg: self.text_primary,
                accent: self.accent,
            },
            PaletteFocus::Accent,
        );
        k.c.page = self.outer_bg;
        k.c.bg_base = self.field_bg;
        k.c.bg_deep = self.outer_bg;
        k.c.layer_01 = self.content_bg;
        k.c.layer_02 = self.content_elevated;
        k.c.hover = self.hover_surface;
        k.c.border_muted = self.border;
        k.c.border_base = self.border;
        k.c.border_focus = self.accent;
        k.c.bg_accent = self.accent_fill;
        k.c.text_base = self.text_primary;
        k.c.text_muted = self.text_secondary;
        k.c.text_faint = self.text_faint;
        k.c.text_accent = self.accent_text;
        k.c.icon_accent = self.accent;

        k.c.bg_contrast = self.accent_fill;
        k.c.bg_icon_button_contrast = self.accent_fill;
        k.c.text_contrast = Color::WHITE;
        k.c.submit_fg = Color::WHITE;
        k.c.submit_icon = Color::WHITE;

        k.c.success.fg = self.success;
        k.c.success.icon = self.success;
        k.c.warning.fg = self.warn;
        k.c.warning.icon = self.warn;
        k.c.danger.fg = self.danger;
        k.c.danger.icon = self.danger;

        k.elevation = k.elevation.with_input(Vec::new());
        let field = FieldMetrics::kit(&k);
        k.metrics.field = Some(FieldMetrics {
            height: 28.0,
            large_height: 32.0,
            padding_x: 10.0,
            radius: 8.0,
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
                height: 24.0,
                padding_x: 10.0,
                radius: 999.0,
                icon: 12.5,
            },
            regular: ButtonMetrics {
                height: 28.0,
                padding_x: 13.0,
                radius: 999.0,
                icon: 13.5,
            },
            large: ButtonMetrics {
                height: 32.0,
                padding_x: 16.0,
                radius: 999.0,
                icon: 14.0,
            },
            extra_large: ButtonMetrics {
                height: 36.0,
                padding_x: 18.0,
                radius: 999.0,
                icon: 15.0,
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

    /// Crisp Apple Xcode-aligned SQL syntax highlighting (WCAG AA on `#1C1C1E` and `#FFFFFF`).
    #[must_use]
    pub fn syntax_theme(&self) -> SyntaxTheme {
        let base = SyntaxTheme::from_kit(Self::cached_kit(self.is_dark));
        if self.is_dark {
            base.with(Syntax::Keyword, Color::srgb_u8(100, 178, 255))
                .with(Syntax::Type, Color::srgb_u8(100, 178, 255))
                .with(Syntax::Function, Color::srgb_u8(191, 152, 255))
                .with(Syntax::String, Color::srgb_u8(108, 224, 140))
                .with(Syntax::Number, Color::srgb_u8(255, 179, 82))
                .with(Syntax::Comment, self.text_faint)
                .with(Syntax::Operator, self.text_secondary)
                .with(Syntax::Punctuation, self.text_secondary)
                .with(Syntax::Property, self.text_primary)
                .with(Syntax::Variable, self.text_primary)
        } else {
            base.with(Syntax::Keyword, Color::srgb_u8(0, 98, 206))
                .with(Syntax::Type, Color::srgb_u8(0, 98, 206))
                .with(Syntax::Function, Color::srgb_u8(122, 54, 186))
                .with(Syntax::String, Color::srgb_u8(20, 128, 56))
                .with(Syntax::Number, Color::srgb_u8(178, 86, 0))
                .with(Syntax::Comment, self.text_faint)
                .with(Syntax::Operator, self.text_secondary)
                .with(Syntax::Punctuation, self.text_secondary)
                .with(Syntax::Property, self.text_primary)
                .with(Syntax::Variable, self.text_primary)
        }
    }

    /// Prominent Apple capsule CTA button skin (`Run`, `Save & Connect`, `Commit`).
    #[must_use]
    pub fn primary_button_skin(&self, k: &Kit) -> ButtonSkin {
        let mut skin = ButtonSkin::for_variant(k, ButtonVariant::Contrast)
            .fill(self.accent_fill)
            .hover(self.accent_hover)
            .ink(Color::WHITE)
            .icon(Color::WHITE);
        skin.sheen = None;
        skin.shadows.clear();
        skin
    }

    /// Soft Apple fill capsule button skin (`Cancel`, `Keep open`, secondary actions).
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

    /// Destructive Apple Red capsule button skin (`Rollback + disconnect`, active `Cancel`, `Disconnect`).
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

    /// Quiet neutral toolbar toggle skin.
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
