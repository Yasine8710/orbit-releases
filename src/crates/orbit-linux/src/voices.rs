//! System voices for read aloud (Windows: the page's own speechSynthesis). Ubuntu's WebKitGTK is built without speech
//! synthesis, so Orbit speaks through Speech Dispatcher over its socket protocol (SSIP), one connection per utterance.
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

/// The connection speaking now, so `cancel` can stop it.
static CURRENT: Mutex<Option<UnixStream>> = Mutex::new(None);
/// Bumped by every `cancel`, so a cancel that lands before the message is queued still stops it.
static CANCELS: AtomicU64 = AtomicU64::new(0);

fn socket() -> Option<PathBuf> {
    if let Ok(a) = std::env::var("SPEECHD_ADDRESS") {
        return a.strip_prefix("unix_socket:").map(PathBuf::from);
    }
    let run = std::env::var_os("XDG_RUNTIME_DIR")?;
    Some(PathBuf::from(run).join("speech-dispatcher/speechd.sock"))
}

fn connect() -> Option<UnixStream> {
    let path = socket()?;
    if let Ok(s) = UnixStream::connect(&path) {
        return Some(s);
    }
    // Speech Dispatcher starts on demand, the way libspeechd does it.
    std::process::Command::new("speech-dispatcher")
        .arg("--spawn")
        .status()
        .ok()?;
    for _ in 0..20 {
        if let Ok(s) = UnixStream::connect(&path) {
            return Some(s);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    None
}

struct Conn {
    w: UnixStream,
    r: BufReader<UnixStream>,
}

impl Conn {
    fn open() -> Option<Conn> {
        let w = connect()?;
        w.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
        let r = BufReader::new(w.try_clone().ok()?);
        let mut c = Conn { w, r };
        c.cmd("SET SELF CLIENT_NAME user:orbit:speech")?;
        Some(c)
    }

    /// Sends one command and returns its reply lines (code stripped); None when the reply is not a 2xx.
    fn cmd(&mut self, line: &str) -> Option<Vec<String>> {
        self.w.write_all(format!("{line}\r\n").as_bytes()).ok()?;
        self.reply()
    }

    fn reply(&mut self) -> Option<Vec<String>> {
        let mut out = vec![];
        loop {
            let mut l = String::new();
            if self.r.read_line(&mut l).ok()? == 0 {
                return None;
            }
            let l = l.trim_end_matches(['\r', '\n']);
            let (code, more, rest) = (l.get(..3)?, l.get(3..4)?, l.get(4..).unwrap_or(""));
            if code.starts_with('7') {
                continue; // a notification for an earlier message
            }
            out.push(rest.to_owned());
            if more == " " {
                return code.starts_with('2').then_some(out);
            }
        }
    }
}

/// Installed voices as (name, language), the pairs the page's voice list shows.
pub fn list() -> Vec<(String, String)> {
    let Some(mut c) = Conn::open() else {
        return vec![];
    };
    let lines = c.cmd("LIST SYNTHESIS_VOICES").unwrap_or_default();
    let _ = c.cmd("QUIT");
    lines.iter().filter_map(|l| parse_voice(l)).collect()
}

fn parse_voice(line: &str) -> Option<(String, String)> {
    let mut f = line.split('\t');
    let (name, lang) = (f.next()?.trim(), f.next()?.trim());
    (!name.is_empty() && !lang.is_empty() && !line.starts_with("OK"))
        .then(|| (name.to_owned(), lang.to_owned()))
}

/// The page's rate (1 = normal, 2 = twice as fast) on Speech Dispatcher's -100..100 scale.
/// shortcut: log scale, not measured against Windows voices; tune in the #39 pass if speeds differ.
fn ssip_rate(rate: f64) -> i32 {
    (rate.max(0.1).log2() * 50.0).round().clamp(-100.0, 100.0) as i32
}

/// SSIP message body: a line that starts with a dot gets a second one, and a lone dot ends the message.
fn body(text: &str) -> String {
    let mut out = String::new();
    for l in text.replace("\r\n", "\n").split('\n') {
        if l.starts_with('.') {
            out.push('.');
        }
        out.push_str(l);
        out.push_str("\r\n");
    }
    out + ".\r\n"
}

/// Speaks one utterance and blocks until it ends. Err("canceled") after `cancel`, Err("synthesis-unavailable") without
/// Speech Dispatcher: the same error names the page's speechSynthesis gives.
pub fn speak(
    text: &str,
    voice: Option<&str>,
    lang: Option<&str>,
    rate: f64,
) -> Result<(), &'static str> {
    let my = CANCELS.load(Ordering::SeqCst);
    let mut c = Conn::open().ok_or("synthesis-unavailable")?;
    let fail = "synthesis-failed";
    c.cmd("SET SELF NOTIFICATION ALL on").ok_or(fail)?;
    c.cmd(&format!("SET SELF RATE {}", ssip_rate(rate)))
        .ok_or(fail)?;
    match (voice, lang) {
        (Some(v), _) => c.cmd(&format!("SET SELF SYNTHESIS_VOICE {v}")).map(|_| ()),
        (None, Some(l)) => c.cmd(&format!("SET SELF LANGUAGE {l}")).map(|_| ()),
        _ => Some(()),
    }
    .ok_or(fail)?;
    c.cmd("SPEAK").ok_or(fail)?;
    c.w.write_all(body(text).as_bytes()).map_err(|_| fail)?;
    c.reply().ok_or(fail)?;
    {
        // Only once the message is queued: a CANCEL written while the text is being sent would be read as text.
        let mut cur = CURRENT.lock().unwrap();
        if CANCELS.load(Ordering::SeqCst) != my {
            let _ = c.w.write_all(b"CANCEL SELF\r\n");
        } else {
            *cur = c.w.try_clone().ok();
        }
    }
    // Long texts take longer than any read timeout: wait for the end notification without one.
    let _ = c.w.set_read_timeout(None);
    let end = loop {
        let mut l = String::new();
        match c.r.read_line(&mut l) {
            Ok(0) | Err(_) => break Err(fail),
            Ok(_) if l.starts_with("702 ") => break Ok(()),
            Ok(_) if l.starts_with("703 ") => break Err("canceled"),
            Ok(_) => {}
        }
    };
    *CURRENT.lock().unwrap() = None;
    let _ = c.w.write_all(b"QUIT\r\n");
    end
}

/// Stops the utterance being spoken; its `speak` returns Err("canceled").
pub fn cancel() {
    let mut cur = CURRENT.lock().unwrap();
    CANCELS.fetch_add(1, Ordering::SeqCst);
    if let Some(w) = cur.as_mut() {
        let _ = w.write_all(b"CANCEL SELF\r\n");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_lines_parse() {
        assert_eq!(
            parse_voice("English (America)\ten-US\tnone"),
            Some(("English (America)".into(), "en-US".into()))
        );
        assert_eq!(parse_voice("OK VOICE LIST SENT"), None);
        assert_eq!(parse_voice("broken"), None);
    }

    #[test]
    fn rates_map_to_the_ssip_scale() {
        assert_eq!(ssip_rate(1.0), 0);
        assert_eq!(ssip_rate(2.0), 50);
        assert_eq!(ssip_rate(0.5), -50);
        assert_eq!(ssip_rate(100.0), 100);
    }

    #[test]
    fn message_dots_are_escaped() {
        assert_eq!(body("a\n.b\r\nc"), "a\r\n..b\r\nc\r\n.\r\n");
    }
}
