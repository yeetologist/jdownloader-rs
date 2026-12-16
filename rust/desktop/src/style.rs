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
    background: color!(0x00ef_f3fa),
    text: color!(0x0014_213a),
    primary: color!(0x0030_4bc4),
    success: color!(0x0000_6958),
    warning: color!(0x0089_4600),
    danger: color!(0x00b1_2349),
};

const NIGHT: Palette = Palette {
    background: color!(0x0010_1624),
    text: color!(0x00f0_f4ff),
    primary: color!(0x00a5_baff),
    success: color!(0x0062_e2c4),
    warning: color!(0x00ff_c77c),
    danger: color!(0x00ff_9caf),
};

pub fn theme(light: bool) -> Theme {
    let (name, palette, surface, muted, line) = if light {
        (
            "Daybreak",
            DAY,
            Color::WHITE,
            color!(0x0048_5975),
            color!(0x00d4_ddec),
        )
    } else {
        (
            "Nightfall",
            NIGHT,
            color!(0x001c_263a),
            color!(0x00b5_c3df),
            color!(0x0035_435d),
        )
    };
    Theme::custom_with_fn(name, palette, |p| {
        let mut colors = Extended::generate(p);
        colors.background.weak = Pair::new(surface, p.text);
        colors.background.neutral = Pair::new(line, p.text);
        colors.secondary.base = Pair::new(muted, p.background);
        colors.secondary.strong = Pair::new(p.text, p.background);
        colors.primary.strong = Pair::new(
            if light {
                color!(0x0023_3599)
            } else {
                color!(0x00c5_d2ff)
            },
            p.background,
        );
        colors.success.strong = Pair::new(
            if light {
                color!(0x0000_5247)
            } else {
                color!(0x0097_f1da)
            },
            p.background,
        );
        colors.danger.strong = Pair::new(
            if light {
                color!(0x0092_1537)
            } else {
                color!(0x00ff_c2ce)
            },
            p.background,
        );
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
