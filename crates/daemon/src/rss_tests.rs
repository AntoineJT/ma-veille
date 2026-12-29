// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use std::collections::HashSet;
use std::io::{Read, Write};
use std::net::TcpListener;

fn entries(feed: &str) -> Vec<NewItem> {
    let address = Url::parse("https://f/blog/feed?token=s3cret").unwrap();
    parse(feed.as_bytes(), &address, "F").unwrap()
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

// Regression: on macOS, a feed whose server accepts only TLS 1.3 was never fetched, as the
// system's library stops at TLS 1.2.
#[tokio::test]
async fn tls_1_3_is_offered_to_a_server() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    // The first message of a client lists the versions it speaks: hanging up is enough.
    let hello = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut hello = vec![0; 4096];
        let n = stream.read(&mut hello).unwrap();
        hello.truncate(n);
        hello
    });
    let _ = poll_once(&feed(format!("https://127.0.0.1:{port}")), &Client::new()).await;
    let hello = hello.join().unwrap();
    // The extension 0x002b, its length, then the versions after their own length.
    let offered = hello.windows(5).enumerate().any(|(i, bytes)| {
        let [0x00, 0x2b, 0x00, length, versions] = *bytes else {
            return false;
        };
        let (pairs, _) = hello[i + 5..].as_chunks::<2>();
        let mut listed = pairs.iter().take(usize::from(versions) / 2);
        length == versions + 1 && listed.any(|version| version == &[0x03, 0x04])
    });
    assert!(offered, "TLS 1.3 is not among the versions offered");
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

const RELATIVE_LINKS: &str = r#"<rss version="2.0"><channel><title>F</title>
    <item><title>root</title><link>/posts/1</link></item>
    <item><title>beside</title><link>posts/2</link></item>
    <item><title>query</title><link>?p=3</link></item>
    <item><title>empty</title><link>#</link></item>
    <item><title>whole</title><link>https://elsewhere/5</link></item>
    <item><title>own id</title><link>/posts/6</link><guid>six</guid></item></channel></rss>"#;

// Regression: such a link was stored as it is, and could not be opened.
#[test]
fn a_relative_link_starts_from_the_address_of_the_feed() {
    let items = entries(RELATIVE_LINKS);
    let urls: Vec<_> = items.iter().flat_map(|item| item.url.as_deref()).collect();
    assert_eq!(
        urls,
        [
            "https://f/posts/1",
            "https://f/blog/posts/2",
            "https://f/blog/feed?p=3",
            "https://f/blog/feed#", // without the token of the feed
            "https://elsewhere/5",
            "https://f/posts/6",
        ]
    );
}

// Another id would bring back, as new, every item already stored and read.
#[test]
fn the_ids_are_those_of_the_items_already_stored() {
    let ids: Vec<_> = entries(RELATIVE_LINKS)
        .into_iter()
        .map(|i| i.guid)
        .collect();
    let stored = feed_rs::parser::parse(RELATIVE_LINKS.as_bytes()).unwrap();
    let stored: Vec<_> = stored.entries.into_iter().map(|e| e.id).collect();
    assert_eq!(ids, stored);
}

#[tokio::test]
async fn a_link_does_not_take_the_login_of_the_feed() {
    let body = r#"<rss version="2.0"><channel><item><link>/1</link></item></channel></rss>"#;
    let port = serve("", body, 1);
    let url = format!("http://me:s3cret@127.0.0.1:{port}/feed");
    let items = poll_once(&feed(url), &Client::new()).await.unwrap();
    let expected = format!("http://127.0.0.1:{port}/1");
    assert_eq!(items[0].url.as_deref(), Some(expected.as_str()));
}

// Regression: these items were given a random id, so they were stored again at each poll.
#[test]
fn an_item_without_id_nor_link_keeps_its_id() {
    let ids = || -> Vec<_> {
        let items = entries(
            r#"<rss version="2.0"><channel><title>F</title>
                <item><title>Backup</title><description>went well</description></item>
                <item><title>Backup</title><description>failed</description></item>
                <item><description>no title</description></item></channel></rss>"#,
        );
        items.into_iter().map(|item| item.guid).collect()
    };
    let first = ids();
    assert_eq!(first, ids());
    // All stored, as each has its own.
    assert_eq!(first.iter().collect::<HashSet<_>>().len(), 3);
}

// Regression: feed-rs makes the id of an item that has none from its link and title, so an item
// came back as new each time its title was corrected.
#[test]
fn an_item_without_id_is_known_by_its_link() {
    let known_by_link = |items: &str| -> Vec<_> {
        let feed = format!(r#"<rss version="2.0"><channel>{items}</channel></rss>"#);
        entries(&feed).iter().map(|i| i.known_by_link).collect()
    };
    let one = "<item><title>A</title><link>https://f/1</link></item>";
    let other = "<item><title>B</title><link>https://f/2</link></item>";
    assert_eq!(known_by_link(&format!("{one}{other}")), [true, true]);
    // Several items of one page, such as a changelog: only their titles tell them apart.
    let same_page = "<item><title>C</title><link>https://f/1</link></item>";
    assert_eq!(
        known_by_link(&format!("{one}{other}{same_page}")),
        [false, true, false]
    );
    let with_id = "<item><guid>3</guid><link>https://f/3</link></item>";
    let without_link = "<item><title>D</title></item>";
    assert_eq!(
        known_by_link(&format!("{with_id}{without_link}")),
        [false, false]
    );
}

// `Vec<T>` is a tag in HTML: a plain title is stored so that it reads as written.
#[test]
fn a_title_is_one_line_of_html() {
    let atom = entries(
        r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>F</title><id>f</id>
            <entry><id>e1</id><title>Vec&lt;T&gt;
              explained</title></entry>
            <entry><id>e2</id><title type="html">Tom &amp;amp; &lt;b&gt;Jerry&lt;/b&gt;</title></entry>
            </feed>"#,
    );
    let titles: Vec<_> = atom.iter().flat_map(|item| item.title.as_deref()).collect();
    assert_eq!(titles, ["Vec&lt;T&gt; explained", "Tom &amp; <b>Jerry</b>"]);
}

// Regression: YouTube describes its videos there, and they were shown without a word.
// The Yahoo address is the name of the format, Media RSS, which YouTube uses.
#[test]
fn the_description_of_a_video_is_kept() {
    let items = entries(
        r#"<feed xmlns="http://www.w3.org/2005/Atom" xmlns:media="http://search.yahoo.com/mrss/">
            <title>F</title><id>f</id><entry><id>e1</id><title>t</title>
            <media:group><media:title>t</media:title>
            <media:description>First line, a &lt; b
second line</media:description></media:group></entry></feed>"#,
    );
    assert_eq!(
        items[0].summary.as_deref(),
        Some("First line, a &lt; b<br>second line")
    );
}

#[test]
fn an_item_whose_title_is_missing_or_blank_has_none() {
    let items = entries(
        r#"<rss version="2.0"><channel><title>F</title>
            <item><guid>1</guid><description>a post</description></item>
            <item><guid>2</guid><title></title></item>
            <item><guid>3</guid><title> </title></item></channel></rss>"#,
    );
    let titles: Vec<_> = items.iter().map(|item| item.title.as_deref()).collect();
    assert_eq!(titles, [None, None, None]);
}
