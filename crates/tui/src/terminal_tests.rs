// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

#[test]
fn background_is_read_from_every_form_terminals_answer_with() {
    for (reply, expected) in [
        // WezTerm, kitty, Ghostty: four digits, closed by ST.
        (
            &b"\x1b]11;rgb:1e1e/1e1e/2e2e\x1b\\\x1b[?65;4c"[..],
            (30, 30, 46),
        ),
        // Terminal.app closes with BEL.
        (b"\x1b]11;rgb:ffff/ffff/ffff\x07\x1b[?1;2c", (255, 255, 255)),
        (b"\x1b]11;rgb:28/2a/36\x1b\\\x1b[?6c", (40, 42, 54)),
        // A translucent background comes with its opacity.
        (b"\x1b]11;rgba:0000/8080/ffff/cccc\x07", (0, 128, 255)),
        // A key pressed meanwhile.
        (b"j\x1b]11;rgb:f/0/f\x07", (255, 0, 255)),
    ] {
        let (r, g, b) = expected;
        assert_eq!(
            parse_background(reply),
            Some(Color::Rgb(r, g, b)),
            "{}",
            reply.escape_ascii()
        );
    }
}

#[test]
fn an_answer_without_a_whole_color_is_none() {
    for reply in [
        &b""[..],
        b"\x1b[?65;4c",
        b"\x1b]11;rgb:1e1e/1e1e\x1b\\",
        b"\x1b]11;rgb:1e1e/1e1e/2e",
        b"\x1b]11;rgb:zz/00/00\x07",
        b"\x1b]11;rgb:11111/00/00\x07",
        b"\x1b]10;rgb:ff/ff/ff\x07",
    ] {
        assert_eq!(parse_background(reply), None, "{}", reply.escape_ascii());
    }
}

#[test]
fn the_wait_ends_at_a_whole_device_attributes_answer_only() {
    assert!(has_device_attributes(b"\x1b]11;rgb:0/0/0\x07\x1b[?65;1;9c"));
    assert!(!has_device_attributes(b"\x1b]11;rgb:c/c/c\x07"));
    assert!(!has_device_attributes(b"\x1b]11;rgb:0/0/0\x07\x1b[?65;1"));
    assert!(!has_device_attributes(b"\x1b[?997;1n"));
}

/// The keys an answer to OSC 11 reads as, once it reaches the input: ESC and the next
/// character make Alt and that character, BEL is Ctrl+G.
fn answer_as_keys(answer: &str) -> Vec<Event> {
    let mut chars = answer.chars();
    let mut keys = Vec::new();
    while let Some(c) = chars.next() {
        let (c, modifiers) = match c {
            '\x1b' => (chars.next().unwrap(), KeyModifiers::ALT),
            '\x07' => ('g', KeyModifiers::CONTROL),
            c => (c, KeyModifiers::NONE),
        };
        keys.push(key(c, modifiers));
    }
    keys
}

fn key(c: char, modifiers: KeyModifiers) -> Event {
    Event::Key(KeyEvent::new(KeyCode::Char(c), modifiers))
}

// Regression: an answer that came after the wait was taken for key presses: its `r`
// marked the selected item as read, its `/` opened the text filter.
#[test]
fn a_late_answer_is_not_taken_for_key_presses() {
    for answer in [
        "\x1b]11;rgb:0b0b/0000/ffff\x1b\\",
        "\x1b]11;rgb:FFFF/ffff/ffff\x07",
        "\x1b]11;rgba:0b0b/0000/ffff/cccc\x1b\\",
    ] {
        let mut late = LateAnswer::default();
        assert!(!late.takes(&key('r', KeyModifiers::NONE)), "before");
        for event in answer_as_keys(answer) {
            assert!(late.takes(&event), "{answer:?}: {event:?}");
        }
        for c in ['r', '/', 'b'] {
            assert!(!late.takes(&key(c, KeyModifiers::NONE)), "{c} after");
        }
    }
}

#[test]
fn keys_that_are_no_answer_are_left_alone() {
    // Alt+] is no command: the keys after it are.
    let mut late = LateAnswer::default();
    late.takes(&key(']', KeyModifiers::ALT));
    assert!(!late.takes(&key('r', KeyModifiers::NONE)));

    // An answer cut short holds nothing back for long.
    let cut = answer_as_keys("\x1b]11;rgb:0b");
    let mut late = LateAnswer::default();
    assert!(cut.iter().all(|event| late.takes(event)));
    assert!(!late.takes(&key('c', KeyModifiers::CONTROL)));
    assert!(!late.takes(&key('r', KeyModifiers::NONE)));

    let mut late = LateAnswer::default();
    assert!(cut.iter().all(|event| late.takes(event)));
    let held = (0..100)
        .take_while(|_| late.takes(&key('b', KeyModifiers::NONE)))
        .count();
    assert!(held < 30, "{held} keys held back");
}

#[test]
fn a_resize_amid_a_late_answer_does_not_let_the_rest_through() {
    let mut late = LateAnswer::default();
    for event in answer_as_keys("\x1b]11;rgb:0b0b/0000/ffff\x1b\\") {
        assert!(!late.takes(&Event::Resize(100, 30)));
        assert!(late.takes(&event), "{event:?}");
    }
}
