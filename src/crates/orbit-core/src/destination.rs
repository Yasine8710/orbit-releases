//! Where an action's text goes (#125): the host each provider sends to, and whether that host is this computer.
use crate::settings::ProviderId;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Destination {
    /// Host and port as the user would recognise it, for example `api.anthropic.com` or `127.0.0.1:11434`.
    pub host: String,
    /// True only for 127.0.0.1, localhost and [::1]: the text never leaves this computer.
    pub local: bool,
}

impl Destination {
    /// The words the card shows after "your text to".
    pub fn text(&self) -> String {
        let where_ = if self.local {
            "stays on this computer"
        } else {
            "leaves this computer"
        };
        format!("{} ({where_})", self.host)
    }
}

/// `host[:port]` of an address, lowercased; empty when there is none.
pub fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit_once('@').map_or(authority, |(_, h)| h); // never show credentials
    authority.to_ascii_lowercase()
}

/// True when the host part of `host[:port]` is this computer.
pub fn is_loopback_host(authority: &str) -> bool {
    let host = if let Some(v6) = authority.strip_prefix('[') {
        v6.split(']')
            .next()
            .map(|h| format!("[{h}]"))
            .unwrap_or_default()
    } else {
        authority
            .rsplit_once(':')
            .filter(|(_, p)| p.chars().all(|c| c.is_ascii_digit()))
            .map(|(h, _)| h)
            .unwrap_or(authority)
            .to_string()
    };
    matches!(host.as_str(), "127.0.0.1" | "localhost" | "[::1]")
}

/// The host a provider sends text to. `custom_url` is read only for the Custom provider.
pub fn destination(provider: ProviderId, custom_url: &str) -> Destination {
    let host = match provider {
        ProviderId::Anthropic => "api.anthropic.com".to_string(),
        ProviderId::Gemini => "generativelanguage.googleapis.com".to_string(),
        ProviderId::Openai => "api.openai.com".to_string(),
        ProviderId::Ollama => "127.0.0.1:11434".to_string(), // orbit-providers' ollama::DEFAULT_URL
        ProviderId::Custom => host_of(custom_url),
    };
    let local = is_loopback_host(&host);
    Destination { host, local }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_provider_names_its_host() {
        let d = |p| destination(p, "");
        assert_eq!(d(ProviderId::Anthropic).host, "api.anthropic.com");
        assert_eq!(
            d(ProviderId::Gemini).host,
            "generativelanguage.googleapis.com"
        );
        assert_eq!(d(ProviderId::Openai).host, "api.openai.com");
        assert_eq!(d(ProviderId::Ollama).host, "127.0.0.1:11434");
        for p in [
            ProviderId::Anthropic,
            ProviderId::Gemini,
            ProviderId::Openai,
        ] {
            assert!(!d(p).local, "{p:?}");
        }
        assert!(d(ProviderId::Ollama).local);
    }

    #[test]
    fn custom_is_local_only_on_this_pc() {
        let c = |u| destination(ProviderId::Custom, u);
        for (url, host, local) in [
            ("http://localhost:1234/v1", "localhost:1234", true),
            ("http://127.0.0.1:8080/v1", "127.0.0.1:8080", true),
            ("http://[::1]:11434/v1", "[::1]:11434", true),
            ("https://openrouter.ai/api/v1", "openrouter.ai", false),
            ("http://192.168.1.5:1234/v1", "192.168.1.5:1234", false),
            ("http://LocalHost.evil.com/v1", "localhost.evil.com", false),
            ("http://user:pw@example.com/v1", "example.com", false),
        ] {
            let d = c(url);
            assert_eq!((d.host.as_str(), d.local), (host, local), "{url}");
        }
    }

    #[test]
    fn card_text_says_where_the_text_goes() {
        assert_eq!(
            destination(ProviderId::Ollama, "").text(),
            "127.0.0.1:11434 (stays on this computer)"
        );
        assert_eq!(
            destination(ProviderId::Openai, "").text(),
            "api.openai.com (leaves this computer)"
        );
    }
}
