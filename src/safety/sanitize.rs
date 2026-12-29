/// Wraps text from the user's files, so the model can tell data from orders.
///
/// The marker includes a hash of the text. A file can't contain the hash of
/// itself, so it can't fake the closing marker.
pub fn wrap_untrusted(label: &str, text: &str) -> String {
    let text = clean(text);
    let hash = blake3::hash(text.as_bytes()).to_hex();
    let id = &hash[..16];
    format!("<untrusted {label} id={id}>\n{text}\n</untrusted id={id}>")
}

/// Removes characters that people can't see but the model can.
pub fn clean(text: &str) -> String {
    text.chars()
        .filter(|&c| matches!(c, '\n' | '\t') || !(c.is_control() || is_invisible(c)))
        .collect()
}

/// Zero-width, direction-changing and "tag" characters.
pub fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{200B}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2069}' | '\u{FEFF}' | '\u{E0000}'..='\u{E007F}'
    )
}
