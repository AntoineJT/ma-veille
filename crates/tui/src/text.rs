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
