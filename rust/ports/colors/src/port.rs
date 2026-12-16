// Copyright (C) 2009 JD-Team support@jdownloader.org
// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]

use jd_colors as colors;

pub fn rgb2cmyk(rgb: i64) -> Result<Vec<f64>, String> {
    Ok(colors::cmyk(rgb as i32).map(f64::from).into())
}

pub fn rgb2lab(r: i64, g: i64, b: i64) -> Result<Vec<i64>, String> {
    Ok(colors::lab([r as i32, g as i32, b as i32])
        .map(i64::from)
        .into())
}

pub fn rgb2hsv(pixel_value: i64) -> Result<Vec<i64>, String> {
    Ok(colors::hsv(pixel_value as i32).map(i64::from).into())
}

pub fn rgb_to_hex(value: Option<Vec<i64>>) -> Result<i64, String> {
    let values = value.ok_or(
        "NullPointerException: Cannot load from int array because \"<parameter1>\" is null",
    )?;
    let [r, g, b, ..] = values[..] else {
        let n = values.len();
        return Err(format!(
            "ArrayIndexOutOfBoundsException: Index {n} out of bounds for length {n}"
        ));
    };
    Ok(colors::pack([r as i32, g as i32, b as i32]).into())
}

pub fn hex_to_rgb(value: i64) -> Result<Vec<i64>, String> {
    let [r, g, b] = colors::rgb(value as i32);
    Ok([r, g, b, 0].map(i64::from).into())
}

pub fn get_rgb(a: i64) -> Result<Vec<i64>, String> {
    Ok(colors::rgb(a as i32).map(i64::from).into())
}

pub fn get_rgb_distance(color: i64) -> Result<i64, String> {
    Ok(colors::spread(color as i32).into())
}

pub fn get_rgb_color_difference2(color: i64, color2: i64) -> Result<f64, String> {
    Ok(colors::mean_difference(color as i32, color2 as i32).into())
}

pub fn get_rgb_color_difference3(color: i64, color2: i64) -> Result<f64, String> {
    Ok(colors::max_difference(color as i32, color2 as i32).into())
}

pub fn get_rgb_color_difference1(color: i64, color2: i64) -> Result<f64, String> {
    Ok(colors::rgb_distance(color as i32, color2 as i32))
}

pub fn get_cmyk_color_difference1(rgbcolor: i64, rgbcolor2: i64) -> Result<f64, String> {
    Ok(colors::cmyk_distance(rgbcolor as i32, rgbcolor2 as i32))
}
