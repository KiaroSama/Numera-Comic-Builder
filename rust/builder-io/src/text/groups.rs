//! RTF destinations share the text reader's escape and byte-count rules.
use crate::media;
use anyhow::{Context, Result, bail, ensure};
use std::{borrow::Cow, ops::Range};

pub(super) const MAX_DEPTH: usize = 256;

pub(super) enum Control<'a> {
    Word(&'a str, Option<i32>),
    Symbol(u8),
    Hex(u8),
    Binary(&'a [u8]),
}

/// Enter with the cursor on the backslash. Consume a binary block as one control.
pub(super) fn control<'a>(bytes: &'a [u8], cursor: &mut usize) -> Result<Control<'a>> {
    let start = *cursor + 1;
    let first = *bytes.get(start).context("Truncated RTF escape")?;
    let mut i = start + 1;
    if matches!(first, b'\r' | b'\n') {
        // RTF 1.9.1 treats an escaped physical newline as a paragraph.
        // Consume a Windows line ending as one token, including in fallbacks.
        if first == b'\r' && bytes.get(i) == Some(&b'\n') {
            i += 1;
        }
        *cursor = i;
        return Ok(Control::Word("par", None));
    }
    if first == b'\'' {
        let hex = bytes.get(i..i + 2).context("Truncated RTF hex escape")?;
        *cursor = i + 2;
        return Ok(Control::Hex(u8::from_str_radix(
            std::str::from_utf8(hex)?,
            16,
        )?));
    }
    if !first.is_ascii_alphabetic() {
        *cursor = i;
        return Ok(Control::Symbol(first));
    }
    while bytes.get(i).is_some_and(u8::is_ascii_alphabetic) {
        i += 1;
    }
    let word = std::str::from_utf8(&bytes[start..i])?;
    let number = i;
    if bytes.get(i) == Some(&b'-') && bytes.get(i + 1).is_some_and(u8::is_ascii_digit) {
        i += 1;
    }
    while bytes.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
    }
    let arg = if i == number {
        None
    } else {
        Some(std::str::from_utf8(&bytes[number..i])?.parse::<i32>()?)
    };
    if bytes.get(i) == Some(&b' ') {
        i += 1;
    }
    if word == "bin" {
        let size = usize::try_from(arg.context("RTF bin requires a length")?)?;
        ensure!(size <= bytes.len() - i, "Truncated RTF binary");
        *cursor = i + size;
        return Ok(Control::Binary(&bytes[i..*cursor]));
    }
    *cursor = i;
    Ok(Control::Word(word, arg))
}

pub(super) struct Group<'a> {
    pub start: usize,
    pub end: usize,
    pub image: Option<Cow<'a, [u8]>>,
}

// Stop at this group's closing brace. Subgroups describe the picture, and
// never contribute hex digits. Even skipped groups must honor binary lengths.
fn group(bytes: &[u8], start: usize, depth: usize, collect: bool) -> Result<Group<'_>> {
    ensure!(depth <= MAX_DEPTH, "RTF nesting limit exceeded");
    let mut nested = 0;
    let mut i = start;
    let mut hex = Vec::new();
    let mut high: Option<u8> = None;
    let mut binary: Option<&[u8]> = None;
    let mut valid = collect;
    while let Some(&b) = bytes.get(i) {
        match b {
            b'{' => {
                nested += 1;
                ensure!(depth + nested <= MAX_DEPTH, "RTF nesting limit exceeded");
            }
            b'}' if nested == 0 => {
                let data: Cow<'_, [u8]> = binary.map_or_else(|| Cow::Owned(hex), Cow::Borrowed);
                let image = (valid
                    && high.is_none()
                    && (data.starts_with(b"\x89PNG") || data.starts_with(b"\xff\xd8\xff")))
                .then_some(data);
                return Ok(Group {
                    start,
                    end: i,
                    image,
                });
            }
            b'}' => nested -= 1,
            b'\\' => {
                let token = control(bytes, &mut i)?;
                if nested == 0 && valid {
                    match token {
                        Control::Word(..) => {}
                        Control::Binary(data)
                            if binary.is_none() && hex.is_empty() && high.is_none() =>
                        {
                            binary = Some(data)
                        }
                        _ => valid = false,
                    }
                }
                continue;
            }
            _ if nested == 0 && valid && !b.is_ascii_whitespace() => {
                if let Some(v) = (b as char).to_digit(16)
                    && binary.is_none()
                {
                    if let Some(first) = high.take() {
                        hex.push(first * 16 + v as u8);
                    } else {
                        high = Some(v as u8);
                    }
                } else {
                    valid = false;
                }
            }
            _ => {}
        }
        i += 1;
    }
    bail!("Unterminated RTF group")
}

