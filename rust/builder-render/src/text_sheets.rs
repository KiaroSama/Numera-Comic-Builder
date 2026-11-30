use crate::{FontFace, PageInput};
use anyhow::{Context, Result};
use serde_json::Value;
use std::{fs::File, io::Write, path::Path};

pub(crate) fn write_text_sheets(dir: &Path, page: &PageInput, map: &Value) -> Result<()> {
    let mut csv = File::create(dir.join("text-map.csv"))?;
    let mut md = File::create(dir.join("text-map.md"))?;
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
