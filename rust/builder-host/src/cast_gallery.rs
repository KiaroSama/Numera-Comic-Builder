//! Offline projection of the exact, verified human cast approval packet.
use crate::cast::MAX_SHEET_BYTES;
use crate::cast_types::{Appearance, Origin, Rendition, Review, Selection, Source, View};
use crate::human_review::gallery_packet;
use crate::storage::{bounded, content, sha};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeSet, fmt::Write as _, io::Write as _, path::Path};

const MAX_GALLERY_BYTES: usize = 128 << 20;

#[derive(Deserialize)]
struct Member {
    cast_id: String,
    identity: String,
    revision: u64,
    sheet_sha256: String,
    states: Vec<Appearance>,
    views: Vec<View>,
    sources: Vec<Source>,
    source_selection: Selection,
    independent_review: Review,
}

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn origin(rendition: &Rendition) -> &'static str {
    match rendition.origin {
        Origin::AuthoritativeInput => "Authoritative source",
        Origin::NativeBt601 => "Native grayscale rendition",
        Origin::HostColorized => "Reconstructed color",
        Origin::HostSketch => "Drawn sketch",
        Origin::SuppliedSketch => "Supplied sketch",
    }
}

fn add_sheet(
    root: &Path,
    pictures: &mut BTreeSet<String>,
    css: &mut String,
    rendition: &Rendition,
) -> Result<()> {
    if pictures.insert(rendition.sha256.clone()) {
        ensure!(
            crate::valid_hash(&rendition.sha256),
            "Invalid gallery rendition digest"
        );
        let bytes = bounded(&content(root, &rendition.path)?, MAX_SHEET_BYTES)?;
        ensure!(
            sha(&bytes) == rendition.sha256,
            "Gallery rendition changed: {}",
            rendition.path
        );
        let encoded_size = bytes.len().div_ceil(3) * 4;
        ensure!(
            css.len()
                .checked_add(encoded_size + 200)
                .is_some_and(|size| size <= MAX_GALLERY_BYTES),
            "Gallery exceeds its size limit; review a smaller cast packet"
        );
        writeln!(
            css,
            ".sheet-{}{{background-image:url(data:image/png;base64,{})}}",
            rendition.sha256,
            STANDARD.encode(bytes)
        )?;
    }
    Ok(())
}

fn panel(
    body: &mut String,
    rendition: &Rendition,
    label: &str,
    rect: [f64; 4],
    dims: (u32, u32),
    full: bool,
) -> Result<()> {
    let [x, y, right, bottom] = crate::story_geometry::corners(rect)?;
    let (w, h) = (right - x, bottom - y);
    let horizontal = if w == 1.0 { 0.0 } else { 100.0 * x / (1.0 - w) };
    let vertical = if h == 1.0 { 0.0 } else { 100.0 * y / (1.0 - h) };
    let caption = escape(&format!("{label} · {}", origin(rendition)));
    let class = if full { "full-sheet" } else { "view-crop" };
    let (width, height) = dims;
    ensure!(width > 0 && height > 0, "Invalid sheet geometry");
    write!(
        body,
        "<figure><div role=\"img\" aria-label=\"{caption}\" class=\"{class} sheet-{}\" style=\"aspect-ratio:{} / {};background-size:{}% {}%;background-position:{horizontal}% {vertical}%\"></div><figcaption>{caption}</figcaption></figure>",
        rendition.sha256,
        f64::from(width) * w,
        f64::from(height) * h,
        100.0 / w,
        100.0 / h
    )?;
    Ok(())
}

