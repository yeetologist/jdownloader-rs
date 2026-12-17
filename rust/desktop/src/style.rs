use iced::{
    Color, Font, Theme, border, color, font,
    theme::{
        Palette,
        palette::{Extended, Pair},
    },
    widget::{button, container},
    window,
};

pub const BOLD: Font = Font {
    weight: font::Weight::Bold,
    ..Font::DEFAULT
};

const DAY: Palette = Palette {
    background: color!(0xef_f3_fa),
    text: color!(0x14_21_3a),
    primary: color!(0x19_34_9c),
    success: color!(0x00_69_58),
    warning: color!(0x89_46_00),
    danger: color!(0xb1_23_49),
};

const NIGHT: Palette = Palette {
    background: color!(0x10_16_24),
    text: color!(0xf0_f4_ff),
    primary: color!(0xb9_cd_ff),
    success: color!(0x62_e2_c4),
    warning: color!(0xff_c7_7c),
    danger: color!(0xff_9c_af),
};

pub fn theme(light: bool) -> Theme {
    let (name, palette, surface, muted, line) = if light {
        (
            "Daybreak",
            DAY,
            Color::WHITE,
            color!(0x48_59_75),
            color!(0xd4_dd_ec),
        )
    } else {
        (
            "Nightfall",
            NIGHT,
            color!(0x1c_26_3a),
            color!(0xb5_c3_df),
            color!(0x35_43_5d),
        )
    };
    Theme::custom_with_fn(name, palette, |p| {
        let mut colors = Extended::generate(p);
        let accent = |day, night| Pair::new(if light { day } else { night }, p.background);
        colors.background.weak = Pair::new(surface, p.text);
        colors.background.neutral = Pair::new(line, p.text);
        colors.background.strong = accent(color!(0x80_8b_a2), color!(0x5d_72_93));
        colors.background.strongest = Pair::new(muted, p.background);
        colors.secondary.base = colors.background.strongest;
        colors.secondary.strong = Pair::new(p.text, p.background);
        colors.primary.strong = accent(color!(0x0e_20_70), color!(0xd8_e3_ff));
        colors.success.strong = accent(color!(0x00_52_47), color!(0x97_f1_da));
        colors.danger.strong = accent(color!(0x92_15_37), color!(0xff_c2_ce));
        colors
    })
}

pub fn surface(theme: &Theme) -> container::Style {
    container::background(theme.extended_palette().background.weak.color)
}

pub fn badge(theme: &Theme, selected: bool) -> container::Style {
    let colors = theme.extended_palette();
    let pair = if selected {
        colors.primary.base
    } else {
        colors.background.neutral
    };
    container::background(pair.color)
        .color(pair.text)
        .border(border::rounded(12))
}

pub fn tab(theme: &Theme, status: button::Status, selected: bool) -> button::Style {
    let colors = theme.extended_palette();
    let background = match status {
        button::Status::Pressed => colors.background.neutral.color,
        button::Status::Hovered => colors.background.weaker.color,
        _ if selected => colors.background.weak.color,
        _ => Color::TRANSPARENT,
    };
    let border = border::rounded(9);
    button::Style {
        background: Some(background.into()),
        text_color: if selected {
            colors.primary.base.color
        } else {
            colors.secondary.base.color
        },
        border: if selected {
            border.width(1).color(colors.primary.base.color)
        } else {
            border
        },
        ..button::Style::default()
    }
}

pub fn action(theme: &Theme, status: button::Status, start: bool) -> button::Style {
    let mut style = if start {
        button::success(theme, status)
    } else {
        button::secondary(theme, status)
    };
    style.border = border::rounded(8);
    if status == button::Status::Disabled {
        let palette = theme.extended_palette();
        style.background = Some(palette.background.neutral.color.into());
        style.text_color = palette.secondary.base.color;
    }
    style
}

pub const BARS: [(u16, u16); 5] = [(16, 8), (20, 8), (8, 24), (20, 8), (16, 8)];

pub fn icon() -> Option<window::Icon> {
    let mut pixels = Vec::with_capacity(40 * 40 * 4);
    for y in 0_u16..40 {
        for x in 0_u16..40 {
            let corner = x.abs_diff(x.clamp(9, 30)).pow(2) + y.abs_diff(y.clamp(9, 30)).pow(2);
            let bar = BARS.iter().enumerate().any(|(index, &(top, height))| {
                let left = 6 + index * 6;
                (left..left + 4).contains(&usize::from(x)) && (top..top + height).contains(&y)
            });
            let color = if corner > 100 {
                Color::TRANSPARENT
            } else if bar {
                Color::WHITE
            } else {
                DAY.primary
            };
            pixels.extend(color.into_rgba8());
        }
    }
    window::icon::from_rgba(pixels, 40, 40).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::Background;

    fn readable(style: &button::Style, fallback: Color) {
        let background = match style.background {
            Some(Background::Color(color)) if color.a > 0.0 => color,
            _ => fallback,
        };
        assert!(
            style.text_color.relative_contrast(background) >= 4.5,
            "{style:?}"
        );
    }

    #[test]
    fn shell_and_panel_text_meet_contrast_in_both_modes() {
        for light in [true, false] {
            let theme = theme(light);
            let colors = theme.extended_palette();
            assert_eq!(colors.is_dark, !light);
            for pair in [
                colors.background.base,
                colors.background.weak,
                colors.background.neutral,
                colors.primary.base,
                colors.danger.base,
            ] {
                assert!(pair.text.relative_contrast(pair.color) >= 4.5);
            }
            let surface = colors.background.weak.color;
            for label in [colors.primary.base.color, colors.secondary.base.color] {
                assert!(label.relative_contrast(surface) >= 4.5);
            }
            for status in [
                button::Status::Active,
                button::Status::Hovered,
                button::Status::Pressed,
                button::Status::Disabled,
            ] {
                for selected in [true, false] {
                    readable(&tab(&theme, status, selected), theme.palette().background);
                    readable(&action(&theme, status, selected), surface);
                }
                if status != button::Status::Disabled {
                    readable(&button::primary(&theme, status), surface);
                    readable(&button::danger(&theme, status), surface);
                }
            }
        }
    }

    #[test]
    fn panel_outlines_and_progress_stay_distinct() {
        for light in [true, false] {
            let theme = theme(light);
            let palette = theme.extended_palette();
            let track = palette.background.strong.color;
            for adjacent in [
                palette.background.base,
                palette.background.weak,
                palette.primary.base,
            ] {
                assert!(track.relative_contrast(adjacent.color) >= 3.0);
            }
        }
    }

    #[test]
    fn window_mark_has_transparent_corners_and_a_solid_center() {
        let (pixels, size) = icon().unwrap().into_raw();
        assert_eq!(size, iced::Size::new(40, 40));
        assert_eq!(pixels[3], 0);
        let middle = (20 * 40 + 20) * 4;
        assert_eq!(&pixels[middle..middle + 4], &Color::WHITE.into_rgba8());
    }
}
