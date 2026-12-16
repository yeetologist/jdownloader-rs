// Copyright (C) 2009 JD-Team support@jdownloader.org
// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]

use num_traits::AsPrimitive;

pub type Rgb = [i32; 3];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorError {
    InvalidAlpha,
    ZeroWeight,
}

#[must_use]
pub fn rgb(pixel: i32) -> Rgb {
    let [_, red, green, blue] = pixel.to_be_bytes();
    [red, green, blue].map(i32::from)
}

#[must_use]
pub fn pack([red, green, blue]: Rgb) -> i32 {
    (red << 16).wrapping_add(green << 8).wrapping_add(blue)
}

pub fn with_alpha(pixel: i32, percent: i32) -> Result<i32, ColorError> {
    let alpha =
        u8::try_from(percent.wrapping_mul(255) / 100).map_err(|_| ColorError::InvalidAlpha)?;
    Ok((i32::from(alpha) << 24) | (pixel & 0xff_ffff))
}

pub fn mix(first: i32, second: i32, left: i32, right: i32) -> Result<i32, ColorError> {
    let total = left.wrapping_add(right);
    if total == 0 {
        return Err(ColorError::ZeroWeight);
    }
    let (a, b) = (rgb(first), rgb(second));
    Ok(pack(std::array::from_fn(|i| {
        a[i].wrapping_mul(left)
            .wrapping_add(b[i].wrapping_mul(right))
            .wrapping_div(total)
    })))
}

#[must_use]
pub fn midpoint(first: i32, second: i32) -> i32 {
    let (a, b) = (rgb(first), rgb(second));
    pack(std::array::from_fn(|i| i32::midpoint(a[i], b[i])))
}

fn single(value: i32) -> f32 {
    value.as_()
}

#[must_use]
pub fn hsb([red, green, blue]: Rgb) -> [f32; 3] {
    let peak = red.max(green).max(blue);
    let span = peak.wrapping_sub(red.min(green).min(blue));
    let brightness = single(peak) / 255.0;
    if peak == 0 || span == 0 {
        return [0.0, 0.0, brightness];
    }
    let saturation = single(span) / single(peak);
    let [rc, gc, bc] =
        [red, green, blue].map(|channel| single(peak.wrapping_sub(channel)) / single(span));
    let sector = if red == peak {
        bc - gc
    } else if green == peak {
        2.0 + rc - bc
    } else {
        4.0 + gc - rc
    };
    let hue = sector / 6.0;
    [
        if hue < 0.0 { hue + 1.0 } else { hue },
        saturation,
        brightness,
    ]
}

#[must_use]
pub fn hsv(pixel: i32) -> [i32; 3] {
    let [hue, saturation, brightness] = hsb(rgb(pixel));
    [hue * 360.0, saturation * 100.0, brightness * 100.0].map(|n| n.round().as_())
}

#[must_use]
pub fn cmyk(pixel: i32) -> [f32; 4] {
    let inks = rgb(pixel).map(|channel| 1.0 - single(channel) / 255.0);
    let key = inks[0].min(inks[1]).min(inks[2]);
    let [cyan, magenta, yellow] = inks.map(|ink| (ink - key) / (1.0 - key) * 100.0);
    [cyan, magenta, yellow, key * 100.0]
}

fn linear(channel: i32) -> f32 {
    let normalized = single(channel) / 255.0;
    if f64::from(normalized) <= 0.04045 {
        normalized / 12.0
    } else {
        ((f64::from(normalized) + 0.055) / 1.055).powf(2.4).as_()
    }
}

fn lab_curve(ratio: f32) -> f32 {
    if ratio > 216.0 / 24389.0 {
        f64::from(ratio).powf(1.0 / 3.0).as_()
    } else {
        ((f64::from((24389.0 / 27.0) * ratio) + 16.0) / 116.0).as_()
    }
}

#[must_use]
pub fn lab(channels: Rgb) -> [i32; 3] {
    let [red, green, blue] = channels.map(linear);
    let x = 0.436_052_02 * red + 0.385_081_6 * green + 0.143_087_42 * blue;
    let y = 0.222_491_59 * red + 0.716_886_06 * green + 0.060_621_486 * blue;
    let z = 0.013_929_122 * red + 0.097_097 * green + 0.714_185_5 * blue;
    let [fx, fy, fz] = [x / 0.964_221, y, z / 0.825_211].map(lab_curve);
    [
        2.55 * f64::from(116.0 * fy - 16.0),
        f64::from(500.0 * (fx - fy)),
        f64::from(200.0 * (fy - fz)),
    ]
    .map(|n| (n + 0.5).as_())
}

fn euclidean(first: [i32; 3], second: [i32; 3]) -> f64 {
    let squared = first.into_iter().zip(second).fold(0_i32, |sum, (a, b)| {
        sum.wrapping_add(a.wrapping_sub(b).wrapping_pow(2))
    });
    f64::from(squared).sqrt()
}

#[must_use]
pub fn lab_distance(first: Rgb, second: Rgb) -> f64 {
    euclidean(lab(first), lab(second))
}

#[must_use]
pub fn hsb_differences(first: Rgb, second: Rgb) -> [f64; 4] {
    let (a, b) = (hsb(first), hsb(second));
    [(0, 100.0), (0, 360.0), (1, 100.0), (2, 100.0)]
        .map(|(i, scale)| f64::from(a[i] * scale - b[i] * scale).abs())
}

#[must_use]
pub fn rgb_distance(first: i32, second: i32) -> f64 {
    euclidean(rgb(first), rgb(second))
}

#[must_use]
pub fn spread(pixel: i32) -> i32 {
    let [red, green, blue] = rgb(pixel);
    ((red - green).abs() + (green - blue).abs() + (blue - red).abs()) / 3
}

fn differences(first: i32, second: i32) -> [i32; 3] {
    let (a, b) = (rgb(first), rgb(second));
    std::array::from_fn(|i| (a[i] - b[i]).abs())
}

#[must_use]
pub fn mean_difference(first: i32, second: i32) -> i32 {
    differences(first, second).iter().sum::<i32>() / 3
}

#[must_use]
pub fn max_difference(first: i32, second: i32) -> i32 {
    let [red, green, blue] = differences(first, second);
    red.max(green).max(blue)
}

#[must_use]
pub fn cmyk_distance(first: i32, second: i32) -> f64 {
    if first == second {
        return 0.0;
    }
    cmyk(first)
        .into_iter()
        .zip(cmyk(second))
        .map(|(a, b)| f64::from(a - b).powi(2))
        .sum::<f64>()
        .sqrt()
}
