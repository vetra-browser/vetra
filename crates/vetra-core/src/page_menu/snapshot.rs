fn parse_json_hex4(bytes: &[u8], pos: usize) -> Option<u16> {
    let slice = bytes.get(pos..pos + 4)?;
    let s = std::str::from_utf8(slice).ok()?;
    u16::from_str_radix(s, 16).ok()
}

fn parse_json_string_at(src: &str, start_quote: usize) -> Option<(String, usize)> {
    let bytes = src.as_bytes();
    if bytes.get(start_quote).copied() != Some(b'"') {
        return None;
    }
    let mut out = String::new();
    let mut i = start_quote + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => return Some((out, i + 1)),
            b'\\' => {
                i += 1;
                let esc = *bytes.get(i)?;
                i += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let code = parse_json_hex4(bytes, i)?;
                        i += 4;
                        if (0xD800..=0xDBFF).contains(&code) {
                            if bytes.get(i..i + 2) == Some(b"\\u")
                                && let Some(low) = parse_json_hex4(bytes, i + 2)
                                && (0xDC00..=0xDFFF).contains(&low)
                            {
                                i += 6;
                                let combined = 0x1_0000
                                    + (((u32::from(code) - 0xD800) << 10)
                                        | (u32::from(low) - 0xDC00));
                                out.push(char::from_u32(combined)?);
                            } else {
                                out.push(char::REPLACEMENT_CHARACTER);
                            }
                        } else {
                            out.push(
                                char::from_u32(u32::from(code))
                                    .unwrap_or(char::REPLACEMENT_CHARACTER),
                            );
                        }
                    }
                    _ => return None,
                }
            }
            _ => {
                let ch = src[i..].chars().next()?;
                out.push(ch);
                i += ch.len_utf8();
            }
        }
    }
    None
}

/// Extracts the `"data"` string field from a Chromium `DevTools` Protocol `Page.captureSnapshot`
/// JSON result object (`{"data":"From: <Saved by Blink>\r\n..."}`).
#[must_use]
pub fn extract_cdp_snapshot_data(json_bytes: &[u8]) -> Option<String> {
    let src = std::str::from_utf8(json_bytes).ok()?;
    let bytes = src.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if bytes.get(i).copied() != Some(b'{') {
        return None;
    }
    i += 1;
    loop {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b',') {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] == b'}' {
            return None;
        }
        let (key, next_i) = parse_json_string_at(src, i)?;
        i = next_i;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if bytes.get(i).copied() != Some(b':') {
            return None;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if key == "data" {
            let (val, _) = parse_json_string_at(src, i)?;
            return Some(val);
        }
        // Skip non-"data" JSON value (string, primitive, or nested container).
        match *bytes.get(i)? {
            b'"' => {
                let (_, after_str) = parse_json_string_at(src, i)?;
                i = after_str;
            }
            b'{' | b'[' => {
                let mut depth = 0usize;
                while i < bytes.len() {
                    match bytes[i] {
                        b'"' => {
                            let (_, after_str) = parse_json_string_at(src, i)?;
                            i = after_str;
                            continue;
                        }
                        b'{' | b'[' => depth += 1,
                        b'}' | b']' => {
                            depth = depth.saturating_sub(1);
                            if depth == 0 {
                                i += 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                    i += 1;
                }
            }
            _ => {
                while i < bytes.len() && !matches!(bytes[i], b',' | b'}') {
                    i += 1;
                }
            }
        }
    }
}
