use crate::{
    archive::Packet,
    model::{self, Bounds},
};
use anyhow::{Context, Result, ensure};
use builder_render::raster::{self, PixelHashVersion, Raster};
use builder_render::text_map::{protected_spans, validate_cuts};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    io::{BufReader, Seek},
    path::Path,
};

// A logical source page can produce several independently decodable reader slices.
const MAX_SLICE_HEIGHT: u32 = 2048;

fn blank_row(page: &Raster, y: u32) -> bool {
    let width = page.info.width as usize;
    let channels = page.channels();
    let step = page.bytes_per_sample();
    let stride = channels * step;
    let offset = y as usize * width * stride;
    let max = page.max_sample();
    let colors = channels - usize::from(page.has_alpha());
    (0..width).all(|x| {
        let px = offset + x * stride;
        (page.has_alpha() && page.sample(px + colors * step) == 0)
            || (0..colors).all(|c| page.sample(px + c * step) == max)
    })
}
fn cuts(
    page: &Raster,
    protected: &[(u32, u32)],
    approved: &BTreeSet<u32>,
    limit: u32,
) -> Result<Vec<(u32, u32)>> {
    let height = page.info.height;
    ensure!(limit > 0, "Invalid maximum slice size");
    let mut top = 0;
    let mut out = Vec::new();
    while top < height {
        let last = (height - top).min(limit) + top;
        let bottom = if last == height {
            height
        } else {
            (top+1..=last).rev().find(|&y|!protected.iter().any(|&(a,b)|a<y && y<b)
                && (approved.contains(&y) || (blank_row(page,y-1) && blank_row(page,y))))
                .with_context(||format!("No safe horizontal cut between rows {top} and {last}; provide a reviewed page boundary or replan"))?
        };
        out.push((top, bottom));
        top = bottom;
    }
    Ok(out)
}
fn shift(v: &mut Value, field: &str, dy: u32) -> Result<()> {
    let n = &mut v[field];
    if let Some(i) = n.as_i64() {
        *n = json!(i - i64::from(dy));
    } else {
        let y = n
            .as_f64()
            .with_context(|| format!("Expected numeric {field}"))?;
        *n = json!(y - f64::from(dy));
    }
    Ok(())
}
fn region_in_slice(region: &Value, top: u32, bottom: u32) -> Result<Option<Value>> {
    let bounds: Bounds = serde_json::from_value(region["bounds_px"].clone())?;
    if bounds.y < top || bounds.y >= bottom {
        return Ok(None);
    }
    ensure!(
        bounds
            .y
            .checked_add(bounds.height)
            .is_some_and(|y| y <= bottom),
        "Webtoon split through a text region"
    );
    let mut result = region.clone();
    shift(&mut result["bounds_px"], "y", top)?;
    if !result["raster_support_px"].is_null() {
        shift(&mut result["raster_support_px"], "y", top)?;
    }
    if let Some(tail) = result["tail"].as_array_mut() {
        let y = tail
            .get(1)
            .and_then(Value::as_u64)
            .context("Invalid balloon tail")?;
        ensure!(
            u64::from(top) <= y && y < u64::from(bottom),
            "Webtoon split through a balloon tail"
        );
        tail[1] = json!(y - u64::from(top));
    }
    for line in result["lines"]
        .as_array_mut()
        .context("Missing line geometry")?
    {
        shift(&mut line["baseline_px"], "y", top)?;
        for glyph in line["glyphs"]
            .as_array_mut()
            .context("Missing glyph geometry")?
        {
            shift(glyph, "y", top)?;
        }
    }
    if let Some(origin) = result["transform"]
        .get_mut("local_origin")
        .and_then(Value::as_array_mut)
    {
        ensure!(origin.len() == 2, "Invalid effect origin");
        let y = origin[1].as_u64().context("Invalid effect origin y")?;
        origin[1] = json!(i64::try_from(y)? - i64::from(top));
    }
    if let Some(t) = result["transform"].as_array_mut() {
        ensure!(t.len() == 6, "Unsupported text transform");
        let c = t[2].as_f64().context("Invalid affine transform")?;
        let d = t[3].as_f64().context("Invalid affine transform")?;
        let e = t[4].as_f64().context("Invalid affine transform")?;
        let f = t[5].as_f64().context("Invalid affine transform")?;
        t[4] = json!(e + c * f64::from(top));
        t[5] = json!(f + (d - 1.0) * f64::from(top));
    }
    Ok(Some(result))
}

