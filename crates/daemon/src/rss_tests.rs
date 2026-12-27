// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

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
