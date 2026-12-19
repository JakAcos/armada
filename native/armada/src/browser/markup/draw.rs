use super::{Mark, Mode, Point};
use crate::attachments::{Attachment, staging_directory};
use rune::Pixels;
use std::sync::Arc;
use tiny_skia::{LineCap, LineJoin, Paint, PathBuilder, PixmapMut, Stroke, Transform};
use uuid::Uuid;

pub const COLOR: u32 = 0xe53558;
pub const ELEMENT: u32 = 0x2068ed;
pub fn ink(mode: Mode) -> u32 {
    if mode == Mode::Element {
        ELEMENT
    } else {
        COLOR
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Crop {
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}

impl Mark {
    pub fn path(&self) -> Vec<Point> {
        if self.mode == Mode::Pen {
            return self.points.clone();
        }
        let [x, y] = self.points[0];
        let [right, bottom] = *self.points.last().unwrap();
        vec![[x, y], [right, y], [right, bottom], [x, bottom], [x, y]]
    }
}

pub fn bounds(marks: &[Mark], (w, h): (u32, u32)) -> Crop {
    let mut left = w as f32;
    let mut top = h as f32;
    let (mut right, mut bottom) = (0f32, 0f32);
    for &[x, y] in marks.iter().flat_map(|mark| &mark.points) {
        left = left.min(x);
        top = top.min(y);
        right = right.max(x);
        bottom = bottom.max(y);
    }
    if right < left {
        return Crop {
            left: 0,
            top: 0,
            width: w,
            height: h,
        };
    }
    let left = (left - 14.).max(0.) as u32;
    let top = (top - 14.).max(0.) as u32;
    Crop {
        left,
        top,
        width: ((right + 14.).ceil() as u32).min(w) - left,
        height: ((bottom + 14.).ceil() as u32).min(h) - top,
    }
}

fn draw(frame: &Pixels, marks: &[Mark]) -> Result<(Crop, Vec<u8>), String> {
    let (w, h) = frame.size();
    let area = bounds(marks, (w, h));
    let Crop {
        left,
        top,
        width,
        height,
    } = area;
    if width == 0 || height == 0 || width as u64 * height as u64 > 3840 * 2160 {
        return Err("Select a smaller area.".into());
    }
    let mut rgba = frame
        .with_rgba(|w, _, source| {
            let mut result = Vec::with_capacity(width as usize * height as usize * 4);
            for y in top..top + height {
                let start = ((y * w + left) * 4) as usize;
                result.extend_from_slice(&source[start..start + width as usize * 4]);
            }
            result
        })
        .ok_or("The page image is no longer available.")?;
    let mut target =
        PixmapMut::from_bytes(&mut rgba, width, height).ok_or("The frame is incomplete.")?;
    for mark in marks {
        let mut path = PathBuilder::new();
        let points = mark.path();
        path.move_to(points[0][0], points[0][1]);
        for &[x, y] in &points[1..] {
            path.line_to(x, y);
        }
        if points.len() == 1 {
            path.line_to(points[0][0] + 0.01, points[0][1]);
        }
        let Some(path) = path.finish() else {
            continue;
        };
        for (weight, color) in [(5., 0xffffffu32), (3., ink(mark.mode))] {
            let mut paint = Paint::default();
            let [_, r, g, b] = color.to_be_bytes();
            paint.set_color_rgba8(r, g, b, 255);
            let stroke = Stroke {
                width: weight,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Default::default()
            };
            target.stroke_path(
                &path,
                &paint,
                &stroke,
                Transform::from_translate(-(left as f32), -(top as f32)),
                None,
            );
        }
    }
    Ok((area, rgba))
}

pub struct Staged {
    pub file: Attachment,
    pub bytes: usize,
}
pub fn stage(frame: Pixels, marks: Vec<Mark>, id: Uuid) -> Result<Staged, String> {
    let (area, rgba) = draw(&frame, &marks)?;
    let (bytes, _) = crate::capture::encode(area.width, area.height, &rgba)?;
    let dir = staging_directory().map_err(|err| err.to_string())?;
    std::fs::write(dir.path().join(id.to_string()), &bytes).map_err(|err| err.to_string())?;
    Ok(Staged {
        file: Attachment::staged(id, "Browser annotation.png".into(), Arc::new(dir)),
        bytes: bytes.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_reverse_region_crops_the_saved_image_and_never_exports_outside_pixels() {
        let mut pixels = vec![255u8; 140 * 100 * 4];
        pixels[0] = 44;
        let frame = Pixels::from_rgba(140, 100, pixels);
        let rect = Mark {
            mode: Mode::Region,
            points: vec![[120., 90.], [65., 43.]],
            element: None,
        };
        let pen = Mark {
            mode: Mode::Pen,
            points: vec![[70., 50.], [90., 80.]],
            element: None,
        };
        let (crop, data) = draw(&frame, &[rect, pen]).unwrap();
        assert_eq!(
            crop,
            Crop {
                left: 51,
                top: 29,
                width: 83,
                height: 71
            }
        );
        let sample = |x: usize, y: usize| {
            let i = (y * 83 + x) * 4;
            &data[i..i + 4]
        };
        assert_eq!(sample(0, 0), [255; 4]);
        assert_eq!(sample(14, 20), [229, 53, 88, 255]);
        assert_eq!(sample(29, 36), [229, 53, 88, 255]);
    }
}