fn write_slice(
    z: &mut Packet<'_>,
    image: &Raster,
    top: u32,
    bottom: u32,
    name: &str,
    staging: &Path,
    version: PixelHashVersion,
) -> Result<Value> {
    let mut info = image.info.clone();
    info.height = bottom - top;
    let stride = image.info.width as usize * image.channels() * image.bytes_per_sample();
    let bytes = &image.pixels[top as usize * stride..bottom as usize * stride];
    let slice = Raster {
        info,
        pixels: bytes.to_vec(),
    };
    let digest = slice.pixel_sha_for(version)?;
    let f = tempfile::NamedTempFile::new_in(staging)?;
    slice.save(f.path())?;
    drop(slice);
    let mut encoded_file = f.into_file();
    encoded_file.rewind()?;
    ensure!(
        Raster::read_png(BufReader::new(&mut encoded_file))?.pixel_sha_for(version)? == digest,
        "Webtoon slice readback differs"
    );
    let encoded = z.input(name, encoded_file)?;
    Ok(json!({"path":name,"file_sha256":encoded,"pixel_sha256":digest}))
}
pub(crate) fn write(
    approval: &crate::PublicationApproval,
    z: &mut Packet<'_>,
    staging: &Path,
) -> Result<()> {
    let s = approval.snapshot();
    let mut manifest = Vec::new();
    let mut sequence = 0usize;
    for page in &s.book.pages {
        let full: Value = approval.read_approved_map(page)?;
        let version: PixelHashVersion = full
            .get("pixel_hash_version")
            .cloned()
            .map(serde_json::from_value)
            .transpose()?
            .unwrap_or_default();
        let regions = full["regions"].as_array().context("Missing regions")?;
        let clean = Raster::load_verified(&s.path(&page.clean)?, &page.clean_sha256)?;
        let lettered = Raster::load_verified(&s.path(&page.lettered)?, &page.lettered_sha256)?;
        let rows = full
            .get("safe_cuts_y")
            .map(|value| serde_json::from_value::<Vec<u32>>(value.clone()))
            .transpose()?
            .unwrap_or_default();
        let spans = protected_spans(regions)?;
        validate_cuts(&rows, page.height, &spans)?;
        let approved = rows.into_iter().collect();
        for (top, bottom) in cuts(&clean, &spans, &approved, MAX_SLICE_HEIGHT)? {
            sequence += 1;
            let id = format!("s{sequence:06}");
            let dir = format!("slices/{id}");
            let clean_record = write_slice(
                z,
                &clean,
                top,
                bottom,
                &format!("{dir}/clean.png"),
                staging,
                version,
            )?;
            let lettered_record = write_slice(
                z,
                &lettered,
                top,
                bottom,
                &format!("{dir}/lettered.png"),
                staging,
                version,
            )?;
            let mut local_regions = Vec::new();
            for r in regions {
                if let Some(mut local) = region_in_slice(r, top, bottom)? {
                    if let Some(asset) = r["occlusion_asset"].as_str() {
                        let mask_path = format!("{}/{asset}", model::revision_dir(page));
                        let mask = Raster::load_verified(
                            &s.path(&mask_path)?,
                            model::field(r, "occlusion_sha256")?,
                        )?;
                        let receipt = write_slice(
                            z,
                            &mask,
                            top,
                            bottom,
                            &format!("{dir}/{asset}"),
                            staging,
                            version,
                        )?;
                        local["occlusion_sha256"] = receipt["file_sha256"].clone();
                    }
                    local_regions.push(local);
                }
            }
            let map_path = format!("{dir}/text-map.json");
            let mut local_map = json!({"schema_version":1,"slice_id":id,"source_page_id":page.id,"source_revision":page.revision,
                "source_pages":page.source_pages,"width":page.width,"height":bottom-top,"origin":"top-left","bounds":"half-open",
                "source_offset_y":top,"source_to_slice":[1,0,0,1,0,-i64::from(top)],"regions":local_regions,
                "clean":clean_record,"lettered":lettered_record});
            let mut entry = json!({"order":sequence,"id":id,"page_id":page.id,"source_offset_y":top,"width":page.width,"height":bottom-top,
                "clean":clean_record,"lettered":lettered_record,"text_map":map_path});
            if version == PixelHashVersion::ColorAware {
                local_map["pixel_hash_version"] = json!(2);
                entry["pixel_hash_version"] = json!(2);
            }
            z.json(&map_path, &local_map)?;
            manifest.push(entry);
        }
    }
    z.json("webtoon.json",&json!({"schema_version":1,"title":s.book.title,"reading_direction":"vertical",
        "source_reading_direction":s.book.reading_direction,"source_book_sha256":raster::sha(&s.book_bytes),"slices":manifest}))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_tail_blocks_an_otherwise_valid_cut() {
        let img = Raster {
            info: png::Info::with_size(1, 7),
            pixels: vec![255; 7],
        };
        let empty = BTreeSet::new();
        assert_eq!(
            cuts(&img, &[(2, 5)], &empty, 4).unwrap(),
            vec![(0, 2), (2, 6), (6, 7)]
        );
        assert!(cuts(&img, &[(0, 5)], &empty, 4).is_err());
    }
    #[test]
    fn localized_text_and_tail_share_the_slice_origin() {
        let r = json!({"bounds_px":{"x":2,"y":200,"width":100,"height":60},"tail":[20,275],
            "raster_support_px":{"x":20,"y":214,"width":60,"height":12},
            "lines":[{"baseline_px":{"x":22,"y":225.5},"glyphs":[{"x":20,"y":214}]}],"transform":[1,0,0,1,0,0]});
        let slice = region_in_slice(&r, 190, 300).unwrap().unwrap();
        assert_eq!(slice["bounds_px"]["y"], 10);
        assert_eq!(slice["tail"][1], 85);
        assert_eq!(slice["lines"][0]["baseline_px"]["y"], 35.5);
        assert_eq!(slice["lines"][0]["glyphs"][0]["y"], 24);
        assert!(region_in_slice(&r, 190, 265).is_err());
    }
}
