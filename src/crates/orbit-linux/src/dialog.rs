//! Message boxes. Built in #29 (GTK dialog on the main thread).

pub fn info(_title: &str, _message: &str, _detail: &str) {}

/// False ("not now") until built: the safe answer for the update question.
pub fn ask_yes_no(_title: &str, _message: &str, _detail: &str) -> bool {
    false
}
