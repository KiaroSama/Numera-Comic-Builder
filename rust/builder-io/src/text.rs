use super::*;

pub(super) fn unicode(bytes: &[u8]) -> Result<(String, &'static str)> {
    if bytes.starts_with(&[255, 254]) || bytes.starts_with(&[254, 255]) {
        let (pairs, remainder) = bytes[2..].as_chunks::<2>();
        ensure!(remainder.is_empty(), "Truncated UTF-16 input");
        let little = bytes[0] == 255;
        let units = pairs
            .iter()
            .map(|b| {
                if little {
                    u16::from_le_bytes(*b)
                } else {
                    u16::from_be_bytes(*b)
                }
            })
            .collect::<Vec<_>>();
        Ok((
            String::from_utf16(&units)?,
            if little { "UTF-16LE" } else { "UTF-16BE" },
        ))
    } else {
        Ok((
            std::str::from_utf8(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))?.to_owned(),
            "UTF-8",
        ))
    }
}
pub(super) fn plain(bytes: &[u8], sel: Selection, ext: &str) -> Result<(usize, Vec<SourcePage>)> {
    let (text, encoding) = unicode(bytes)?;
    let total = text.split('\x0c').count();
    sel.check(total)?;
    let mut offset = if encoding.starts_with("UTF-16") {
        2
    } else {
        usize::from(bytes.starts_with(&[239, 187, 191])) * 3
    };
    let len = |s: &str| {
        if encoding.starts_with("UTF-16") {
            s.encode_utf16().count() * 2
        } else {
            s.len()
        }
    };
    let mut pages = vec![];
    for (i, section) in text.split('\x0c').enumerate() {
        let mut p = SourcePage::new(i + 1, format!("{}:segment:{}", ext, i + 1));
        for line in section.split_inclusive('\n') {
            let clean = line.trim_end_matches(['\r', '\n']);
            if sel.contains(i + 1) {
                let kind =
                    if matches!(ext, "md" | "markdown") && clean.trim_start().starts_with('#') {
                        "heading"
                    } else {
                        "line"
                    };
                span(
                    &mut p,
                    clean,
                    kind,
                    "decoded_text",
                    json!({"byte_start":offset,"byte_end":offset+len(clean),"encoding":encoding}),
                );
            }
            offset += len(line);
        }
        if sel.contains(i + 1) {
            if p.spans.is_empty() {
                review(&mut p, "Blank text segment", json!({"segment":i+1}));
            }
            pages.push(p);
        }
        offset += len("\x0c");
    }
    Ok((total, pages))
}

