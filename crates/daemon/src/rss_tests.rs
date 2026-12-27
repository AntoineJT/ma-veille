// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use std::io::{Read, Write};
use std::net::TcpListener;

fn entries(feed: &str) -> Vec<NewItem> {
    let parsed = feed_rs::parser::parse(feed.as_bytes()).unwrap();
    parsed
        .entries
        .iter()
        .map(|e| feed_item_to_item(e, &parsed.feed_type, "F"))
        .collect()
}

// Regression: summaries are shown as HTML since 0.3.0, so a plain-text summary
// (Atom type="text", the default) lost its line breaks, and text that looks like
// a tag (`Vec<T>`) vanished.
#[test]
fn plain_text_summary_is_stored_as_html_that_shows_it_as_written() {
    let items = entries(
        r#"<?xml version="1.0"?><feed xmlns="http://www.w3.org/2005/Atom"><title>F</title><id>f</id><updated>2026-12-01T00:00:00Z</updated>
            <entry><id>e1</id><title>t</title><updated>2026-12-01T00:00:00Z</updated>
            <summary type="text">Changes:
- Vec&lt;T&gt; &amp; co
- fix B</summary></entry>
            <entry><id>e2</id><title>t</title><updated>2026-12-01T00:00:00Z</updated>
            <summary type="html">&lt;p&gt;kept &lt;b&gt;as&lt;/b&gt; html&lt;/p&gt;</summary></entry></feed>"#,
    );
    assert_eq!(
        items[0].summary.as_deref(),
        Some("Changes:<br>- Vec&lt;T&gt; &amp; co<br>- fix B")
    );
    assert_eq!(
        items[1].summary.as_deref(),
        Some("<p>kept <b>as</b> html</p>")
    );
}

// Regression: feed-rs types every RSS 1.0 <description> as text/plain, though
// these feeds put HTML there; escaping it showed the tags as text.
#[test]
fn rss1_description_is_kept_as_html() {
    let items = entries(
        r#"<?xml version="1.0"?><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns="http://purl.org/rss/1.0/">
            <channel rdf:about="f"><title>F</title><link>https://f</link><description>d</description></channel>
            <item rdf:about="https://f/1"><title>t</title><link>https://f/1</link>
            <description>&lt;p&gt;Hello &lt;b&gt;world&lt;/b&gt;&lt;/p&gt;</description></item></rdf:RDF>"#,
    );
    assert_eq!(
        items[0].summary.as_deref(),
        Some("<p>Hello <b>world</b></p>")
    );
}

// Regression: the log named the whole address of a feed that failed, its token included.
#[tokio::test]
async fn a_fetch_error_does_not_show_the_address() {
    let feed = FeedConfig {
        name: "Private".into(),
        // Nothing listens on port 1.
        url: "http://127.0.0.1:1/feed.atom?token=s3cret".into(),
        enabled: true,
    };
    let error = poll_once(&feed, &Client::new()).await.unwrap_err();
    let logged = format!("{error:#}");
    assert!(!logged.contains("127.0.0.1:1/"), "{logged}");
    assert!(!logged.contains("s3cret"), "{logged}");
}

/// Answers one request with `head`, then `body` over and over until the client hangs up.
/// Returns the port.
fn serve(head: &'static str, body: &'static str, times: usize) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = stream.read(&mut [0; 4096]).unwrap();
        let head = format!("HTTP/1.1 200 OK\r\n{head}Connection: close\r\n\r\n");
        stream.write_all(head.as_bytes()).unwrap();
        for _ in 0..times {
            if stream.write_all(body.as_bytes()).is_err() {
                break;
            }
        }
    });
    port
}

fn feed(url: String) -> FeedConfig {
    FeedConfig {
        name: "F".into(),
        url,
        enabled: true,
    }
}

// The size is not always announced: a feed is measured as it arrives.
#[tokio::test]
async fn a_feed_too_large_is_refused() {
    let line = "<!-- a comment that never says anything of interest, again and again -->";
    let port = serve("", line, 2 * MAX_FEED_BYTES / line.len());
    let url = format!("http://127.0.0.1:{port}/feed?token=s3cret");
    let error = poll_once(&feed(url), &Client::new()).await.unwrap_err();
    assert_eq!(format!("{error:#}"), "larger than 20 MB");
}

// Regression: an Atom item opened its first link, whatever that link was for.
#[test]
fn an_atom_item_opens_its_page() {
    let items = entries(
        r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>F</title><id>f</id>
            <entry><id>e1</id><title>t</title>
            <link rel="replies" href="https://f/1/comments"/>
            <link rel="edit" href="https://f/1/edit"/>
            <link rel="alternate" href="https://f/1"/></entry>
            <entry><id>e2</id><title>t</title>
            <link rel="replies" href="https://f/2/comments"/>
            <link href="https://f/2"/></entry>
            <entry><id>e3</id><title>t</title>
            <link rel="related" href="https://elsewhere/3"/></entry></feed>"#,
    );
    let urls: Vec<_> = items.iter().map(|item| item.url.as_deref()).collect();
    assert_eq!(
        urls,
        [
            Some("https://f/1"),
            Some("https://f/2"),
            Some("https://elsewhere/3") // better than nothing
        ]
    );
}