fn whitespace(bytes: &[u8], mut pos: usize) -> usize {
    while bytes.get(pos).is_some_and(u8::is_ascii_whitespace) {
        pos += 1;
    }
    pos
}

fn destination(bytes: &[u8], pos: usize, starred: bool, name: &str) -> Result<Option<usize>> {
    let mut i = whitespace(bytes, pos);
    if bytes.get(i) != Some(&b'{') {
        return Ok(None);
    }
    i = whitespace(bytes, i + 1);
    if starred {
        if !bytes[i..].starts_with(br"\*") {
            return Ok(None);
        }
        i = whitespace(bytes, i + 2);
    }
    if bytes.get(i) == Some(&b'\\')
        && let Control::Word(word, None) = control(bytes, &mut i)?
        && word == name
    {
        return Ok(Some(i));
    }
    Ok(None)
}

/// Select only a genuine paired Unicode destination. Leave the ANSI branch
/// readable if the second destination is absent or unrecognized.
pub(super) fn unicode_alternative(bytes: &[u8], pos: usize, depth: usize) -> Result<Option<usize>> {
    let first = whitespace(bytes, pos);
    if bytes.get(first) != Some(&b'{') {
        return Ok(None);
    }
    let ansi = group(bytes, first + 1, depth + 1, false)?;
    destination(bytes, ansi.end + 1, true, "ud")
}

fn wrapped(bytes: &[u8], pos: usize, depth: usize, collect: bool) -> Result<(Group<'_>, usize)> {
    if let Some(body) = destination(bytes, pos, false, "pict")? {
        let picture = group(bytes, body, depth + 1, collect)?;
        let end = group(bytes, picture.end + 1, depth, false)?.end;
        return Ok((picture, end));
    }
    let wrapper = group(bytes, pos, depth, false)?;
    let end = wrapper.end;
    Ok((wrapper, end))
}

pub(super) struct Picture<'a> {
    pub body: Group<'a>,
    pub end: usize,
    // A separator belongs to the narration, outside the two picture groups.
    pub separator: Range<usize>,
}

pub(super) fn picture(
    bytes: &[u8],
    pos: usize,
    depth: usize,
    shape: bool,
    collect: bool,
) -> Result<Picture<'_>> {
    let (mut body, end) = if shape {
        wrapped(bytes, pos, depth, collect)?
    } else {
        let body = group(bytes, pos, depth, collect)?;
        let end = body.end;
        (body, end)
    };
    // A valid PNG or JPEG header alone cannot establish that the picture
    // is readable. Do not let a corrupt primary hide its compatibility copy.
    body.image = body.image.filter(|data| media::readable_raster(data));
    let mut picture = Picture {
        body,
        end,
        separator: end + 1..end + 1,
    };
    if shape && let Some(other) = destination(bytes, end + 1, false, "nonshppict")? {
        // Word emits one fallback for readers that cannot render the first image.
        let need_copy = collect && picture.body.image.is_none();
        let (fallback, last) = wrapped(bytes, other, depth, need_copy)?;
        if fallback
            .image
            .as_deref()
            .is_some_and(media::readable_raster)
        {
            picture.body = fallback;
        }
        picture.end = last;
        picture.separator = end + 1..whitespace(bytes, end + 1);
    }
    Ok(picture)
}
