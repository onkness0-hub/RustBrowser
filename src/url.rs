// SPDX-License-Identifier: MIT

//! Разбор того, что пользователь ввёл в адресную строку.
//!
//! Всё, что не является явным адресом сайта, уходит в выбранную поисковую систему
//! (по умолчанию — Google, как в Chrome).

use serde::{Deserialize, Serialize};
use url::Url;

/// Поисковая система для запросов из адресной строки и стартовой страницы.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SearchEngine {
    /// Google — поиск, который используется в браузере Chrome. Выбран по умолчанию.
    #[default]
    #[serde(rename = "google")]
    Google,
    #[serde(rename = "duckduckgo")]
    DuckDuckGo,
}

impl SearchEngine {
    /// Короткий идентификатор для обмена с интерфейсом и файла настроек.
    pub fn id(self) -> &'static str {
        match self {
            Self::Google => "google",
            Self::DuckDuckGo => "duckduckgo",
        }
    }

    /// Поисковый URL для запроса.
    pub fn search_url(self, query: &str) -> String {
        let base = match self {
            Self::Google => "https://www.google.com/search",
            Self::DuckDuckGo => "https://duckduckgo.com/",
        };
        let mut url = Url::parse(base).expect("базовый URL поисковика корректен");
        url.query_pairs_mut().append_pair("q", query);
        url.into()
    }
}

/// Является ли строка веб-адресом, который браузер должен показывать в адресной строке.
pub fn is_web_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("file://")
}

/// Превращает ввод из адресной строки в URL для загрузки.
///
/// `engine` определяет, куда отправлять поисковые запросы.
/// `None` — пустой ввод, переходить некуда.
pub fn resolve_input(raw: &str, engine: SearchEngine) -> Option<String> {
    let input = raw.trim();
    if input.is_empty() {
        return None;
    }

    let lower = input.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("file://")
    {
        return Some(input.to_string());
    }
    if lower == "about:blank" {
        return Some(input.to_string());
    }

    // Явная схема (javascript:, mailto:, data:, tel:, ftp: и т.п.) — не открываем и не
    // исполняем, а отправляем как поисковый запрос. Исключение — host:port вроде
    // `localhost:3000` или `example.com:8080`.
    if let Some(colon) = first_colon_before_path(input) {
        let scheme = &input[..colon];
        let rest = &input[colon + 1..];
        let looks_like_scheme = scheme
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
        if looks_like_scheme && !looks_like_host_port(scheme, rest) {
            return Some(engine.search_url(input));
        }
    }

    if input.chars().any(char::is_whitespace) {
        return Some(engine.search_url(input));
    }

    // localhost и IP-литералы открываем по http.
    let host = input.split(['/', '?', '#', ':']).next().unwrap_or("");
    let host_lower = host.to_ascii_lowercase();
    if host_lower == "localhost"
        || host_lower.ends_with(".localhost")
        || host.parse::<std::net::Ipv4Addr>().is_ok()
    {
        return Some(format!("http://{input}"));
    }

    if looks_like_domain(input) {
        return Some(format!("https://{input}"));
    }

    Some(engine.search_url(input))
}

/// Позиция двоеточия, если оно встречается раньше `/`, `?` и `#`.
fn first_colon_before_path(s: &str) -> Option<usize> {
    for (i, ch) in s.char_indices() {
        match ch {
            ':' => return Some(i),
            '/' | '?' | '#' => return None,
            _ => {}
        }
    }
    None
}

/// `схема:остаток` на самом деле является `хост:порт`?
fn looks_like_host_port(scheme: &str, rest: &str) -> bool {
    let port_like = rest.chars().next().is_some_and(|c| c.is_ascii_digit());
    if !port_like {
        return false;
    }
    scheme.eq_ignore_ascii_case("localhost")
        || scheme.contains('.')
        || scheme.chars().all(|c| c.is_ascii_digit())
}

