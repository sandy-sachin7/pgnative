//! Apple macOS Tahoe (Liquid Glass + HIG) design tokens, spring motion constants,
//! and cached `rune-kit` theme bridge.
//!
//! Two-Layer Liquid Glass model:
//! - Content layer (`content_bg`, `content_elevated`): opaque Apple grouped surfaces,
//!   never glass, so SQL text and data grids stay crisp and high-contrast.
//! - Floating Glass layer (`glass_regular_bg`, `glass_sidebar_bg`, `glass_rim`,
//!   top-to-bottom specular sheen + `BackdropBlur`): sidebars, floating toolbar
//!   capsule, modal sheets, and completion popovers.

use std::sync::OnceLock;

use rune::{Color, Shadow, Spring, TextStyle};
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
    /// Luminous Apple macOS Tahoe outer canvas base (`#07090F` dark / `#E9EEF7` light).
    pub outer_bg: Color,
    /// Ambient top-left atmospheric color pool (`#0F1E3A` dark / `#F8FAFF` light).
    pub backdrop_top_left: Color,
    /// Ambient bottom-right atmospheric color pool (`#1A1330` dark / `#DFE8F6` light).
    pub backdrop_bottom_right: Color,
    /// Subtle upper-center atmospheric tint so floating toolbar glass catches real refraction.
    pub backdrop_glow: Color,
    /// Opaque content layer (`#1C1C1E` dark / `#FFFFFF` light) — never glass.
    pub content_bg: Color,
    /// Elevated opaque content surface (`#2C2C2E` dark / `#F9F9FB` light).
    pub content_elevated: Color,
    /// Regular Liquid Glass fill (`rgba(44,44,48,0.72)` dark / `rgba(255,255,255,0.74)` light).
    pub glass_regular_bg: Color,
    /// Lighter translucent tint overlaid on GPU-refracted Liquid Glass slabs so text stays
    /// WCAG-AA legible without obscuring Snell's law refraction, chromatic rims, or caustics.
    pub glass_tint_overlay: Color,
    /// Sidebar Liquid Glass fill (`rgba(28,28,32,0.78)` dark / `rgba(246,246,250,0.80)` light).
    pub glass_sidebar_bg: Color,
    /// Luminous 1px specular glass edge (`rgba(255,255,255,0.22)` dark / `rgba(255,255,255,0.92)` light).
    pub glass_rim: Color,
    /// Top specular glass sheen stop.
    pub glass_sheen_top: Color,
    /// Bottom specular glass sheen stop.
    pub glass_sheen_bottom: Color,
    /// Subtle 1px inset top specular highlight for floating glass surfaces.
    pub glass_inset_highlight: Color,
    /// Outer rim shadow so glass capsules gleam on both light and dark surfaces.
    pub glass_outer_shadow: Color,
    /// Apple `--fill-2` recessed control & field fill.
    pub field_bg: Color,
    /// Whisper-subtle zebra row surface inside the opaque results grid.
    pub row_stripe: Color,
    /// Selected row tint in the results grid.
    pub row_selected: Color,
    /// Soft hover tint for interactive rows and buttons.
    pub hover_surface: Color,
    /// Neutral active toggle fill.
    pub active_toggle_bg: Color,
    /// Apple separator hairline (`rgba(255,255,255,0.09)` dark / `rgba(60,60,67,0.12)` light).
    pub border: Color,
    /// Dimmed backdrop scrim behind modal sheets.
    pub scrim: Color,
    /// Soft ambient shadow under floating cards and sidebars.
    pub card_shadow: Color,
    /// Deep ambient shadow under Liquid Glass modal sheets and popovers.
    pub modal_shadow: Color,
    /// Primary label (`#FFFFFF` dark / `#000000` light).
    pub text_primary: Color,
    /// Secondary label (WCAG AA >= 4.5:1).
    pub text_secondary: Color,
    /// Tertiary/faint label (line numbers, hints, null markers).
    pub text_faint: Color,
    /// Apple System Blue accent (`#0A84FF` dark / `#007AFF` light).
    pub accent: Color,
    /// Prominent button fill with >= 4.5:1 contrast against white ink (`#0974DF` / `#0071EC`).
    pub accent_fill: Color,
    /// Accent hover tint.
    pub accent_hover: Color,
    /// Accessible accent text (`#3F9EFF` dark / `#0062CE` light).
    pub accent_text: Color,
    /// Translucent accent selection/badge tint.
    pub accent_dim: Color,
    /// Soft accent glow under prominent CTA capsules.
    pub accent_shadow: Color,
    /// Apple System Green (`#30D158` dark / `#28CD41` light).
    pub success: Color,
    /// Apple System Orange (`#FF9F0A` dark / `#FF9500` light).
    pub warn: Color,
    /// Apple System Red (`#FF453A` dark / `#FF3B30` light).
    pub danger: Color,
    /// Inner row / input concentric corner radius (`10pt`).
    pub radius_sm: f32,
    /// Outer floating card / sidebar concentric corner radius (`18pt`).
    pub radius_card: f32,
    /// Floating modal sheet concentric corner radius (`24pt`).
    pub radius_sheet: f32,
    /// Whether this theme is dark mode.
    pub is_dark: bool,
}

