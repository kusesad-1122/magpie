//! Pixel-level geometry comparison between paired screenshots.
//!
//! Used by Phase 6 acceptance tooling (and available to tests) to assert that
//! a matching element's ink centroid in the candidate screenshot lands within
//! a small tolerance of the reference screenshot inside a region of interest.

use std::path::Path;

/// Axis-aligned region of interest inside a screenshot, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    /// Left edge in pixels.
    pub x: u32,
    /// Top edge in pixels.
    pub y: u32,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
}

impl Rect {
    /// Create a region.
    pub const fn new(x: u32, y: u32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

/// Measured centroid offset between a reference and a candidate element.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PixelOffset {
    /// Candidate centroid x minus reference centroid x, in pixels.
    pub dx: f32,
    /// Candidate centroid y minus reference centroid y, in pixels.
    pub dy: f32,
    /// Reference ink centroid in absolute image coordinates.
    pub reference_center: (f32, f32),
    /// Candidate ink centroid in absolute image coordinates.
    pub candidate_center: (f32, f32),
    /// Tolerance applied to both axes, in pixels.
    pub tolerance: f32,
    /// Whether both `|dx|` and `|dy|` are within tolerance.
    pub within_tolerance: bool,
}

/// Ink statistics measured inside one screenshot region.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RegionInk {
    /// Ink centroid in absolute image coordinates, or the region centre when
    /// no discernible ink is present.
    pub centroid: (f32, f32),
    /// Number of pixels counted as ink.
    pub ink_pixels: u32,
    /// Whether at least eight ink pixels were found.
    pub has_ink: bool,
}

fn region_ink_metrics(image: &image::RgbaImage, region: Rect) -> RegionInk {
    let x0 = region.x.min(image.width());
    let y0 = region.y.min(image.height());
    let x1 = (region.x.saturating_add(region.width)).min(image.width());
    let y1 = (region.y.saturating_add(region.height)).min(image.height());
    if x1 <= x0 || y1 <= y0 {
        return RegionInk {
            centroid: (region.x as f32, region.y as f32),
            ink_pixels: 0,
            has_ink: false,
        };
    }
    // Background estimate: mean colour of the region's border pixels.
    let mut border = [0f64; 4];
    let mut border_n = 0f64;
    let mut add = |px: &image::Rgba<u8>| {
        for (slot, channel) in border.iter_mut().zip(px.0.iter()) {
            *slot += f64::from(*channel);
        }
        border_n += 1.0;
    };
    for x in x0..x1 {
        add(image.get_pixel(x, y0));
        add(image.get_pixel(x, y1 - 1));
    }
    for y in y0..y1 {
        add(image.get_pixel(x0, y));
        add(image.get_pixel(x1 - 1, y));
    }
    if border_n > 0.0 {
        for slot in &mut border {
            *slot /= border_n;
        }
    }
    let mut sum_x = 0f64;
    let mut sum_y = 0f64;
    let mut count = 0f64;
    for y in y0..y1 {
        for x in x0..x1 {
            let px = image.get_pixel(x, y);
            let dist = ((f64::from(px[0]) - border[0]).powi(2)
                + (f64::from(px[1]) - border[1]).powi(2)
                + (f64::from(px[2]) - border[2]).powi(2))
            .sqrt();
            let alpha = f64::from(px[3]) / 255.0;
            if dist * alpha > 36.0 || (px[3] > 0 && dist > 24.0) {
                sum_x += f64::from(x);
                sum_y += f64::from(y);
                count += 1.0;
            }
        }
    }
    let has_ink = count >= 8.0;
    let centroid = if has_ink {
        ((sum_x / count) as f32, (sum_y / count) as f32)
    } else {
        (
            x0 as f32 + (x1 - x0) as f32 / 2.0,
            y0 as f32 + (y1 - y0) as f32 / 2.0,
        )
    };
    RegionInk {
        centroid,
        ink_pixels: count as u32,
        has_ink,
    }
}

fn region_ink_centroid(image: &image::RgbaImage, region: Rect) -> (f32, f32) {
    region_ink_metrics(image, region).centroid
}

/// Measure the ink ratio of a whole image. Used by acceptance tooling to
/// reject blank or near-empty screenshots before pixel alignment.
pub fn image_ink_ratio(image: &image::RgbaImage) -> f32 {
    let total = u64::from(image.width()) * u64::from(image.height());
    if total == 0 {
        return 0.0;
    }
    let metrics = region_ink_metrics(image, Rect::new(0, 0, image.width(), image.height()));
    metrics.ink_pixels as f32 / total as f32
}

/// Whether an entire screenshot is blank: no discernible ink, or less than
/// 0.1% of pixels differing from the background border.
pub fn image_is_blank(image: &image::RgbaImage) -> bool {
    !region_ink_metrics(image, Rect::new(0, 0, image.width(), image.height())).has_ink
        || image_ink_ratio(image) < 0.001
}

/// Load a screenshot from disk and report whether it is blank.
pub fn screenshot_is_blank(path: &Path) -> bool {
    image::open(path)
        .map(|image| image_is_blank(&image.to_rgba8()))
        .unwrap_or(true)
}

