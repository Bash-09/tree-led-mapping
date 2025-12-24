use std::{
    path::{Path, PathBuf},
    time::Instant,
};

use clap::Parser;
use image::{ImageReader, Rgb};
use rayon::iter::{IntoParallelRefIterator, ParallelIterator};

#[derive(Parser, Debug)]
struct Args {
    /// Input file path, to a single image or a folder full of images
    #[arg(short, long)]
    file: PathBuf,
    /// Output file path, to a single image or a folder full of images
    #[arg(short, long)]
    out: PathBuf,
    /// If provided, the input path will be treated as a folder and all images inside will be converted, instead of a single image
    #[arg(short, long, default_value_t = false)]
    all: bool,

    /// Minimum red value to threshold (0-255)
    #[arg(short, long, default_value_t = 0)]
    red: u8,
    /// Minimum green value to threshold (0-255)
    #[arg(short, long, default_value_t = 0)]
    green: u8,
    /// Minimum blue value to threshold (0-255)
    #[arg(short, long, default_value_t = 0)]
    blue: u8,
}

struct Filter {
    red: u8,
    green: u8,
    blue: u8,
}

impl Filter {
    /// Returns true if the pixel does not meet the criteria and needs to be "filtered"
    pub fn filter(&self, pixel: &Rgb<u8>) -> bool {
        let [r, g, b] = pixel.0;

        if r < self.red || g < self.green || b < self.blue {
            return true;
        }

        false
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Orientation {
    Front,
    CCW90,
    CCW180,
    CCW270,
}

struct Led {
    idx: u32,
    ori: Orientation,
    pos: (u32, u32),
}

fn main() {
    let args = Args::parse();

    let filter = Filter {
        red: args.red,
        green: args.green,
        blue: args.blue,
    };

    if args.all {
        process_folder(&args.file, &args.out, &filter);
    } else {
        process_single(&args.file, &args.out, &filter);
    }
}

fn process_folder(source: &Path, destination: &Path, filter: &Filter) {
    let start = Instant::now();

    let files: Vec<_> = std::fs::read_dir(&source)
        .unwrap()
        .map(|d| d.unwrap())
        .filter(|d| d.file_type().unwrap().is_file())
        .map(|d| d.path())
        .collect();

    let coords: Vec<_> = files
        .par_iter()
        .filter_map(|f| {
            let mut out = destination.to_path_buf();
            out.push(f.components().last().unwrap());

            let center = process_single(&f, &out, filter);
            let Some(center) = center else {
                return None;
            };

            let str = f.to_string_lossy();
            let orientation = if str.contains("CCW_90") {
                Orientation::CCW90
            } else if str.contains("CCW_180") {
                Orientation::CCW180
            } else if str.contains("CCW_270") {
                Orientation::CCW270
            } else {
                Orientation::Front
            };

            let idx: u32 = str
                .strip_suffix(".png")
                .unwrap()
                .split('_')
                .last()
                .unwrap()
                .parse()
                .unwrap();

            Some(Led {
                idx,
                ori: orientation,
                pos: center,
            })
        })
        .collect();

    let mut resolved_coords: Vec<(Option<u32>, Option<u32>, Option<u32>)> =
        vec![(None, None, None); 801];

    // Front
    coords
        .iter()
        .filter(|led| led.ori == Orientation::Front)
        .for_each(|led| {
            // X and Y
            resolved_coords[led.idx as usize] = (Some(led.pos.0), Some(led.pos.1), None);
        });

    // Right - Is actually CW90 cause tree was rotated the wrong way
    coords
        .iter()
        .filter(|led| led.ori == Orientation::CCW90)
        .for_each(|led| {
            // Z
            resolved_coords[led.idx as usize].2 = Some(led.pos.0);

            // Y
            if let Some(val) = &mut resolved_coords[led.idx as usize].1 {
                *val += led.pos.1;
                *val /= 2;
            } else {
                resolved_coords[led.idx as usize].1 = Some(led.pos.1);
            }
        });

    // Front again - tree was accidentally rotated back to the front
    coords
        .iter()
        .filter(|led| led.ori == Orientation::CCW180)
        .for_each(|led| {
            // X
            if let Some(val) = &mut resolved_coords[led.idx as usize].0 {
                *val += led.pos.0;
                *val /= 2;
            } else {
                resolved_coords[led.idx as usize].0 = Some(led.pos.0);
            }

            // Y
            if let Some(val) = &mut resolved_coords[led.idx as usize].1 {
                *val += led.pos.1;
                *val /= 2;
            } else {
                resolved_coords[led.idx as usize].1 = Some(led.pos.1);
            }
        });

    // Left
    coords
        .iter()
        .filter(|led| led.ori == Orientation::CCW270)
        .for_each(|led| {
            // -Z
            if let Some(val) = &mut resolved_coords[led.idx as usize].2 {
                *val += 710 - led.pos.0;
                *val /= 2;
            } else {
                resolved_coords[led.idx as usize].2 = Some(710 - led.pos.0);
            }

            // Y
            if let Some(val) = &mut resolved_coords[led.idx as usize].1 {
                *val += led.pos.1;
                *val /= 2;
            } else {
                resolved_coords[led.idx as usize].1 = Some(led.pos.1);
            }
        });

    let count_missing_all = resolved_coords
        .iter()
        .filter(|p| p.0.is_none() && p.1.is_none() && p.2.is_none())
        .count();

    let missing_x: Vec<_> = resolved_coords
        .iter()
        .enumerate()
        .filter_map(|(i, p)| if p.0.is_none() { Some(i) } else { None })
        .collect();
    let missing_y: Vec<_> = resolved_coords
        .iter()
        .enumerate()
        .filter_map(|(i, p)| if p.1.is_none() { Some(i) } else { None })
        .collect();
    let missing_z: Vec<_> = resolved_coords
        .iter()
        .enumerate()
        .filter_map(|(i, p)| if p.2.is_none() { Some(i) } else { None })
        .collect();

    // Infer x
    for &i in &missing_x {
        let prev_with = resolved_coords
            .iter()
            .enumerate()
            .take(i)
            .rev()
            .find(|(_, p)| p.0.is_some())
            .map(|(i, p)| (i, p.0));
        let next_with = resolved_coords
            .iter()
            .enumerate()
            .skip(i)
            .find(|(_, p)| p.0.is_some())
            .map(|(i, p)| (i, p.0));

        let (prev_i, prev) = prev_with.unwrap_or_else(|| next_with.unwrap());
        let (next_i, next) = next_with.unwrap_or_else(|| prev_with.unwrap());

        let range = next_i - prev_i;
        let interp = if range == 0 {
            0.0f32
        } else {
            (i - prev_i) as f32 / range as f32
        };

        resolved_coords[i].0 =
            Some((next.unwrap() as f32 * interp + prev.unwrap() as f32 * (1.0 - interp)) as u32);
    }
    // Y
    for &i in &missing_y {
        let prev_with = resolved_coords
            .iter()
            .enumerate()
            .take(i)
            .rev()
            .find(|(_, p)| p.1.is_some())
            .map(|(_, p)| p.1)
            .flatten();
        let next_with = resolved_coords
            .iter()
            .enumerate()
            .skip(i)
            .find(|(_, p)| p.1.is_some())
            .map(|(_, p)| p.1)
            .flatten();

        resolved_coords[i].1 = Some(
            (prev_with.unwrap_or_else(|| next_with.unwrap())
                + next_with.unwrap_or_else(|| prev_with.unwrap()))
                / 2,
        );
    }
    // Z
    for &i in &missing_z {
        let prev_with = resolved_coords
            .iter()
            .enumerate()
            .take(i)
            .rev()
            .find(|(_, p)| p.2.is_some())
            .map(|(_, p)| p.2)
            .flatten();
        let next_with = resolved_coords
            .iter()
            .enumerate()
            .skip(i)
            .find(|(_, p)| p.2.is_some())
            .map(|(_, p)| p.2)
            .flatten();

        resolved_coords[i].2 = Some(
            (prev_with.unwrap_or_else(|| next_with.unwrap())
                + next_with.unwrap_or_else(|| prev_with.unwrap()))
                / 2,
        );
    }

    println!(
        "{count_missing_all} LEDs were missing all coordinates. ({}, {}, {}) coordinates infered.",
        missing_x.len(),
        missing_y.len(),
        missing_z.len()
    );

    let mut report_path = destination.to_path_buf();
    report_path.push("positions.json");
    std::fs::write(
        report_path,
        serde_json::to_string(&resolved_coords).unwrap(),
    )
    .unwrap();

    let mut csv = String::new();
    for (x, y, z) in &resolved_coords {
        csv.push_str(&format!("{},{},{}\n", x.unwrap(), y.unwrap(), z.unwrap()));
    }

    let mut report_path = destination.to_path_buf();
    report_path.push("positions.csv");
    std::fs::write(report_path, csv).unwrap();

    let elapsed = Instant::now().duration_since(start);
    println!("Finished processing after {}ms", elapsed.as_millis());
}

fn process_single(source: &Path, destination: &Path, filter: &Filter) -> Option<(u32, u32)> {
    // println!("Processing {source:?}");
    // let start = Instant::now();

    let mut image = ImageReader::open(source)
        .unwrap()
        .decode()
        .unwrap()
        .crop(0, 0, 710, 1280)
        .as_rgb8()
        .cloned()
        .unwrap();

    let bright_pixels: Vec<_> = image
        .par_enumerate_pixels_mut()
        .filter_map(|(x, y, p)| {
            if filter.filter(p) {
                p.0 = [0, 0, 0];
                return None;
            }

            Some((x, y))
        })
        .collect();

    let mut out = None;
    if !bright_pixels.is_empty() {
        let avg_x: f64 = bright_pixels.iter().map(|(x, _)| (*x) as f64).sum();
        let avg_y: f64 = bright_pixels.iter().map(|(_, y)| (*y) as f64).sum();
        let center = (
            avg_x / bright_pixels.len() as f64,
            avg_y / bright_pixels.len() as f64,
        );

        let center = (center.0 as u32, 1280 - center.1 as u32);
        let pix = image.get_pixel_mut(center.0, 1280 - center.1);
        pix.0 = [255 - pix.0[0], 255 - pix.0[1], 255 - pix.0[2]];
        out = Some(center);
    }

    image.save(destination).unwrap();

    // let end = Instant::now();
    // let time = end.duration_since(start);
    // println!("Wrote to {destination:?} after {}ms", time.as_millis());

    // println!("Wrote to {destination:?}");

    out
}