impl Theme {
    /// Pure Apple macOS Tahoe Dark theme.
    #[must_use]
    pub fn dark() -> Self {
        Self {
            outer_bg: Color::srgb_u8(7, 9, 15),
            backdrop_top_left: Color::srgba_u8(15, 30, 58, 230),
            backdrop_bottom_right: Color::srgba_u8(26, 19, 48, 215),
            backdrop_glow: Color::srgba_u8(24, 48, 88, 128),
            content_bg: Color::srgb_u8(24, 25, 30),
            content_elevated: Color::srgb_u8(40, 42, 48),
            glass_regular_bg: Color::srgba_u8(44, 44, 48, 184),
            glass_tint_overlay: Color::srgba_u8(26, 28, 36, 118),
            glass_sidebar_bg: Color::srgba_u8(24, 26, 34, 196),
            glass_rim: Color::srgba_u8(255, 255, 255, 56),
            glass_sheen_top: Color::srgba_u8(255, 255, 255, 28),
            glass_sheen_bottom: Color::srgba_u8(255, 255, 255, 3),
            glass_inset_highlight: Color::srgba_u8(255, 255, 255, 34),
            glass_outer_shadow: Color::srgba_u8(0, 0, 0, 96),
            field_bg: Color::srgba_u8(120, 120, 128, 66),
            row_stripe: Color::srgb_u8(30, 31, 37),
            row_selected: Color::srgba_u8(10, 132, 255, 46),
            hover_surface: Color::srgba_u8(255, 255, 255, 20),
            active_toggle_bg: Color::srgba_u8(255, 255, 255, 34),
            border: Color::srgba_u8(255, 255, 255, 26),
            scrim: Color::srgba_u8(4, 6, 12, 112),
            card_shadow: Color::srgba_u8(0, 0, 0, 118),
            modal_shadow: Color::srgba_u8(0, 0, 0, 148),
            text_primary: Color::WHITE,
            text_secondary: Color::srgba_u8(235, 235, 245, 178),
            text_faint: Color::srgba_u8(235, 235, 245, 140),
            accent: Color::srgb_u8(10, 132, 255),
            accent_fill: Color::srgb_u8(9, 116, 223),
            accent_hover: Color::srgb_u8(30, 138, 248),
            accent_text: Color::srgb_u8(63, 158, 255),
            accent_dim: Color::srgba_u8(10, 132, 255, 46),
            accent_shadow: Color::srgba_u8(10, 132, 255, 68),
            success: Color::srgb_u8(48, 209, 88),
            warn: Color::srgb_u8(255, 159, 10),
            danger: Color::srgb_u8(255, 69, 58),
            radius_sm: 10.0,
            radius_card: 18.0,
            radius_sheet: 24.0,
            is_dark: true,
        }
    }

    /// Pure Apple macOS Tahoe Light theme.
    #[must_use]
    pub fn light() -> Self {
        Self {
            outer_bg: Color::srgb_u8(233, 238, 247),
            backdrop_top_left: Color::srgba_u8(248, 250, 255, 240),
            backdrop_bottom_right: Color::srgba_u8(216, 228, 246, 230),
            backdrop_glow: Color::srgba_u8(204, 222, 248, 165),
            content_bg: Color::WHITE,
            content_elevated: Color::srgb_u8(247, 249, 252),
            glass_regular_bg: Color::srgba_u8(255, 255, 255, 189),
            glass_tint_overlay: Color::srgba_u8(255, 255, 255, 128),
            glass_sidebar_bg: Color::srgba_u8(246, 248, 253, 198),
            glass_rim: Color::srgba_u8(255, 255, 255, 235),
            glass_sheen_top: Color::srgba_u8(255, 255, 255, 140),
            glass_sheen_bottom: Color::srgba_u8(255, 255, 255, 13),
            glass_inset_highlight: Color::srgba_u8(255, 255, 255, 210),
            glass_outer_shadow: Color::srgba_u8(0, 0, 0, 20),
            field_bg: Color::srgba_u8(120, 120, 128, 34),
            row_stripe: Color::srgb_u8(247, 249, 252),
            row_selected: Color::srgba_u8(0, 122, 255, 31),
            hover_surface: Color::srgba_u8(60, 60, 67, 16),
            active_toggle_bg: Color::srgba_u8(60, 60, 67, 28),
            border: Color::srgba_u8(60, 60, 67, 34),
            scrim: Color::srgba_u8(15, 23, 42, 46),
            card_shadow: Color::srgba_u8(15, 23, 42, 22),
            modal_shadow: Color::srgba_u8(15, 23, 42, 44),
            text_primary: Color::BLACK,
            text_secondary: Color::srgba_u8(60, 60, 67, 194),
            text_faint: Color::srgba_u8(60, 60, 67, 154),
            accent: Color::srgb_u8(0, 122, 255),
            accent_fill: Color::srgb_u8(0, 113, 236),
            accent_hover: Color::srgb_u8(0, 102, 214),
            accent_text: Color::srgb_u8(0, 98, 206),
            accent_dim: Color::srgba_u8(0, 122, 255, 31),
            accent_shadow: Color::srgba_u8(0, 122, 255, 48),
            success: Color::srgb_u8(40, 205, 65),
            warn: Color::srgb_u8(255, 149, 0),
            danger: Color::srgb_u8(255, 59, 48),
            radius_sm: 10.0,
            radius_card: 18.0,
            radius_sheet: 24.0,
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

    /// Subtle 1px inset top specular highlight for floating Liquid Glass surfaces.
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

    /// Build a `rune-kit` [`Kit`] aligned with Apple macOS Tahoe HIG surfaces,
    /// `10pt` continuous-corner inputs, capsule buttons, and `13pt` mono editor metrics.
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
            height: 34.0,
            large_height: 38.0,
            padding_x: 12.0,
            radius: 10.0,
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