#[derive(Clone)]
struct State {
    skip: bool,
    star: bool,
    unicode_fallback: usize,
    codepage: &'static encoding_rs::Encoding,
}
pub(super) fn rtf(bytes: &[u8], out: &Path, sel: Selection) -> Result<(usize, Vec<SourcePage>)> {
    ensure!(bytes.starts_with(b"{\\rtf"), "Invalid RTF header");
    let mut state = State {
        skip: false,
        star: false,
        unicode_fallback: 1,
        codepage: encoding_rs::WINDOWS_1252,
    };
    let mut stack = Vec::new();
    let mut i = 0;
    let mut total = 1;
    let mut page = SourcePage::new(1, "rtf:page:1");
    let mut pages = vec![];
    let mut para = String::new();
    let mut paragraphs = document_order::Paragraphs::default();
    let mut start = 0;
    let mut skip_chars = 0;
    let mut utf16 = vec![];
    let flush_units = |buf: &mut Vec<u16>, para: &mut String| -> Result<()> {
        if !buf.is_empty() {
            para.push_str(&String::from_utf16(buf)?);
            buf.clear()
        }
        Ok(())
    };
    while i < bytes.len() {
        match bytes[i] {
            b'{' => {
                ensure!(stack.len() < 256, "RTF nesting limit exceeded");
                // An unescaped group delimiter ends a Unicode fallback, even if short.
                skip_chars = 0;
                stack.push(state.clone());
                i += 1;
            }
            b'}' => {
                skip_chars = 0;
                state = stack.pop().context("Unbalanced RTF group")?;
                i += 1;
            }
            b'\r' | b'\n' => {
                i += 1;
            }
            b'\\' => {
                i += 1;
                let c = *bytes.get(i).context("Truncated RTF escape")?;
                i += 1;
                if !c.is_ascii_alphabetic() {
                    match c {
                        b'*' if skip_chars == 0 => state.star = true,
                        b'\'' => {
                            let hex = bytes.get(i..i + 2).context("Truncated RTF hex escape")?;
                            let byte = u8::from_str_radix(std::str::from_utf8(hex)?, 16)?;
                            i += 2;
                            if skip_chars > 0 {
                                skip_chars -= 1
                            } else if !state.skip {
                                flush_units(&mut utf16, &mut para)?;
                                let arr = [byte];
                                let (v, _, err) = state.codepage.decode(&arr);
                                ensure!(!err, "Invalid RTF byte for its codepage");
                                para.push_str(&v);
                            }
                        }
                        _ => {
                            if skip_chars > 0 {
                                skip_chars -= 1
                            } else if !state.skip {
                                flush_units(&mut utf16, &mut para)?;
                                match c {
                                    b'{' | b'}' | b'\\' => para.push(c as char),
                                    b'~' => para.push('\u{00a0}'),
                                    b'_' => para.push('\u{2011}'),
                                    b'-' => para.push('\u{00ad}'),
                                    _ => {}
                                }
                            }
                        }
                    }
                    continue;
                }
                let idx = i - 1;
                while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                    i += 1
                }
                let word = std::str::from_utf8(&bytes[idx..i])?;
                let num_start = i;
                if bytes.get(i) == Some(&b'-') {
                    i += 1
                }
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1
                }
                let num = if i == num_start {
                    None
                } else {
                    Some(std::str::from_utf8(&bytes[num_start..i])?.parse::<i32>()?)
                };
                if bytes.get(i) == Some(&b' ') {
                    i += 1
                }
                if word == "bin" {
                    let size = usize::try_from(num.context("RTF bin requires a length")?)?;
                    ensure!(size <= bytes.len() - i, "Truncated RTF binary");
                    i += size;
                    if skip_chars > 0 {
                        skip_chars -= 1;
                    } else if !state.skip {
                        page.warnings.push("Unsupported binary RTF object".into());
                    }
                    continue;
                }
                // A control word and its delimiter count as one fallback character.
                if skip_chars > 0 {
                    skip_chars -= 1;
                    continue;
                }
                if state.star
                    || matches!(
                        word,
                        "fonttbl"
                            | "colortbl"
                            | "stylesheet"
                            | "info"
                            | "object"
                            | "header"
                            | "headerl"
                            | "headerr"
                            | "headerf"
                            | "footer"
                            | "footerl"
                            | "footerr"
                            | "footerf"
                            | "annotation"
                            | "atnauthor"
                            | "atnid"
                            | "atndate"
                            | "fldinst"
                            | "filetbl"
                            | "datastore"
                            | "listtable"
                            | "listoverridetable"
                    )
                {
                    state.skip = true;
                    state.star = false;
                    continue;
                }
                if state.skip {
                    continue;
                }
                match word {
                    "u" => {
                        let unit = num.context("Missing RTF Unicode value")?;
                        ensure!(
                            (-32768..=65535).contains(&unit),
                            "Invalid RTF Unicode value"
                        );
                        utf16.push(unit as u16);
                        skip_chars = state.unicode_fallback;
                    }
                    "uc" => {
                        let n = usize::try_from(num.context("Missing RTF fallback count")?)?;
                        ensure!(n <= 16, "Unsupported Unicode fallback count");
                        state.unicode_fallback = n;
                    }
                    "ansicpg" => {
                        let k = num.context("Missing RTF codepage")?;
                        let label = format!("windows-{k}");
                        state.codepage = encoding_rs::Encoding::for_label(label.as_bytes())
                            .context("Unsupported RTF codepage")?;
                        ensure!(
                            state.codepage.is_single_byte(),
                            "Unsupported multibyte RTF codepage"
                        );
                    }
                    "par" | "page" => {
                        flush_units(&mut utf16, &mut para)?;
                        paragraphs.text(
                            &mut page,
                            &para,
                            "paragraph",
                            "rtf",
                            json!({"byte_range":[start,i]}),
                        );
                        para.clear();
                        paragraphs.finish();
                        start = i;
                        if word == "page" {
                            if sel.contains(total) {
                                pages.push(page)
                            }
                            total += 1;
                            ensure!(total <= MAX_PAGES, "Too many RTF pages");
                            page = SourcePage::new(total, format!("rtf:page:{total}"));
                            paragraphs = document_order::Paragraphs::default();
                        }
                    }
                    "pict" => {
                        flush_units(&mut utf16, &mut para)?;
                        paragraphs.text(
                            &mut page,
                            &para,
                            "paragraph",
                            "rtf",
                            json!({"byte_range":[start,idx-1]}),
                        );
                        para.clear();
                        let end = bytes[i..]
                            .iter()
                            .position(|b| *b == b'}')
                            .map(|p| p + i)
                            .context("Unterminated RTF picture")?;
                        let body = &bytes[i..end];
                        let mut j = 0;
                        let mut data = Vec::new();
                        let mut high = None;
                        let mut valid = true;
                        while j < body.len() {
                            let c = body[j];
                            if c == b'\\' {
                                j += 1;
                                while j < body.len() && body[j].is_ascii_alphabetic() {
                                    j += 1
                                }
                                if body.get(j) == Some(&b'-') {
                                    j += 1
                                }
                                while j < body.len() && body[j].is_ascii_digit() {
                                    j += 1
                                }
                                continue;
                            }
                            if !c.is_ascii_whitespace() {
                                if let Some(v) = (c as char).to_digit(16) {
                                    if let Some(first) = high.take() {
                                        data.push(first * 16 + v as u8)
                                    } else {
                                        high = Some(v as u8)
                                    }
                                } else {
                                    valid = false;
                                    break;
                                }
                            }
                            j += 1;
                        }
                        if valid
                            && high.is_none()
                            && (data.starts_with(&[137, 80, 78, 71])
                                || data.starts_with(&[255, 216, 255]))
                        {
                            documents::inline_image(
                                &mut page,
                                out,
                                &data,
                                json!({"byte_range":[i,end]}),
                            )?
                        } else {
                            document_order::review_image(
                                &mut page,
                                "Unsupported RTF picture encoding; consult retained original",
                                json!({"byte_range":[i,end]}),
                            );
                        }
                        start = end + 1;
                        i = end;
                    }
                    "line" | "tab" | "emdash" | "endash" | "bullet" | "lquote" | "rquote"
                    | "ldblquote" | "rdblquote" => {
                        flush_units(&mut utf16, &mut para)?;
                        para.push(match word {
                            "line" => '\n',
                            "tab" => '\t',
                            "emdash" => '—',
                            "endash" => '–',
                            "bullet" => '•',
                            "lquote" => '‘',
                            "rquote" => '’',
                            "ldblquote" => '“',
                            _ => '”',
                        });
                    }
                    _ => {}
                }
            }
            b => {
                i += 1;
                if state.skip {
                    continue;
                }
                if skip_chars > 0 {
                    skip_chars -= 1;
                    continue;
                }
                flush_units(&mut utf16, &mut para)?;
                let arr = [b];
                let (v, _, errors) = state.codepage.decode(&arr);
                ensure!(!errors, "Invalid byte in RTF text");
                para.push_str(&v);
            }
        }
    }
    ensure!(stack.is_empty(), "Unterminated RTF group");
    flush_units(&mut utf16, &mut para)?;
    sel.check(total)?;
    paragraphs.text(
        &mut page,
        &para,
        "paragraph",
        "rtf",
        json!({"byte_range":[start,i]}),
    );
    if sel.contains(total) {
        pages.push(page);
    }
    for p in &mut pages {
        let number = p.number;
        documents::review_document_images(
            p,
            "RTF page has no supported text or illustration",
            json!({"page":number}),
        );
    }
    Ok((total, pages))
}
