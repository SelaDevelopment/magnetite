// Minecraft formatting codes in console lines, turned into ANSI colors or stripped.

use tracing::Level;

/// The section sign that starts a formatting code.
const SECTION: char = '\u{a7}';

/// Ends every colored line so the next one starts plain.
const RESET: &str = "\x1b[0m";

/// Whether a terminal shows colors, off with NO_COLOR or a dumb terminal, on with FORCE_COLOR.
pub(crate) fn wanted(var: impl Fn(&str) -> Option<String>, terminal: bool) -> bool {
    if var("NO_COLOR").is_some_and(|v| !v.is_empty()) {
        return false;
    }
    if var("FORCE_COLOR").is_some_and(|v| !matches!(v.as_str(), "" | "0" | "false")) {
        return true;
    }
    if var("TERM").as_deref() == Some("dumb") {
        return false;
    }
    // Hosting panels show the console in a web terminal that reads ANSI colors.
    terminal || var("P_SERVER_UUID").is_some()
}

/// Turns on ANSI escapes in the Windows console, false when it cannot show them.
#[cfg(windows)]
pub(crate) fn enable() -> bool {
    use windows_sys::Win32::System::Console::{
        ENABLE_VIRTUAL_TERMINAL_PROCESSING, GetConsoleMode, GetStdHandle, STD_OUTPUT_HANDLE,
        SetConsoleMode,
    };
    // Safe because these calls only read and set the mode of the process's own output handle.
    unsafe {
        let out = GetStdHandle(STD_OUTPUT_HANDLE);
        let mut mode = 0;
        // Output that is not a console, such as a pipe, passes the escapes on untouched.
        if GetConsoleMode(out, &mut mode) == 0 {
            return true;
        }
        SetConsoleMode(out, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING) != 0
    }
}

/// Terminals outside Windows read ANSI escapes as they are.
#[cfg(not(windows))]
pub(crate) fn enable() -> bool {
    true
}

/// One formatting code, or None when the character after the section sign is not a code.
fn code(c: char) -> Option<char> {
    let c = c.to_ascii_lowercase();
    matches!(c, '0'..='9' | 'a'..='f' | 'k'..='o' | 'r' | 'x').then_some(c)
}

/// Removes formatting codes, for the log file and terminals without colors.
pub(crate) fn strip(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == SECTION && chars.peek().copied().and_then(code).is_some() {
            chars.next();
            continue;
        }
        out.push(c);
    }
    out
}

/// The ANSI escape of a color or format code, the sixteen colors like Paper's console.
fn escape(code: char) -> &'static str {
    match code {
        '0' => "\x1b[0;30m",
        '1' => "\x1b[0;34m",
        '2' => "\x1b[0;32m",
        '3' => "\x1b[0;36m",
        '4' => "\x1b[0;31m",
        '5' => "\x1b[0;35m",
        '6' => "\x1b[0;33m",
        '7' => "\x1b[0;37m",
        '8' => "\x1b[0;90m",
        '9' => "\x1b[0;94m",
        'a' => "\x1b[0;92m",
        'b' => "\x1b[0;96m",
        'c' => "\x1b[0;91m",
        'd' => "\x1b[0;95m",
        'e' => "\x1b[0;93m",
        'f' => "\x1b[0;97m",
        'k' => "\x1b[5m",
        'l' => "\x1b[1m",
        'm' => "\x1b[9m",
        'n' => "\x1b[4m",
        'o' => "\x1b[3m",
        _ => "",
    }
}

/// The color a whole line starts in, yellow for warnings and red for errors like Paper.
fn base(level: Level) -> &'static str {
    match level {
        Level::ERROR => "\x1b[31;1m",
        Level::WARN => "\x1b[33;1m",
        _ => "",
    }
}