/// Похож ли ввод на доменное имя (`example.com`, `sub.example.co.uk`, `сайт.рф`,
/// с необязательным портом и путём).
fn looks_like_domain(input: &str) -> bool {
    let host_port = input.split(['/', '?', '#']).next().unwrap_or("");
    let host = host_port.split(':').next().unwrap_or("");
    let host = host.trim_end_matches('.');
    if host.is_empty() {
        return false;
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    let tld = labels[labels.len() - 1];
    let tld_ok = tld.len() >= 2
        && (tld.chars().all(|c| c.is_alphabetic() || c == '-')
            || tld.to_ascii_lowercase().starts_with("xn--"));
    if !tld_ok {
        return false;
    }
    labels.iter().all(|label| {
        !label.is_empty()
            && label
                .chars()
                .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_engine_is_google() {
        assert_eq!(SearchEngine::default(), SearchEngine::Google);
        assert_eq!(SearchEngine::Google.id(), "google");
        assert_eq!(SearchEngine::DuckDuckGo.id(), "duckduckgo");
    }

    #[test]
    fn engine_serializes_as_lowercase_id() {
        assert_eq!(
            serde_json::to_string(&SearchEngine::Google).unwrap(),
            "\"google\""
        );
        assert_eq!(
            serde_json::to_string(&SearchEngine::DuckDuckGo).unwrap(),
            "\"duckduckgo\""
        );
        let parsed: SearchEngine = serde_json::from_str("\"duckduckgo\"").unwrap();
        assert_eq!(parsed, SearchEngine::DuckDuckGo);
    }

    #[test]
    fn explicit_urls_pass_through() {
        for engine in [SearchEngine::Google, SearchEngine::DuckDuckGo] {
            assert_eq!(
                resolve_input("https://example.com/a?b=c#d", engine).as_deref(),
                Some("https://example.com/a?b=c#d")
            );
            assert_eq!(
                resolve_input("  http://example.com  ", engine).as_deref(),
                Some("http://example.com")
            );
            assert_eq!(
                resolve_input("file:///C:/tmp/page.html", engine).as_deref(),
                Some("file:///C:/tmp/page.html")
            );
            assert_eq!(
                resolve_input("about:blank", engine).as_deref(),
                Some("about:blank")
            );
        }
    }

    #[test]
    fn bare_domain_gets_https() {
        for engine in [SearchEngine::Google, SearchEngine::DuckDuckGo] {
            assert_eq!(
                resolve_input("example.com", engine).as_deref(),
                Some("https://example.com")
            );
            assert_eq!(
                resolve_input("sub.example.co.uk/path?x=1", engine).as_deref(),
                Some("https://sub.example.co.uk/path?x=1")
            );
            assert_eq!(
                resolve_input("example.com:8080/path", engine).as_deref(),
                Some("https://example.com:8080/path")
            );
            assert_eq!(
                resolve_input("сайт.рф", engine).as_deref(),
                Some("https://сайт.рф")
            );
        }
    }

    #[test]
    fn localhost_and_ipv4_use_http() {
        for engine in [SearchEngine::Google, SearchEngine::DuckDuckGo] {
            assert_eq!(
                resolve_input("localhost:3000", engine).as_deref(),
                Some("http://localhost:3000")
            );
            assert_eq!(
                resolve_input("localhost", engine).as_deref(),
                Some("http://localhost")
            );
            assert_eq!(
                resolve_input("127.0.0.1:8080/status", engine).as_deref(),
                Some("http://127.0.0.1:8080/status")
            );
            assert_eq!(
                resolve_input("app.localhost:5173", engine).as_deref(),
                Some("http://app.localhost:5173")
            );
        }
    }

    #[test]
    fn words_become_google_search_by_default() {
        let google = SearchEngine::Google;
        assert_eq!(
            resolve_input("rust browser", google).as_deref(),
            Some("https://www.google.com/search?q=rust+browser")
        );
        assert_eq!(
            resolve_input("привет мир", google).as_deref(),
            Some(
                "https://www.google.com/search?q=%D0%BF%D1%80%D0%B8%D0%B2%D0%B5%D1%82+%D0%BC%D0%B8%D1%80"
            )
        );
        assert_eq!(
            resolve_input("c++ & rust", google).as_deref(),
            Some("https://www.google.com/search?q=c%2B%2B+%26+rust")
        );
    }

    #[test]
    fn words_become_duckduckgo_search_when_selected() {
        let ddg = SearchEngine::DuckDuckGo;
        assert_eq!(
            resolve_input("rust browser", ddg).as_deref(),
            Some("https://duckduckgo.com/?q=rust+browser")
        );
        assert_eq!(
            resolve_input("привет мир", ddg).as_deref(),
            Some(
                "https://duckduckgo.com/?q=%D0%BF%D1%80%D0%B8%D0%B2%D0%B5%D1%82+%D0%BC%D0%B8%D1%80"
            )
        );
        assert_eq!(
            resolve_input("c++ & rust", ddg).as_deref(),
            Some("https://duckduckgo.com/?q=c%2B%2B+%26+rust")
        );
    }

    #[test]
    fn empty_input_does_nothing() {
        for engine in [SearchEngine::Google, SearchEngine::DuckDuckGo] {
            assert_eq!(resolve_input("", engine), None);
            assert_eq!(resolve_input("   \t\n ", engine), None);
        }
    }

    #[test]
    fn dangerous_or_unknown_schemes_are_searched() {
        for engine in [SearchEngine::Google, SearchEngine::DuckDuckGo] {
            let prefix = match engine {
                SearchEngine::Google => "https://www.google.com/search?q=",
                SearchEngine::DuckDuckGo => "https://duckduckgo.com/?q=",
            };
            for input in [
                "javascript:alert(1)",
                "JavaScript:alert(1)",
                "data:text/html,<h1>x</h1>",
                "mailto:user@example.com",
                "tel:12345",
                "vbscript:msgbox(1)",
            ] {
                let resolved =
                    resolve_input(input, engine).expect("должен получиться поисковый URL");
                assert!(
                    resolved.starts_with(prefix),
                    "{engine:?}: {input} -> {resolved}"
                );
            }
        }
    }

    #[test]
    fn numeric_like_strings_are_searched() {
        let google = SearchEngine::Google;
        assert_eq!(
            resolve_input("2.5", google).as_deref(),
            Some("https://www.google.com/search?q=2.5")
        );
        assert_eq!(
            resolve_input("foo", google).as_deref(),
            Some("https://www.google.com/search?q=foo")
        );
        assert_eq!(
            resolve_input("foo", SearchEngine::DuckDuckGo).as_deref(),
            Some("https://duckduckgo.com/?q=foo")
        );
    }

    #[test]
    fn query_reserved_characters_are_encoded() {
        assert_eq!(
            SearchEngine::Google.search_url("a+b&c=d#e"),
            "https://www.google.com/search?q=a%2Bb%26c%3Dd%23e"
        );
        assert_eq!(
            SearchEngine::DuckDuckGo.search_url("a+b&c=d#e"),
            "https://duckduckgo.com/?q=a%2Bb%26c%3Dd%23e"
        );
    }

    #[test]
    fn web_url_detection() {
        assert!(is_web_url("https://example.com"));
        assert!(is_web_url("HTTP://example.com"));
        assert!(is_web_url("file:///C:/x.html"));
        assert!(!is_web_url("about:blank"));
        assert!(!is_web_url("data:text/html,hi"));
        assert!(!is_web_url(""));
    }
}
