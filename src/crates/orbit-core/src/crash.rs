//! One crash log line per panic. The release build aborts on panic and has no console, so this is the only trace.

/// `secs` since the Unix epoch, the panic location and its message. Text quoted in backticks is dropped:
/// std puts the string itself there (for example a bad char boundary in a slice), and that can be selected text.
pub fn crash_line(secs: u64, location: &str, message: &str) -> String {
    let message = message.split('`').next().unwrap_or("").trim_end();
    let message: String = message.chars().take(300).collect();
    format!("{secs} panic at {location}: {message}\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_location_and_message() {
        assert_eq!(
            crash_line(7, "src/main.rs:3:5", "runtime"),
            "7 panic at src/main.rs:3:5: runtime\n"
        );
    }

    #[test]
    fn drops_quoted_text() {
        let m = "byte index 1 is not a char boundary; it is inside 'é' (bytes 0..2) of `é secret`";
        let line = crash_line(1, "a.rs:1:1", m);
        assert!(!line.contains("secret"));
        assert!(line.contains("not a char boundary"));
    }
}
