//! Ways a designer looks at their work again: without colour, without detail, at phone size, and the other way round. Made here and at
//! once: nothing is sent anywhere.

use fuse_ui::{Image, Matrix, picture, rect};

use super::ink;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FreshView {
    #[default]
    Normal,
    Gray,
    Blurred,
    Small,
    Mirrored,
}

impl FreshView {
    pub fn next(self) -> Self {
        match self {
            Self::Normal => Self::Gray,
            Self::Gray => Self::Blurred,
            Self::Blurred => Self::Small,
            Self::Small => Self::Mirrored,
            Self::Mirrored => Self::Normal,
        }
    }

    /// A picture of the same size in pixels, so it covers exactly what it came from. The source itself when Windows has no memory.
    pub fn apply(self, source: &Image) -> Image {
        let (w, h) = (source.width() as i32, source.height() as i32);
        let all = rect(0.0, 0.0, w as f64, h as f64);
        let made = match self {
            Self::Normal => return source.clone(),
            Self::Gray => return gray(source),
            Self::Mirrored => {
                picture(w, h, 1.0, |c| c.with_transform(Matrix::new(-1.0, 0.0, 0.0, 1.0, all.w, 0.0), |c| c.image(source, all, None, 1.0)))
            }
            // Shrunk to a few pixels and smoothly stretched back: shapes and contrast survive, text does not.
            Self::Blurred => {
                let factor = (1.0 / 14.0f64).max(6.0 / all.w.min(all.h));
                let tiny = source.shrunk((all.w * factor).round() as u32, (all.h * factor).round() as u32);
                picture(w, h, 1.0, |c| c.image(&tiny, all, None, 1.0))
            }
            // The size it would have as a thumbnail in a feed, on a dark ground.
            Self::Small => {
                let scale = (160.0 / all.w.max(all.h)).clamp(0.12, 0.35);
                let (sw, sh) = ((all.w * scale).round().max(1.0), (all.h * scale).round().max(1.0));
                let small = source.shrunk(sw as u32, sh as u32);
                picture(w, h, 1.0, |c| {
                    c.fill_rect(all, ink::IRON);
                    c.image(&small, rect(((all.w - sw) / 2.0).round(), ((all.h - sh) / 2.0).round(), sw, sh), None, 1.0);
                })
            }
        };
        made.map_or_else(|_| source.clone(), |s| s.to_image())
    }
}

fn gray(source: &Image) -> Image {
    let light = |p: &[u8; 4]| {
        // As WPF turns colour into gray.
        let v = (p[0] as f64 * 0.114 + p[1] as f64 * 0.587 + p[2] as f64 * 0.299).round() as u8;
        [v, v, v, p[3]]
    };
    Image::new(source.width(), source.height(), source.pixels().as_chunks::<4>().0.iter().flat_map(light).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_view_keeps_the_size_and_the_views_go_round() {
        // Red on the left, green on the right.
        let pixels = (0..120 * 60).flat_map(|i| if i % 120 < 60 { [0, 0, 255, 255] } else { [0, 255, 0, 255] }).collect();
        let source = Image::new(120, 60, pixels);
        let at = |i: &Image, x: usize, y: usize| <[u8; 4]>::try_from(&i.pixels()[(y * 120 + x) * 4..][..4]).unwrap();
        let mut view = FreshView::Normal;
        for _ in 0..5 {
            let made = view.apply(&source);
            assert_eq!((made.width(), made.height()), (120, 60), "{view:?}");
            match view {
                FreshView::Gray => assert_eq!(at(&made, 5, 5), [76, 76, 76, 255]),
                FreshView::Mirrored => assert_eq!((at(&made, 5, 30), at(&made, 115, 30)), ([0, 255, 0, 255], [0, 0, 255, 255])),
                FreshView::Small => assert_eq!((at(&made, 2, 2), at(&made, 50, 30)), ([0, 0, 0, 255], [0, 0, 255, 255])),
                FreshView::Blurred => assert!(at(&made, 60, 30)[1] > 60 && at(&made, 60, 30)[2] > 60),
                FreshView::Normal => assert_eq!(made.pixels(), source.pixels()),
            }
            view = view.next();
        }
        assert_eq!(view, FreshView::Normal);
    }
}
