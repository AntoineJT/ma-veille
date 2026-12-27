// SPDX-License-Identifier: GPL-3.0-or-later

//! The HTML of the feeds, as text.

/// The title of an RSS item, as one line of text. One that shows no sign of HTML is left
/// alone: many feeds write `Vec<T>` as it is, which would lose its `<T>`.
pub fn title_text(title: &str) -> Option<String> {
    // `&amp;`, `&#8217;`: not any `&` followed by a `;` further on.
    let has_entity = title.split('&').skip(1).any(|after| {
        after.split_once(';').is_some_and(|(name, _)| {
            !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '#')
        })
    });
    if !has_entity && !title.contains("</") {
        return None;
    }
    Some(one_line(&html_to_text(title, usize::from(u16::MAX))))
}

/// The start of a post, as the title of one that has none.
pub fn start_of(html: &str) -> Option<String> {
    // Converting all of a long post for its first words would slow each reload.
    let start: String = html.chars().take(2_000).collect();
    let text = one_line(&html_to_text(&start, 2_000));
    (!text.is_empty()).then(|| truncate_chars(&text, 100))
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Lays HTML out at the panel's width: tables and rules are sized to it, where a wide
/// layout would pad every row to the widest cell. When html2text finds the panel too
/// narrow for a table, a wide layout with trailing padding trimmed is the fallback.
pub fn html_to_text(html: &str, width: usize) -> String {
    let render = |w: usize| {
        html2text::config::with_decorator(html2text::render::TrivialDecorator::new())
            .string_from_read(html.as_bytes(), w)
    };
    render(width.max(20))
        .or_else(|_| {
            render(10_000).map(|t| t.lines().map(str::trim_end).collect::<Vec<_>>().join("\n"))
        })
        .unwrap_or_else(|_| html.to_string())
}

/// At most `max_chars` characters of `s`, the last one "…" when some are left out.
pub fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let kept = s.chars().take(max_chars.saturating_sub(1));
    kept.chain(['…']).collect()
}