fn render(root: &Path, packet: &Value) -> Result<String> {
    let members: Vec<Member> = serde_json::from_value(packet["cast"].clone())?;
    let digest = packet["packet_sha256"]
        .as_str()
        .context("Missing packet digest")?;
    ensure!(crate::valid_hash(digest), "Invalid packet digest");
    let source = packet["source_sha256"]
        .as_str()
        .context("Missing source digest")?;
    let mut css = String::from(
        "body{font:16px Vazirmatn,system-ui,sans-serif;max-width:1100px;margin:auto;padding:1rem;color:#202020;background:#fff}h1,h2,h3{line-height:1.2}code{overflow-wrap:anywhere}.row{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:1rem}figure{margin:0;min-width:0;break-inside:avoid}figcaption{font-size:.9rem;margin:.25rem 0 .75rem}.view-crop,.full-sheet{background-repeat:no-repeat;background-color:#f4f4f4;border:1px solid #aaa}section{break-after:page;border-top:1px solid #aaa;padding-top:1rem}@media(max-width:600px){.row{grid-template-columns:1fr}}@media print{body{padding:0}section{break-after:page}}",
    );
    let mut body = String::new();
    write!(
        body,
        "<h1>Cast review</h1><p>Packet <code>{}</code></p><p>Source <code>{}</code></p><p>Selected range: {}</p><p>Compare the views and full sheets before recording the separate human decision for this packet.</p>",
        escape(digest),
        escape(source),
        escape(&packet["selected_range"].to_string())
    )?;
    let mut pictures = BTreeSet::new();
    for member in members {
        write!(
            body,
            "<section><h2>{} — {}</h2><p>Revision {} · Sheet <code>{}</code></p>",
            escape(&member.cast_id),
            escape(&member.identity),
            member.revision,
            escape(&member.sheet_sha256)
        )?;
        let palette = match member.source_selection.authority {
            crate::cast_types::Authority::Color => "Authoritative color source",
            crate::cast_types::Authority::Monochrome => {
                "Reconstructed palette; review uncertain colors against the source evidence"
            }
        };
        write!(
            body,
            "<p>{palette}. Era: {}. {}</p>",
            escape(&member.source_selection.era),
            escape(&member.source_selection.evidence)
        )?;
        if let Some(reason) = &member.source_selection.achromatic_reason {
            write!(body, "<p>Achromatic design: {}</p>", escape(reason))?;
        }
        for state in member.states {
            write!(
                body,
                "<p><strong>{}</strong> · {} · {} · {}</p>",
                escape(&state.state_id),
                escape(&state.costume),
                escape(&state.lighting),
                escape(&state.continuity)
            )?;
        }
        write!(
            body,
            "<p>Independent reviewer: {}. {}</p>",
            escape(&member.independent_review.reviewer_id),
            escape(&member.independent_review.notes)
        )?;
        body.push_str("<h3>Source evidence</h3><ul>");
        for source in member.sources {
            let rights = serde_json::to_value(source.rights_basis)?;
            write!(
                body,
                "<li>{} · {} · {} · <code>{}</code></li>",
                escape(&source.locator),
                escape(rights.as_str().context("Missing source rights basis")?),
                escape(&source.rights),
                escape(&source.sha256)
            )?;
        }
        body.push_str("</ul>");
        let mut full_sheets = BTreeSet::new();
        for view in &member.views {
            let name = serde_json::to_value(view.view)?;
            let name = escape(name.as_str().context("Invalid cast view")?);
            let variants = view
                .variants
                .as_ref()
                .context("Missing reviewed renditions")?;
            write!(
                body,
                "<h3>{}</h3><div class=\"row\">",
                name.replace('_', " ")
            )?;
            for (label, rendition) in [
                ("Color", &variants.color),
                ("Monochrome", &variants.monochrome),
                ("Sketch", &variants.sketch),
            ] {
                add_sheet(root, &mut pictures, &mut css, rendition)?;
                panel(
                    &mut body,
                    rendition,
                    label,
                    view.rect,
                    (variants.width, variants.height),
                    false,
                )?;
            }
            body.push_str("</div>");
        }
        body.push_str("<h3>Full sheets</h3><div class=\"row\">");
        for view in &member.views {
            let variants = view
                .variants
                .as_ref()
                .context("Missing reviewed renditions")?;
            for (label, rendition) in [
                ("Color", &variants.color),
                ("Monochrome", &variants.monochrome),
                ("Sketch", &variants.sketch),
            ] {
                if full_sheets.insert((label, &rendition.sha256)) {
                    panel(
                        &mut body,
                        rendition,
                        label,
                        [0.0, 0.0, 1.0, 1.0],
                        (variants.width, variants.height),
                        true,
                    )?;
                }
            }
        }
        body.push_str("</div></section>");
        ensure!(
            css.len().saturating_add(body.len()) <= MAX_GALLERY_BYTES - 1024,
            "Gallery exceeds its size limit; review a smaller cast packet"
        );
    }
    Ok(format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; img-src data:; style-src 'unsafe-inline'\"><title>Cast review</title><style>{css}</style></head><body>{body}</body></html>"
    ))
}

/// Export the current review scope or an exact saved approval packet as one offline HTML file.
pub fn cast_review_gallery(project: &Path, scope: &Path, output: &Path) -> Result<Value> {
    let root = project.canonicalize()?;
    let destination = if output.is_absolute() {
        output.to_path_buf()
    } else {
        root.join(output)
    };
    let name = destination
        .file_name()
        .context("Gallery output needs a filename")?;
    ensure!(
        destination
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("html")),
        "Gallery output must be an HTML file"
    );
    let parent = destination
        .parent()
        .context("Missing gallery directory")?
        .canonicalize()?;
    ensure!(
        parent.starts_with(&root),
        "Gallery output must stay inside the project"
    );
    let destination = parent.join(name);
    let packet = gallery_packet(&root, scope)?;
    let html = render(&root, &packet)?;
    ensure!(
        html.len() <= MAX_GALLERY_BYTES,
        "Gallery exceeds its size limit"
    );
    ensure!(
        gallery_packet(&root, scope)? == packet,
        "Review packet changed while creating the gallery"
    );
    if destination.try_exists()? {
        let metadata = std::fs::symlink_metadata(&destination)?;
        ensure!(
            metadata.is_file()
                && !metadata.file_type().is_symlink()
                && destination.canonicalize()?.starts_with(&root)
                && bounded(&destination, MAX_GALLERY_BYTES)? == html.as_bytes(),
            "Gallery output already exists with different content"
        );
    } else {
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        file.write_all(html.as_bytes())?;
        file.as_file().sync_all()?;
        file.persist_noclobber(&destination)?;
    }
    Ok(
        json!({"schema_version":1,"packet_sha256":packet["packet_sha256"],"output":destination,"cast_count":packet["cast_ids"].as_array().map(Vec::len)}),
    )
}
