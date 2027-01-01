const LIMIT: usize = 4096;

fn space(byte: &u8) -> bool {
    matches!(byte, b' ' | b'\t')
}

fn word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')
}

fn value_end(bytes: &[u8], start: usize, whole_line: bool) -> usize {
    let Some(quote @ (b'"' | b'\'' | b'`')) = bytes.get(start).copied() else {
        let value = &bytes[start..];
        let end = value.iter().position(|byte| {
            matches!(byte, b'\n' | b'\r' | b'"' | b'\'' | b'`' | b'}' | b']')
                || (!whole_line && (space(byte) || matches!(byte, b',' | b'&' | b';')))
        });
        return start + end.unwrap_or(value.len());
    };
    let mut index = start + 1;
    while let Some(&byte) = bytes.get(index) {
        index += 1;
        if byte == quote {
            break;
        }
        if byte == b'\\' && index < bytes.len() {
            index += 1;
        }
    }
    index
}

fn value_start(bytes: &[u8], key_end: usize, flag: bool) -> Option<usize> {
    let quote = matches!(bytes.get(key_end), Some(b'\'' | b'"' | b'`'));
    let key_end = key_end + usize::from(quote);
    let separator = bytes[key_end..]
        .iter()
        .position(|byte| !space(byte))
        .map(|offset| key_end + offset)?;
    if matches!(bytes[separator], b'=' | b':') {
        let after = separator + 1;
        bytes[after..]
            .iter()
            .position(|byte| !space(byte))
            .map(|offset| after + offset)
    } else if flag && separator > key_end {
        Some(separator)
    } else {
        None
    }
}

fn sensitive_key(key: &str) -> bool {
    matches!(
        key,
        "authorization"
            | "proxy-authorization"
            | "cookie"
            | "set-cookie"
            | "token"
            | "access_token"
            | "access-token"
            | "refresh_token"
            | "refresh-token"
            | "api_key"
            | "api-key"
            | "x-api-key"
            | "x-auth-token"
            | "password"
            | "secret"
            | "client_secret"
            | "client-secret"
            | "signature"
            | "x-amz-signature"
            | "x-goog-signature"
    )
}

/// Hide sensitive values in diagnostic output.
pub fn sanitize_diagnostic(message: &str) -> String {
    let lower = message.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut safe = String::with_capacity(message.len().min(LIMIT));
    let (mut index, mut kept) = (0, 0);
    while index < bytes.len() {
        let tail = &bytes[index..];
        let range = if tail.starts_with(b"https://") || tail.starts_with(b"http://") {
            let end = tail
                .iter()
                .position(|byte| {
                    byte.is_ascii_whitespace() || matches!(byte, b'"' | b'\'' | b'`' | b'>' | b'}')
                })
                .unwrap_or(tail.len());
            Some((index, index + end, "[redacted URL]"))
        } else if tail.starts_with(b"bearer") && tail.get(6).is_some_and(space) {
            let start = index + 6;
            bytes[start..]
                .iter()
                .position(|byte| !space(byte))
                .map(|offset| {
                    let start = start + offset;
                    (start, value_end(bytes, start, false), "[redacted]")
                })
        } else if let Some(marker) = [
            "invalid type: string ",
            "unknown variant ",
            "unknown field ",
        ]
        .into_iter()
        .find(|marker| tail.starts_with(marker.as_bytes()))
        {
            let start = index + marker.len();
            Some((start, value_end(bytes, start, false), "[redacted]"))
        } else if word(bytes[index]) && (index == 0 || !word(bytes[index - 1])) {
            let key_len = tail
                .iter()
                .position(|&byte| !word(byte))
                .unwrap_or(tail.len());
            let key = &lower[index..index + key_len];
            let bare = key.trim_start_matches('-');
            if sensitive_key(bare) {
                value_start(bytes, index + key_len, key.starts_with("--")).map(|start| {
                    let header = matches!(
                        bare,
                        "authorization" | "proxy-authorization" | "cookie" | "set-cookie"
                    );
                    (start, value_end(bytes, start, header), "[redacted]")
                })
            } else {
                None
            }
        } else {
            None
        };
        if let Some((start, end, replacement)) = range.filter(|(start, end, _)| end > start) {
            safe.push_str(&message[kept..start]);
            safe.push_str(replacement);
            kept = end;
            index = end;
        } else {
            index += 1;
        }
    }
    safe.push_str(&message[kept..]);
    if safe.len() > LIMIT {
        safe.truncate(safe.floor_char_boundary(LIMIT));
        safe.push_str(" [truncated]");
    }
    safe
}