/// Measure the horizontal and vertical pixel offset between matching elements
/// inside `region` of two paired screenshots, against `tolerance` (1.5 px by
/// convention in Phase 6 acceptance).
pub fn measure_element_pixel_offset(
    reference: &Path,
    candidate: &Path,
    region: Rect,
) -> PixelOffset {
    measure_element_pixel_offset_with_tolerance(reference, candidate, region, 1.5)
}

/// [`measure_element_pixel_offset`] with an explicit tolerance in pixels.
pub fn measure_element_pixel_offset_with_tolerance(
    reference: &Path,
    candidate: &Path,
    region: Rect,
    tolerance: f32,
) -> PixelOffset {
    let reference_image = image::open(reference)
        .map(|img| img.to_rgba8())
        .unwrap_or_else(|_| image::RgbaImage::new(1, 1));
    let candidate_image = image::open(candidate)
        .map(|img| img.to_rgba8())
        .unwrap_or_else(|_| image::RgbaImage::new(1, 1));
    let reference_center = region_ink_centroid(&reference_image, region);
    let candidate_center = region_ink_centroid(&candidate_image, region);
    let dx = candidate_center.0 - reference_center.0;
    let dy = candidate_center.1 - reference_center.1;
    PixelOffset {
        dx,
        dy,
        reference_center,
        candidate_center,
        tolerance,
        within_tolerance: dx.abs() <= tolerance && dy.abs() <= tolerance,
    }
}

/// Compose two same-sized screenshots side by side (left: reference,
/// right: candidate) into one comparison PNG.
pub fn compose_side_by_side(
    reference: &Path,
    candidate: &Path,
    output: &Path,
) -> Result<(), String> {
    let left = image::open(reference)
        .map_err(|error| format!("failed to open {}: {error}", reference.display()))?
        .to_rgba8();
    let right = image::open(candidate)
        .map_err(|error| format!("failed to open {}: {error}", candidate.display()))?
        .to_rgba8();
    if left.dimensions() != right.dimensions() {
        return Err(format!(
            "screenshot sizes differ: {} vs {}",
            reference.display(),
            candidate.display()
        ));
    }
    let (width, height) = left.dimensions();
    let mut canvas = image::RgbaImage::new(width * 2, height);
    image::imageops::overlay(&mut canvas, &left, 0, 0);
    image::imageops::overlay(&mut canvas, &right, i64::from(width), 0);
    canvas
        .save(output)
        .map_err(|error| format!("failed to write {}: {error}", output.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block_image(path: &Path, bx: u32, by: u32) {
        let mut img = image::RgbaImage::from_pixel(64, 48, image::Rgba([240, 240, 240, 255]));
        for y in by..by + 10 {
            for x in bx..bx + 10 {
                img.put_pixel(x, y, image::Rgba([20, 20, 20, 255]));
            }
        }
        img.save(path).expect("save fixture");
    }

    #[test]
    fn blank_screenshot_detection_rejects_uniform_image_and_accepts_ink() {
        let dir = tempfile::tempdir().expect("tempdir");
        let blank_path = dir.path().join("blank.png");
        let ink_path = dir.path().join("ink.png");
        image::RgbaImage::from_pixel(64, 48, image::Rgba([244, 244, 246, 255]))
            .save(&blank_path)
            .expect("save blank");
        block_image(&ink_path, 10, 10);
        assert!(image_is_blank(
            &image::open(&blank_path).expect("open blank").to_rgba8()
        ));
        assert!(screenshot_is_blank(&blank_path));
        let ink = image::open(&ink_path).expect("open ink").to_rgba8();
        assert!(!image_is_blank(&ink));
        assert!(image_ink_ratio(&ink) > 0.01);
        assert!(!screenshot_is_blank(&ink_path));
        assert!(screenshot_is_blank(&dir.path().join("missing.png")));
    }

    #[test]
    fn measures_small_and_large_offsets_against_tolerance() {
        use image::GenericImageView as _;
        let dir = tempfile::tempdir().expect("tempdir");
        let reference = dir.path().join("ref.png");
        let near = dir.path().join("near.png");
        let far = dir.path().join("far.png");
        block_image(&reference, 20, 18);
        block_image(&near, 21, 19);
        block_image(&far, 30, 18);

        let region = Rect::new(0, 0, 64, 48);
        let near_offset = measure_element_pixel_offset(&reference, &near, region);
        assert!(
            near_offset.dx.abs() <= 1.5 && near_offset.dy.abs() <= 1.5,
            "{near_offset:?}"
        );
        assert!(near_offset.within_tolerance);

        let far_offset = measure_element_pixel_offset(&reference, &far, region);
        assert!(far_offset.dx.abs() > 1.5, "{far_offset:?}");
        assert!(!far_offset.within_tolerance);

        let combined = dir.path().join("combined.png");
        compose_side_by_side(&reference, &near, &combined).expect("compose");
        let combined_image = image::open(&combined).expect("open combined");
        assert_eq!(combined_image.dimensions(), (128, 48));
    }
}
