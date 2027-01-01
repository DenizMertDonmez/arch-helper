//! Arch Linux haber akışının (RSS) salt okunur denetimi.

use std::time::Duration;

use crate::command::CommandRunner;
use crate::config::NewsConfig;
use crate::providers::in_path;
use crate::CoreError;

pub const DEFAULT_NEWS_URL: &str = "https://archlinux.org/feeds/news/";

const MAX_NEWS_ITEMS: usize = 10;
const MAX_TITLE_CHARS: usize = 160;
const MAX_SUMMARY_CHARS: usize = 400;
const MAX_LINK_CHARS: usize = 512;
const MAX_PUBLISHED_CHARS: usize = 80;
const MAX_ENTITY_LEN: usize = 10;

/// Başlık veya özette geçmesi güncelleme öncesi dikkat gerektiren ifadeler.
/// Sezgisel bir listedir; Arch haberlerinin tamamını okumak yerine geçmez.
const CRITICAL_PHRASES: &[&str] = &[
    "manual intervention",
    "manual action",
    "manual step",
    "requires manual",
    "require manual",
    "must be updated",
    "must be replaced",
    "to be replaced",
    "breaking",
    "critical",
    "data loss",
    "unbootable",
    "boot failure",
    "fails to boot",
    "remote code execution",
    "security advisory",
    "cve-",
    "downgrade",
    "incompatible",
    "reinstall",
    "migrat",
    "keyring",
    "urgent",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsItem {
    pub title: String,
    pub link: String,
    pub published: Option<String>,
    pub summary: String,
    pub critical: bool,
}

#[derive(Debug, Clone)]
pub struct NewsChecker {
    url: String,
    timeout: Duration,
}

impl NewsChecker {
    pub fn new(config: &NewsConfig, timeout: Duration) -> Self {
        Self {
            url: config.url.clone(),
            timeout,
        }
    }

    pub fn is_available(&self) -> bool {
        in_path("curl")
    }

    /// RSS akışını `curl` ile indirir ve en yeni haberleri döndürür.
    pub async fn check(&self) -> Result<Vec<NewsItem>, CoreError> {
        let max_time = self.timeout.as_secs().max(1).to_string();
        let body = CommandRunner::new(self.timeout)
            .run_ok(
                "curl",
                &[
                    "--fail",
                    "--silent",
                    "--show-error",
                    "--location",
                    "--user-agent",
                    "arch-helper",
                    "--max-time",
                    &max_time,
                    "--",
                    self.url.as_str(),
                ],
            )
            .await?;
        parse_feed(&body)
    }
}

fn parse_error(message: impl Into<String>) -> CoreError {
    CoreError::Parse {
        provider: "arch-news",
        message: message.into(),
    }
}

fn parse_feed(xml: &str) -> Result<Vec<NewsItem>, CoreError> {
    if !xml.contains("<rss") {
        return Err(parse_error("RSS kök öğesi bulunamadı"));
    }
    let mut items = Vec::new();
    let mut rest = xml;
    while items.len() < MAX_NEWS_ITEMS {
        let Some(open) = [rest.find("<item>"), rest.find("<item ")]
            .into_iter()
            .flatten()
            .min()
        else {
            break;
        };
        let after_open = &rest[open..];
        let Some(open_end) = after_open.find('>') else {
            return Err(parse_error("kapanmamış <item> etiketi"));
        };
        let body = &after_open[open_end + 1..];
        let Some(close) = body.find("</item>") else {
            return Err(parse_error("kapanmamış <item> öğesi"));
        };
        if let Some(item) = parse_item(&body[..close]) {
            items.push(item);
        }
        rest = &body[close + "</item>".len()..];
    }
    if items.is_empty() {
        return Err(parse_error("RSS akışında geçerli haber öğesi bulunamadı"));
    }
    Ok(items)
}

fn parse_item(block: &str) -> Option<NewsItem> {
    let title = sanitize(
        &decode_entities(&extract_tag(block, "title")?),
        MAX_TITLE_CHARS,
    );
    if title.is_empty() {
        return None;
    }
    let link = sanitize_link(&decode_entities(&extract_tag(block, "link")?))?;
    let published = extract_tag(block, "pubDate")
        .map(|raw| sanitize(&decode_entities(&raw), MAX_PUBLISHED_CHARS))
        .filter(|text| !text.is_empty());
    let summary = extract_tag(block, "description")
        .map(|raw| {
            let markup = decode_entities(&raw);
            let stripped = strip_tags(&markup);
            sanitize(&decode_entities(&stripped), MAX_SUMMARY_CHARS)
        })
        .unwrap_or_default();
    let critical = is_critical(&title, &summary);
    Some(NewsItem {
        title,
        link,
        published,
        summary,
        critical,
    })
}

/// `<tag>...</tag>` veya `<tag><![CDATA[...]]></tag>` içeriğini döndürür.
fn extract_tag(block: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut search = 0;
    while let Some(found) = block[search..].find(&open) {
        let start = search + found;
        let name_end = start + open.len();
        let boundary = block[name_end..]
            .chars()
            .next()
            .is_some_and(|ch| ch == '>' || ch.is_whitespace());
        if !boundary {
            search = name_end;
            continue;
        }
        let tag_end = name_end + block[name_end..].find('>')?;
        let content = &block[tag_end + 1..];
        if let Some(cdata) = content.strip_prefix("<![CDATA[") {
            return cdata.find("]]>").map(|end| cdata[..end].to_owned());
        }
        return content.find(&close).map(|end| content[..end].to_owned());
    }
    None
}

fn decode_entities(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(index) = rest.find('&') {
        output.push_str(&rest[..index]);
        let after = &rest[index + 1..];
        let entity = after
            .find(';')
            .filter(|end| *end <= MAX_ENTITY_LEN)
            .and_then(|end| decode_entity(&after[..end]).map(|value| (end, value)));
        match entity {
            Some((end, value)) => {
                output.push_str(&value);
                rest = &after[end + 1..];
            }
            None => {
                output.push('&');
                rest = after;
            }
        }
    }
    output.push_str(rest);
    output
}

fn decode_entity(name: &str) -> Option<String> {
    match name {
        "amp" => return Some("&".into()),
        "lt" => return Some("<".into()),
        "gt" => return Some(">".into()),
        "quot" => return Some("\"".into()),
        "apos" => return Some("'".into()),
        "nbsp" => return Some(" ".into()),
        _ => {}
    }
    let number = name.strip_prefix('#')?;
    let value = match number.strip_prefix(['x', 'X']) {
        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
        None => number.parse::<u32>().ok()?,
    };
    if value == 0 || value > 0x10_FFFF {
        return None;
    }
    char::from_u32(value).map(|ch| ch.to_string())
}

fn strip_tags(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(open) = rest.find('<') {
        output.push_str(&rest[..open]);
        let after = &rest[open..];
        let Some(close) = after.find('>') else {
            return output;
        };
        if !after.starts_with("</") {
            output.push(' ');
        }
        rest = &after[close + 1..];
    }
    output.push_str(rest);
    output
}

/// Denetim karakterlerini ve fazla boşlukları temizler; metni sınırlar.
fn sanitize(input: &str, limit: usize) -> String {
    let mut output = String::new();
    let mut count = 0_usize;
    let mut truncated = false;
    for ch in input.chars() {
        if ch.is_control() || ch.is_whitespace() {
            if !output.is_empty() && !output.ends_with(' ') {
                if count >= limit {
                    truncated = true;
                    break;
                }
                output.push(' ');
                count += 1;
            }
            continue;
        }
        if count >= limit {
            truncated = true;
            break;
        }
        output.push(ch);
        count += 1;
    }
    while output.ends_with(' ') {
        output.pop();
    }
    if truncated {
        output.push('…');
    }
    output
}

fn sanitize_link(raw: &str) -> Option<String> {
    let link = raw.trim();
    let (scheme, rest) = link.split_once("://")?;
    if !matches!(scheme, "https" | "http")
        || rest.is_empty()
        || link.len() > MAX_LINK_CHARS
        || link.chars().any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return None;
    }
    Some(link.to_owned())
}

