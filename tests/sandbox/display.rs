//! Colors, bars and wrapping shared by the quality reports.
#![allow(dead_code)] // Each test binary uses a different subset.

use docxiom::cli::console;

/// Columns that fit a narrow terminal.
const WIDTH: usize = 76;

pub const GREEN: &str = "32";
pub const YELLOW: &str = "33";
pub const RED: &str = "31";
pub const DIM: &str = "2";
pub const BOLD: &str = "1";

/// Pad before calling: ANSI codes would count towards the format width.
pub fn paint(code: &str, text: &str) -> String {
    if console::color_enabled(&std::io::stdout()) {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text.to_owned()
    }
}

/// Draw a fixed-width bar. A ratio without a reference stays empty.
pub fn bar(value: Option<f64>) -> String {
    let Some(value) = value else {
        return paint(DIM, &format!("{:<10} {:>4}", "··········", "n/a"));
    };
    let filled = (value * 10.0).round() as usize;
    let color = match value {
        v if v >= 0.8 => GREEN,
        v if v >= 0.4 => YELLOW,
        _ => RED,
    };
    let blocks = "█".repeat(filled) + &"░".repeat(10 - filled);
    paint(color, &format!("{blocks} {:>3.0}%", value * 100.0))
}

/// Break text between words, aligning later lines with the end of `prefix`.
pub fn wrap(prefix: &str, text: &str) -> String {
    let indent = " ".repeat(prefix.chars().count());
    let mut result = String::new();
    let mut line = prefix.to_owned();
    let mut empty = true;
    for word in text.split_whitespace() {
        if !empty && line.chars().count() + word.chars().count() + 1 > WIDTH {
            result += &format!("{line}\n");
            line.clone_from(&indent);
            empty = true;
        }
        if !empty {
            line.push(' ');
        }
        line += word;
        empty = false;
    }
    result + &line + "\n"
}