/// Reads the six digits of a hex color written as six section sign pairs after the x code.
fn hex(rest: &str) -> Option<(u8, u8, u8)> {
    let mut digits = [0u8; 6];
    let mut chars = rest.chars();
    for d in &mut digits {
        if chars.next()? != SECTION {
            return None;
        }
        *d = chars.next()?.to_digit(16)? as u8;
    }
    let pair = |i: usize| digits[i] * 16 + digits[i + 1];
    Some((pair(0), pair(2), pair(4)))
}

/// Turns formatting codes into ANSI escapes and colors warnings and errors.
pub(crate) fn colorize(line: &str, level: Level) -> String {
    let (body, newline) = match line.strip_suffix('\n') {
        Some(body) => (body, "\n"),
        None => (line, ""),
    };
    let base = base(level);
    let mut out = String::with_capacity(body.len() + 16);
    out.push_str(base);
    let mut styled = !base.is_empty();
    let mut i = 0;
    while let Some(c) = body[i..].chars().next() {
        let next = i + c.len_utf8();
        let found = (c == SECTION)
            .then(|| body[next..].chars().next())
            .flatten()
            .and_then(code);
        let Some(found) = found else {
            out.push(c);
            i = next;
            continue;
        };
        i = next + 1;
        styled = true;
        match found {
            'r' => {
                out.push_str(RESET);
                out.push_str(base);
            }
            'x' => {
                // A hex color takes six more section sign pairs, a broken one is dropped like an unknown code.
                if let Some((r, g, b)) = hex(&body[i..]) {
                    out.push_str(&format!("\x1b[0;38;2;{r};{g};{b}m"));
                    i += 6 * (SECTION.len_utf8() + 1);
                }
            }
            other => out.push_str(escape(other)),
        }
    }
    if styled {
        out.push_str(RESET);
    }
    out.push_str(newline);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_codes_and_keeps_other_section_signs() {
        assert_eq!(
            strip("\u{a7}aGreen \u{a7}LBold\u{a7}r done"),
            "Green Bold done"
        );
        assert_eq!(strip("price \u{a7}5 and \u{a7}z"), "price  and \u{a7}z");
        assert_eq!(
            strip("\u{a7}x\u{a7}f\u{a7}f\u{a7}5\u{a7}3\u{a7}0\u{a7}0hex"),
            "hex"
        );
        assert_eq!(strip("ends with \u{a7}"), "ends with \u{a7}");
    }

    #[test]
    fn colors_codes_hex_and_levels() {
        assert_eq!(
            colorize("\u{a7}aok\n", Level::INFO),
            "\x1b[0;92mok\x1b[0m\n"
        );
        assert_eq!(colorize("plain\n", Level::INFO), "plain\n");
        assert_eq!(
            colorize(
                "\u{a7}x\u{a7}F\u{a7}F\u{a7}5\u{a7}3\u{a7}0\u{a7}0dev",
                Level::INFO
            ),
            "\x1b[0;38;2;255;83;0mdev\x1b[0m"
        );
        assert_eq!(
            colorize("careful \u{a7}rback\n", Level::WARN),
            "\x1b[33;1mcareful \x1b[0m\x1b[33;1mback\x1b[0m\n"
        );
        assert_eq!(colorize("\u{a7}xbroken", Level::INFO), "broken\x1b[0m");
        assert_eq!(colorize("100\u{a7}", Level::INFO), "100\u{a7}");
    }

    #[test]
    fn environment_decides_colors() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |k: &str| {
                pairs
                    .iter()
                    .find(|(n, _)| *n == k)
                    .map(|(_, v)| (*v).to_owned())
            }
        };
        assert!(wanted(env(&[]), true));
        assert!(!wanted(env(&[]), false));
        assert!(wanted(env(&[("P_SERVER_UUID", "x")]), false));
        assert!(!wanted(
            env(&[("NO_COLOR", "1"), ("FORCE_COLOR", "1")]),
            true
        ));
        assert!(wanted(
            env(&[("FORCE_COLOR", "1"), ("TERM", "dumb")]),
            false
        ));
        assert!(!wanted(env(&[("TERM", "dumb")]), true));
        assert!(!wanted(env(&[("FORCE_COLOR", "0")]), false));
    }
}