fn is_critical(title: &str, summary: &str) -> bool {
    let haystack = format!("{title} {summary}").to_lowercase();
    CRITICAL_PHRASES
        .iter()
        .any(|phrase| haystack.contains(phrase))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEED: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<rss version="2.0"><channel><title>Arch Linux: Recent news updates</title>
<item>
  <title>Manual intervention required for keyring update</title>
  <link>https://archlinux.org/news/keyring-update/</link>
  <description>&lt;p&gt;Run &lt;code&gt;pacman -Sy archlinux-keyring&lt;/code&gt; &amp;amp; follow the steps.&lt;/p&gt;
&lt;p&gt;More on &lt;a href="https://example.org"&gt;the wiki&lt;/a&gt;.&lt;/p&gt;</description>
  <pubDate>Thu, 24 Dec 2026 19:10:55 +0000</pubDate>
</item>
<item>
  <title><![CDATA[Delays in onboarding]]></title>
  <link>https://archlinux.org/news/delays-in-onboarding/</link>
  <description><![CDATA[<p>We are <strong>working</strong> on this &#39;issue&#39; &amp; more.</p>]]></description>
  <pubDate>Tue, 08 Dec 2026 15:42:33 +0000</pubDate>
</item>
<item>
  <title>Broken item without link</title>
</item>
</channel></rss>"#;

    #[test]
    fn parses_feed_and_decodes_html_and_entities() -> Result<(), CoreError> {
        let items = parse_feed(FEED)?;
        assert_eq!(items.len(), 2);
        let first = items.first().ok_or_else(|| CoreError::Parse {
            provider: "test",
            message: "ilk öğe yok".into(),
        })?;
        assert_eq!(
            first.title,
            "Manual intervention required for keyring update"
        );
        assert_eq!(first.link, "https://archlinux.org/news/keyring-update/");
        assert_eq!(
            first.summary,
            "Run pacman -Sy archlinux-keyring & follow the steps. More on the wiki."
        );
        assert_eq!(
            first.published.as_deref(),
            Some("Thu, 24 Dec 2026 19:10:55 +0000")
        );
        assert!(first.critical);
        let second = items.get(1).ok_or_else(|| CoreError::Parse {
            provider: "test",
            message: "ikinci öğe yok".into(),
        })?;
        assert_eq!(second.title, "Delays in onboarding");
        assert_eq!(second.summary, "We are working on this 'issue' & more.");
        assert!(!second.critical);
        Ok(())
    }

    #[test]
    fn critical_detection_uses_documented_keywords() {
        assert!(is_critical(
            "Update to php to prevent remote code execution",
            ""
        ));
        assert!(is_critical("Migration to new repository signing", ""));
        assert!(is_critical(
            "Regular news",
            "A CVE-2026-1234 affects package."
        ));
        assert!(!is_critical(
            "Delays in onboarding",
            "We are working on it."
        ));
    }

    #[test]
    fn malformed_or_empty_feed_is_an_error() {
        assert!(parse_feed("").is_err());
        assert!(parse_feed("<rss><channel></channel></rss>").is_err());
        assert!(parse_feed("<rss><channel><item><title>x</title></item></channel></rss>").is_err());
        assert!(parse_feed(
            "<rss><channel><item><title>ok</title><link>https://example.org</link>"
        )
        .is_err());
        assert!(parse_feed("<rss><channel><item><title>ok</title><link>file:///etc/passwd</link></item></channel></rss>").is_err());
    }

    #[test]
    fn decodes_named_and_numeric_entities() {
        assert_eq!(
            decode_entities("a &amp; b &lt;c&gt; &#65; &#x42; &unknown; &"),
            "a & b <c> A B &unknown; &"
        );
    }

    #[test]
    fn sanitizes_control_characters_and_limits_text() {
        assert_eq!(
            sanitize("Haber\u{1b}[31m\nnew\tline\u{7}", 100),
            "Haber [31m new line"
        );
        let long = "a".repeat(500);
        let result = sanitize(&long, 10);
        assert_eq!(result.chars().count(), 11);
        assert!(result.ends_with('…'));
        assert!(sanitize_link("javascript:alert(1)").is_none());
        assert!(sanitize_link("https://example.org/a b").is_none());
        assert_eq!(
            sanitize_link("https://example.org/news").as_deref(),
            Some("https://example.org/news")
        );
    }

    #[test]
    fn limits_number_of_news_items() {
        let mut feed = String::from("<rss><channel>");
        for index in 0..15 {
            feed.push_str(&format!(
                "<item><title>Haber {index}</title><link>https://example.org/{index}</link></item>"
            ));
        }
        feed.push_str("</channel></rss>");
        let items = parse_feed(&feed);
        assert!(matches!(items, Ok(ref items) if items.len() == MAX_NEWS_ITEMS));
    }
}
