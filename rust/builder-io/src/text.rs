mod groups;
use super::*;
use groups::{Control, MAX_DEPTH};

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
        for line in section.split_inclusive(['\r', '\n']) {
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
    hidden: bool,
    deleted: bool,
    moved_from: bool,
    unicode_fallback: usize,
    codepage: &'static encoding_rs::Encoding,
}

impl State {
    // Unlike a skipped destination, an invisible run can contain an explicit
    // reset. Keep parsing its formatting and group boundaries.
    fn visible(&self) -> bool {
        !(self.skip || self.hidden || self.deleted || self.moved_from)
    }
}

fn special_character(word: &str) -> Option<char> {
    Some(match word {
        "line" | "column" => '\n',
        "tab" => '\t',
        "emdash" => '—',
        "endash" => '–',
        "bullet" => '•',
        "lquote" => '‘',
        "rquote" => '’',
        "ldblquote" => '“',
        "rdblquote" => '”',
        "emspace" => '\u{2003}',
        "enspace" => '\u{2002}',
        "qmspace" => '\u{2005}',
        "ltrmark" => '\u{200e}',
        "rtlmark" => '\u{200f}',
        "zwj" => '\u{200d}',
        "zwnj" => '\u{200c}',
        "zwbo" => '\u{200b}',
        "zwnbo" => '\u{2060}',
        _ => return None,
    })
}

pub(super) fn rtf(bytes: &[u8], out: &Path, sel: Selection) -> Result<(usize, Vec<SourcePage>)> {
    ensure!(bytes.starts_with(b"{\\rtf"), "Invalid RTF header");
    let mut state = State {
        skip: false,
        star: false,
        hidden: false,
        deleted: false,
        moved_from: false,
        unicode_fallback: 1,
        codepage: encoding_rs::WINDOWS_1252,
    };
    let mut stack = Vec::new();
    let mut i = 0;
    let mut total = 1;
    let mut page = SourcePage::new(1, "rtf:page:1");
    let mut first_hidden_break = None;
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
                ensure!(stack.len() < MAX_DEPTH, "RTF nesting limit exceeded");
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
                let control_start = i;
                let (word, num) = match groups::control(bytes, &mut i)? {
                    // A whole control, including binary data, counts as one fallback.
                    _ if skip_chars > 0 => {
                        skip_chars -= 1;
                        continue;
                    }
                    _ if state.skip => continue,
                    Control::Binary(_) | Control::Hex(_) if !state.visible() => continue,
                    Control::Word(word, num) => (word, num),
                    Control::Binary(_) => {
                        page.warnings.push("Unsupported binary RTF object".into());
                        continue;
                    }
                    Control::Hex(byte) => {
                        flush_units(&mut utf16, &mut para)?;
                        let arr = [byte];
                        let (v, _, err) = state.codepage.decode(&arr);
                        ensure!(!err, "Invalid RTF byte for its codepage");
                        para.push_str(&v);
                        continue;
                    }
                    Control::Symbol(c) => {
                        if c == b'*' {
                            state.star = true;
                        } else if state.visible() {
                            flush_units(&mut utf16, &mut para)?;
                            match c {
                                b'{' | b'}' | b'\\' => para.push(c as char),
                                b'~' => para.push('\u{00a0}'),
                                b'_' => para.push('\u{2011}'),
                                b'-' => para.push('\u{00ad}'),
                                _ => {}
                            }
                        }
                        continue;
                    }
                };
                if word == "shppict" {
                    state.star = false;
                }
                if state.star
                    || (!state.visible() && matches!(word, "pict" | "shppict" | "nonshppict"))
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
                match word {
                    "v" => state.hidden = num != Some(0),
                    "plain" => state.hidden = false,
                    "deleted" => state.deleted = num != Some(0),
                    "mvf" => state.moved_from = num != Some(0),
                    "upr" => {
                        if let Some(body) = groups::unicode_alternative(bytes, i, stack.len())? {
                            // The matching close still passes through the normal reader.
                            stack.push(state.clone());
                            i = body;
                        }
                    }
                    "u" => {
                        skip_chars = state.unicode_fallback;
                        if !state.visible() {
                            continue;
                        }
                        let unit = num.context("Missing RTF Unicode value")?;
                        ensure!(
                            (-32768..=65535).contains(&unit),
                            "Invalid RTF Unicode value"
                        );
                        utf16.push(unit as u16);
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
                    _ if !state.visible() => {
                        if word == "page" {
                            first_hidden_break.get_or_insert((total, control_start));
                        }
                        continue;
                    }
                    "par" | "page" | "sect" | "cell" | "nestcell" | "row" | "nestrow" => {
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
                    "pict" | "shppict" => {
                        let selected = sel.contains(total);
                        let picture =
                            groups::picture(bytes, i, stack.len(), word == "shppict", selected)?;
                        flush_units(&mut utf16, &mut para)?;
                        paragraphs.text(
                            &mut page,
                            &para,
                            "paragraph",
                            "rtf",
                            json!({"byte_range":[start,control_start]}),
                        );
                        para.clear();
                        if selected {
                            let locator =
                                json!({"byte_range":[picture.body.start,picture.body.end]});
                            if let Some(data) = picture.body.image {
                                documents::inline_image(&mut page, out, &data, locator)?;
                            } else {
                                document_order::review_image(
                                    &mut page,
                                    "Unsupported RTF picture encoding; consult retained original",
                                    locator,
                                );
                            }
                        }
                        start = picture.end + 1;
                        for offset in picture.separator {
                            if !matches!(bytes[offset], b'\r' | b'\n') {
                                start = start.min(offset);
                                para.push(char::from(bytes[offset]));
                            }
                        }
                        i = picture.end;
                    }
                    _ => {
                        if let Some(c) = special_character(word) {
                            flush_units(&mut utf16, &mut para)?;
                            para.push(c);
                        }
                    }
                }
            }
            b => {
                i += 1;
                if skip_chars > 0 {
                    skip_chars -= 1;
                    continue;
                }
                if !state.visible() {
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
        let mut locator = json!({"page":number});
        // An empty page has no text ranges or image offsets to distinguish it
        // from another empty page. Retire legacy page-only decisions starting
        // where an invisible break changed the old reader's page boundaries.
        if let Some((affected, offset)) = first_hidden_break
            && number >= affected
        {
            locator["first_hidden_break_at"] = json!(offset);
        }
        documents::review_document_images(
            p,
            "RTF page has no supported text or illustration",
            locator,
        );
        documents::bind_review_evidence(p)?;
    }
    Ok((total, pages))
}
