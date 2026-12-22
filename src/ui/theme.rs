//! One semantic palette and font measurement policy for the whole native interface.
use crate::model::{Preferences, Theme};
use gpui::{App, Hsla, Window, px, rgb};

/// Keep application actions clear of the window edge or native window controls.
pub(super) const HEADER_END_PADDING: f32 = 12.;
/// Shared spacing for all work pages, toolbars and contextual action lists.
pub(super) const SPACE_SMALL: f32 = 4.;
pub(super) const SPACE_CONTROL: f32 = 8.;
pub(super) const SPACE_PANEL: f32 = 12.;
pub(super) const SPACE_SECTION: f32 = 16.;

/// The only action colors. Ghost/menu/tab treatments are presentation, not tones.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum ButtonTone {
    #[default]
    Default,
    Primary,
    Success,
    Warning,
    Danger,
}

/// Opaque filled states plus readable ink for transparent icon/menu buttons.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ButtonColors {
    pub background: Hsla,
    pub foreground: Hsla,
    pub hover: Hsla,
    pub active: Hsla,
    pub ink: Hsla,
}
impl ButtonColors {
    fn new(background: u32, hover: u32, active: u32, foreground: u32, ink: u32) -> Self {
        let c = |value| Hsla::from(rgb(value));
        Self {
            background: c(background),
            foreground: c(foreground),
            hover: c(hover),
            active: c(active),
            ink: c(ink),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct ButtonPalette {
    pub default: ButtonColors,
    pub primary: ButtonColors,
    pub success: ButtonColors,
    pub warning: ButtonColors,
    pub danger: ButtonColors,
}
impl ButtonPalette {
    fn new(theme: Theme) -> Self {
        let c = ButtonColors::new;
        match theme {
            Theme::Day => Self {
                default: c(0xf4f3fa, 0xe9e7f3, 0xddd9ec, 0x26253a, 0x26253a),
                primary: c(0x5e49bd, 0x503ca7, 0x44328e, 0xffffff, 0x5e49bd),
                success: c(0x086846, 0x05573b, 0x044930, 0xffffff, 0x086846),
                warning: c(0xffae81, 0xfa9c68, 0xee8c53, 0x351a0c, 0x88400f),
                danger: c(0xb32b4a, 0x9b203d, 0x831934, 0xffffff, 0xb32b4a),
            },
            Theme::Night => Self {
                default: c(0x282935, 0x333544, 0x3e4051, 0xe8e9f5, 0xe8e9f5),
                primary: c(0xbaaaff, 0xcbbfff, 0xd9d0ff, 0x111218, 0xbaaaff),
                success: c(0x62dcb4, 0x82e6c5, 0xa0efd6, 0x111218, 0x62dcb4),
                warning: c(0xffa679, 0xffba96, 0xffccb1, 0x30190d, 0xffa679),
                danger: c(0xff8797, 0xffa2af, 0xffbdc6, 0x111218, 0xff8797),
            },
        }
    }

    pub fn get(self, tone: ButtonTone) -> ButtonColors {
        match tone {
            ButtonTone::Default => self.default,
            ButtonTone::Primary => self.primary,
            ButtonTone::Success => self.success,
            ButtonTone::Warning => self.warning,
            ButtonTone::Danger => self.danger,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub background: Hsla,
    pub surface: Hsla,
    /// Quiet group headers and secondary surfaces, independent from the title strip.
    pub subtle: Hsla,
    pub hover: Hsla,
    pub input: Hsla,
    pub terminal: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub accent: Hsla,
    /// Receive and transmit plots use the same inks as their respective legends.
    pub network_received: Hsla,
    pub network_sent: Hsla,
    pub meter_green: Hsla,
    pub meter_blue: Hsla,
    pub meter_red: Hsla,
    pub border: Hsla,
    pub selected: Hsla,
    pub tab_selected: Hsla,
    pub tab_hover: Hsla,
    pub tab_close_hover: Hsla,
    pub error: Hsla,
    pub(super) buttons: ButtonPalette,
}
impl Palette {
    /// Low utilization approaches green below 25%; high utilization approaches red above 85%.
    /// Interpolation is continuous at both thresholds, with blue across the normal range.
    pub(super) fn meter_color(&self, percent: f64) -> Hsla {
        if !percent.is_finite() || !(0. ..=100.).contains(&percent) {
            return self.border;
        }
        if percent < 25. {
            self.meter_green
                .blend(self.meter_blue.opacity(percent as f32 / 25.))
        } else if percent > 85. {
            self.meter_blue
                .blend(self.meter_red.opacity((percent as f32 - 85.) / 15.))
        } else {
            self.meter_blue
        }
    }

    /// Fixed MantaSH colors independent from component-library preset themes.
    pub fn new(theme: Theme) -> Self {
        let c = |day, night| {
            Hsla::from(rgb(match theme {
                Theme::Day => day,
                Theme::Night => night,
            }))
        };
        let buttons = ButtonPalette::new(theme);
        let blue = c(0x305eb2, 0x87b5fd);
        Self {
            background: c(0xeeedf6, 0x111218),
            surface: c(0xffffff, 0x181920),
            subtle: c(0xf7f6fc, 0x14151c),
            hover: c(0xe6e5f1, 0x252631),
            input: c(0x86869e, 0x63667f),
            terminal: c(0xfbfaff, 0x111218),
            text: buttons.default.ink,
            muted: c(0x595b72, 0xa3a6bb),
            accent: buttons.primary.ink,
            network_received: buttons.success.ink,
            network_sent: blue,
            meter_green: buttons.success.ink,
            meter_blue: blue,
            meter_red: buttons.danger.ink,
            border: c(0xddddea, 0x30313e),
            selected: c(0xe9e3ff, 0x322d49),
            tab_selected: c(0xffffff, 0x2c293d),
            tab_hover: c(0xf8f7ff, 0x22232d),
            tab_close_hover: c(0xe1dfef, 0x38384a),
            error: buttons.danger.ink,
            buttons,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_colors_respect_both_thresholds_in_each_theme() {
        for theme in [Theme::Day, Theme::Night] {
            let palette = Palette::new(theme);
            assert_eq!(palette.meter_color(0.), palette.meter_green);
            for percent in [25., 50., 85.] {
                assert_eq!(palette.meter_color(percent), palette.meter_blue);
            }
            assert_eq!(palette.meter_color(100.), palette.meter_red);
            for invalid in [f64::NAN, f64::INFINITY, -1., 101.] {
                assert_eq!(palette.meter_color(invalid), palette.border);
            }
        }
    }

    #[test]
    fn usage_colors_change_smoothly_without_jumps_at_thresholds() {
        let palette = Palette::new(Theme::Day);
        let blue = gpui::Rgba::from(palette.meter_blue);
        for percent in [24.999, 85.001] {
            let color = gpui::Rgba::from(palette.meter_color(percent));
            assert!(
                (color.r - blue.r).abs() < 0.0001
                    && (color.g - blue.g).abs() < 0.0001
                    && (color.b - blue.b).abs() < 0.0001
            );
        }
        let low = gpui::Rgba::from(palette.meter_color(12.5));
        let high = gpui::Rgba::from(palette.meter_color(92.5));
        assert!(low.g > blue.g && low.b < blue.b);
        assert!(high.r > blue.r && high.b < blue.b);
    }
}

/// Apply fonts and colors to common controls; terminal cells use the same stored preferences.
pub fn apply(preferences: &Preferences, window: &mut Window, cx: &mut App) {
    super::shell::menus(preferences.language, cx);
    gpui_component::Theme::change(
        if preferences.effective_theme() == Theme::Day {
            gpui_component::ThemeMode::Light
        } else {
            gpui_component::ThemeMode::Dark
        },
        Some(window),
        cx,
    );
    let p = Palette::new(preferences.effective_theme());
    let theme = gpui_component::Theme::global_mut(cx);
    theme.font_family = preferences.ui_font.clone().into();
    theme.font_size = px(preferences.ui_size);
    theme.mono_font_family = preferences.terminal_font.clone().into();
    theme.mono_font_size = px(preferences.terminal_size);
    theme.radius = px(5.);
    theme.radius_lg = px(10.);
    theme.shadow = false;
    theme.scrollbar_show = gpui_component::scroll::ScrollbarShow::Always;
    theme.colors.background = p.surface;
    theme.colors.foreground = p.text;
    theme.colors.border = p.border;
    theme.colors.input = p.input;
    theme.colors.title_bar = p.background;
    theme.colors.title_bar_border = p.border;
    theme.colors.popover = p.surface;
    theme.colors.popover_foreground = p.text;
    theme.colors.list = p.surface;
    theme.colors.list_active = p.selected;
    theme.colors.list_active_border = p.accent;
    theme.colors.list_hover = p.hover;
    theme.colors.list_even = p.subtle;
    theme.colors.list_head = p.subtle;
    theme.colors.selection = p.accent.opacity(0.24);
    let buttons = p.buttons;
    theme.colors.primary = buttons.primary.background;
    theme.colors.primary_foreground = buttons.primary.foreground;
    theme.colors.primary_hover = buttons.primary.hover;
    theme.colors.primary_active = buttons.primary.active;
    theme.colors.success = buttons.success.background;
    theme.colors.success_foreground = buttons.success.foreground;
    theme.colors.success_hover = buttons.success.hover;
    theme.colors.success_active = buttons.success.active;
    theme.colors.warning = buttons.warning.background;
    theme.colors.warning_foreground = buttons.warning.foreground;
    theme.colors.warning_hover = buttons.warning.hover;
    theme.colors.warning_active = buttons.warning.active;
    theme.colors.danger = buttons.danger.background;
    theme.colors.danger_foreground = buttons.danger.foreground;
    theme.colors.danger_hover = buttons.danger.hover;
    theme.colors.danger_active = buttons.danger.active;
    theme.colors.secondary = buttons.default.background;
    theme.colors.secondary_foreground = buttons.default.foreground;
    theme.colors.secondary_hover = buttons.default.hover;
    theme.colors.secondary_active = buttons.default.active;
    theme.colors.switch = p.muted;
    theme.colors.switch_thumb = buttons.primary.foreground;
    theme.colors.muted = p.background;
    theme.colors.muted_foreground = p.muted;
    theme.colors.accent = p.selected;
    theme.colors.accent_foreground = p.text;
    theme.colors.ring = p.accent;
    theme.colors.scrollbar = p.background;
    theme.colors.scrollbar_thumb = p.muted.opacity(0.55);
    theme.colors.scrollbar_thumb_hover = p.muted;
    window.set_rem_size(px(preferences.ui_size / 0.875));
    gpui_component::set_locale(if preferences.language == crate::model::Language::Zh {
        "zh-CN"
    } else {
        "en"
    });
}

pub(super) fn system_theme(window: &Window) -> Theme {
    match window.appearance() {
        gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark => Theme::Night,
        _ => Theme::Day,
    }
}
