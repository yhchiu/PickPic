//! Changes the colours of whole pictures.

use image::RgbaImage;
use serde::{Deserialize, Serialize};

/// From -100 to 100, where 0 leaves everything as it is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Colors {
    pub brightness: i32,
    pub contrast: i32,
    /// -100 leaves only greys.
    pub saturation: i32,
    /// In degrees around the colour circle.
    pub hue: i32,
    /// Light for dark, like a negative.
    pub invert: bool,
}

/// Every new colour as a sum of the old ones and a constant. White is 1.
type Matrix = [[f32; 4]; 3];

const SAME: Matrix = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];

/// How bright each colour looks.
const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];

/// `first`, and `then` the other.
fn both(first: Matrix, then: Matrix) -> Matrix {
    std::array::from_fn(|row| {
        std::array::from_fn(|column| {
            let sum: f32 = (0..3).map(|i| then[row][i] * first[i][column]).sum();
            if column == 3 {
                sum + then[row][3]
            } else {
                sum
            }
        })
    })
}

/// Every colour by itself: times `factor` plus `constant`.
fn even(factor: f32, constant: f32) -> Matrix {
    std::array::from_fn(|row| {
        std::array::from_fn(|column| if column == 3 { constant } else { SAME[row][column] * factor })
    })
}

impl Colors {
    fn matrix(&self) -> Matrix {
        let share = |v: i32| v.clamp(-100, 100) as f32 / 100.0;
        let mut all = SAME;
        if self.invert {
            all = both(all, even(-1.0, 1.0));
        }
        if self.hue != 0 {
            // Around the axis of greys, as hue-rotate() in CSS.
            let (sin, cos) = (self.hue as f32).to_radians().sin_cos();
            let turn = [[-0.2126, -0.7152, 0.9278], [0.143, 0.140, -0.283], [-0.7874, 0.7152, 0.0722]];
            let hue = std::array::from_fn(|row| {
                std::array::from_fn(|column| {
                    if column == 3 {
                        return 0.0;
                    }
                    LUMA[column] + cos * (SAME[row][column] - LUMA[column]) + sin * turn[row][column]
                })
            });
            all = both(all, hue);
        }
        if self.saturation != 0 {
            let amount = share(self.saturation);
            let amount = 1.0 + if amount > 0.0 { 2.0 * amount } else { amount };
            let mixed = std::array::from_fn(|row| {
                std::array::from_fn(|column| {
                    if column == 3 {
                        return 0.0;
                    }
                    LUMA[column] + amount * (SAME[row][column] - LUMA[column])
                })
            });
            all = both(all, mixed);
        }
        let contrast = share(self.contrast);
        let factor = 1.0 + if contrast > 0.0 { 3.0 * contrast } else { contrast };
        both(all, even(factor, 0.5 * (1.0 - factor) + share(self.brightness)))
    }

    /// Works on premultiplied colours.
    pub(crate) fn apply(&self, mut image: RgbaImage) -> RgbaImage {
        let matrix = self.matrix();
        if matrix == SAME {
            return image;
        }
        for p in image.as_chunks_mut::<4>().0 {
            let [r, g, b, a] = p.map(|v| v as f32);
            // Rounds, and stops at 0 by itself.
            let new = |[x, y, z, all]: [f32; 4]| (r * x + g * y + b * z + a * all + 0.5).min(a) as u8;
            *p = [new(matrix[0]), new(matrix[1]), new(matrix[2]), p[3]];
        }
        image
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn change(colors: &Colors, color: [u8; 4]) -> [u8; 4] {
        colors.apply(RgbaImage::from_pixel(1, 1, Rgba(color))).get_pixel(0, 0).0
    }

    #[test]
    fn nothing_changes_unless_asked_for() {
        let odd = [12, 200, 77, 255];
        assert_eq!(change(&Colors::default(), odd), odd);
    }

    #[test]
    fn each_part_does_what_it_says() {
        let set = |f: fn(&mut Colors)| {
            let mut colors = Colors::default();
            f(&mut colors);
            colors
        };
        let lighter = set(|c| c.brightness = 20);
        assert_eq!(change(&lighter, [100, 0, 250, 255]), [151, 51, 255, 255]);
        let darker = set(|c| c.brightness = -100);
        assert_eq!(change(&darker, [255, 200, 9, 255]), [0, 0, 0, 255]);

        let flat = set(|c| c.contrast = -100);
        assert_eq!(change(&flat, [255, 0, 9, 255]), [128, 128, 128, 255]);
        let strong = set(|c| c.contrast = 50);
        let [low, middle, high, _] = change(&strong, [100, 128, 160, 255]);
        assert!(low < 60 && middle.abs_diff(128) < 3 && high > 200, "{low} {middle} {high}");

        let grey = change(&set(|c| c.saturation = -100), [200, 30, 90, 255]);
        assert!(grey[0] == grey[1] && grey[1] == grey[2], "{grey:?}");
        let vivid = change(&set(|c| c.saturation = 50), [150, 120, 120, 255]);
        assert!(vivid[0] > 160 && vivid[1] < 120, "{vivid:?}");
        // Greys have no colour to change.
        for colors in [set(|c| c.saturation = 100), set(|c| c.hue = 77)] {
            assert_eq!(change(&colors, [90, 90, 90, 255]), [90, 90, 90, 255]);
        }

        let [r, g, b, _] = change(&set(|c| c.hue = 120), [200, 20, 20, 255]);
        assert!(g > r && g > b, "red becomes green: {r} {g} {b}");
        let around = change(&set(|c| c.hue = 360), [200, 20, 120, 255]);
        assert!(around.iter().zip([200, 20, 120, 255]).all(|(a, b)| a.abs_diff(b) <= 1), "{around:?}");

        assert_eq!(change(&set(|c| c.invert = true), [255, 0, 100, 255]), [0, 255, 155, 255]);
    }

    #[test]
    fn transparent_places_stay_so() {
        let colors = Colors { brightness: 60, invert: true, ..Colors::default() };
        assert_eq!(change(&colors, [0; 4]), [0; 4]);
        // Half transparent white and black, premultiplied.
        assert_eq!(change(&Colors { invert: true, ..Colors::default() }, [128, 0, 0, 128]), [0, 128, 128, 128]);
        assert_eq!(change(&Colors { brightness: 100, ..Colors::default() }, [10, 0, 0, 128]), [128, 128, 128, 128]);
    }
}
