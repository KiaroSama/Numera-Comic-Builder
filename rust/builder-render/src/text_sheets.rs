use crate::{FontFace, PageInput};
use anyhow::{Context, Result};
use serde_json::Value;
use std::io::Write;

pub(crate) const SHEET_V2_MARKER: &str = "<!-- numera text map v2 -->\n";

fn literal(md: &mut impl Write, text: &str) -> Result<()> {
    let longest_tilde_run = text.split(|c| c != '~').map(str::len).max().unwrap_or(0);
    let fence = "~".repeat(3.max(longest_tilde_run + 1));
    writeln!(md, "{fence}\n{text}\n{fence}\n")?;
    Ok(())
}

pub(crate) fn write_text_sheets(
    mut csv: impl Write,
    mut md: impl Write,
    page: &PageInput,
    map: &Value,
    modern: bool,
) -> Result<()> {
    let styled = page.regions.iter().any(|r| r.font_face.is_some());
    let columns = if styled {
        ",font_family,font_weight,font_style,font_size_px,font_sha256"
    } else {
        ""
    };
    writeln!(
        csv,
        "order,region_id,panel_id,kind,speaker,text,x,y,width,height{columns}"
    )?;
    if modern {
        write!(md, "{SHEET_V2_MARKER}")?;
    }
    writeln!(
        md,
        "# {}\n\nCanvas {} × {} pixels. Coordinates start at the top left.\n",
        page.id, map["width"], map["height"]
    )?;
    let quote = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
    for (i, r) in page.regions.iter().enumerate() {
        let panel = r.panel_id.as_deref().unwrap_or("");
        let speaker = r.speaker.as_deref().unwrap_or("");
        write!(
            csv,
            "{},{},{},{},{},{},{},{},{},{}",
            i + 1,
            quote(&r.id),
            quote(panel),
            quote(&r.kind),
            quote(speaker),
            quote(&r.text),
            r.x,
            r.y,
            r.w,
            r.h
        )?;
        if styled {
            let face = FontFace::for_region(r);
            let mapped = &map["regions"][i];
            let digest = mapped["font_sha256"]
                .as_str()
                .context("Missing rendered font digest")?;
            writeln!(
                csv,
                ",{},{},{},{},{}",
                face.family(),
                face.weight(),
                face.style(),
                mapped["font_size_px"],
                digest
            )?;
        } else {
            writeln!(csv)?;
        }
        if modern {
            writeln!(
                md,
                "## {} · {}\n\nx {} y {} width {} height {}\n",
                i + 1,
                r.id,
                r.x,
                r.y,
                r.w,
                r.h
            )?;
            for (label, value) in [
                ("Kind", r.kind.as_str()),
                ("Speaker", speaker),
                ("Panel", panel),
                ("Text", r.text.as_str()),
            ] {
                writeln!(md, "{label}\n")?;
                literal(&mut md, value)?;
            }
            writeln!(md, "Effective transform (pixel units)\n")?;
            literal(
                &mut md,
                &serde_json::to_string(&map["regions"][i]["transform"])?,
            )?;
        } else {
            writeln!(
                md,
                "## {} · {}\n\n{} {} · panel {} · x {} y {} width {} height {}\n\n{}\n",
                i + 1,
                r.id,
                r.kind,
                speaker,
                panel,
                r.x,
                r.y,
                r.w,
                r.h,
                r.text
            )?;
        }
        if styled {
            let face = FontFace::for_region(r);
            let mapped = &map["regions"][i];
            writeln!(
                md,
                "{} · weight {} · {} · {} px · SHA-256 `{}`\n",
                face.family(),
                face.weight(),
                face.style(),
                mapped["font_size_px"],
                mapped["font_sha256"]
                    .as_str()
                    .context("Missing rendered font digest")?
            )?;
        }
    }
    Ok(())
}
