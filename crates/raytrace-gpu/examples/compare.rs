//! The path tracer on the graphics card against the one on the processor:
//! the render budget's scenes (see `docs/performance.md` ▸ *Rendering on the
//! graphics card*) at the same settings, timed, and compared pixel by pixel.
//!
//! ```text
//! cargo run --release -p grid4d-raytrace-gpu --example compare -- [scene …] [option …]
//! ```
//!
//! Scenes: `demo`, `studio`, `interior`, `dense`, `pictures`, `daylight`,
//! `motion`, `wax` (all when none is named). Options: `--samples <n>` (16),
//! `--size <w>x<h>` (1280x720), `--plain` (materials without their pictures),
//! `--passes` (every render pass beside the picture), `--vulkan`, `--dx12`,
//! `--metal` (what Grid4D would choose when none is given), `--economical`
//! (the card that saves power), `--software` (the system's rasteriser),
//! `--pictures <folder>`.
//!
//! Both follow the same paths with the same random numbers, so what differs
//! is rounding: "Apart" is the root mean square difference of the 8-bit sRGB
//! values (0 – 255), "Off" the share of pixels more than 2 levels apart
//! (paths that rounding sent another way), "Brighter" how much brighter the
//! card's picture is on average.

use std::{error::Error, path::PathBuf, time::Instant};

use grid4d_raytrace::{Image, Pictures, Progressive, RenderControl};
use grid4d_raytrace_gpu::{Choice, GpuError, GpuRenderer, Timing};
use grid4d_scene::{Pass, Passes};

#[path = "../../raytrace/examples/shared/scenes.rs"]
mod scenes;

use scenes::{build, daylight, demo, dense, interior, motion, ms, options, pictured, rmse, save, studio, wax};

/// The share of pixels whose 8-bit values are more than 2 apart, in percent.
fn off(a: &Image, b: &Image) -> f64 {
    let (a, b) = (a.to_rgb8(), b.to_rgb8());
    let pixels = a.len() / 3;
    let apart = a
        .as_chunks::<3>()
        .0
        .iter()
        .zip(b.as_chunks::<3>().0)
        .filter(|(x, y)| x.iter().zip(*y).any(|(x, y)| x.abs_diff(*y) > 2))
        .count();
    apart as f64 / pixels.max(1) as f64 * 100.0
}

/// The average of a picture's linear values.
fn mean(image: &Image) -> f64 {
    let sum: f64 = image
        .pixels
        .iter()
        .flat_map(|p| p.iter().take(3))
        .map(|&v| f64::from(v))
        .sum();
    sum / (image.pixels.len().max(1) * 3) as f64
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut names = Vec::new();
    let mut backends = wgpu::Backends::empty();
    let mut choice = Choice::Fastest;
    let mut samples = 16;
    let mut size = (1280, 720);
    let mut pictures: Option<PathBuf> = None;
    let mut plain = false;
    let mut passes = Passes::NONE;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--vulkan" => backends |= wgpu::Backends::VULKAN,
            "--dx12" => backends |= wgpu::Backends::DX12,
            "--metal" => backends |= wgpu::Backends::METAL,
            "--economical" => choice = Choice::Economical,
            "--software" => choice = Choice::Software,
            "--plain" => plain = true,
            "--passes" => passes = Pass::ALL.into_iter().collect(),
            "--samples" => samples = args.next().unwrap_or_default().parse()?,
            "--size" => {
                let text = args.next().unwrap_or_default();
                let (w, h) = text.split_once('x').ok_or("--size <w>x<h>")?;
                size = (w.parse()?, h.parse()?);
            }
            "--pictures" => pictures = args.next().map(PathBuf::from),
            _ => names.push(arg),
        }
    }
    if let Some(folder) = &pictures {
        std::fs::create_dir_all(folder)?;
    }
    let card = if backends.is_empty() {
        GpuRenderer::find(choice)?
    } else {
        GpuRenderer::new(choice, backends)?
    };
    println!(
        "{} ({}), {} × {}, {samples} samples\n",
        card.name(),
        card.backend(),
        size.0,
        size.1
    );
    println!(
        "| Scene | Processor | Card | Faster | Apart | Off | Brighter | Pack | Shader | Upload | Dispatches (longest) |"
    );
    println!(
        "|-------|-----------|------|--------|-------|-----|----------|------|--------|--------|----------------------|"
    );
    for (name, make) in [
        ("demo", demo as fn() -> scenes::Scene),
        ("studio", studio),
        ("interior", interior),
        ("dense", dense),
        ("pictures", pictured),
        ("daylight", daylight),
        ("motion", motion),
        ("wax", wax),
    ] {
        if !names.is_empty() && !names.iter().any(|n| n == name) {
            continue;
        }
        let mut scene = make();
        if plain {
            scene.pictures = Pictures::new();
        }
        let built = build(&scene, 16.0 / 9.0);
        let options = options(&scene, size.0, size.1, samples, 0);
        let control = RenderControl::default();
        let started = Instant::now();
        let mut picture = Progressive::with_passes(&options, passes, &built);
        picture.add_samples(&built, &scene.camera, &options, u32::MAX, &control);
        let reference = picture.image();
        let processor = started.elapsed();
        // The second run: the driver keeps the shader it built for the first.
        let run = || -> Result<(Image, Timing), GpuError> {
            let mut picture = Progressive::with_passes(&options, passes, &built);
            let mut frame = card.frame(&built, &scene.camera, &options, &picture)?;
            frame.add_samples(&mut picture, &options, u32::MAX, &control)?;
            Ok((picture.image(), frame.timing()))
        };
        let (_, first) = run()?;
        let (image, timing) = run()?;
        if let Some(folder) = &pictures {
            save(&reference, &folder.join(format!("{}-processor.png", scene.name)))?;
            save(&image, &folder.join(format!("{}-card.png", scene.name)))?;
        }
        println!(
            "| {} | {} | {} | {:.1}× | {:.2} | {:.2} % | {:+.3} % | {} | {} | {} | {} ({}) |",
            scene.name,
            ms(processor),
            ms(timing.trace),
            processor.as_secs_f64() / timing.trace.as_secs_f64().max(1e-9),
            rmse(&image, &reference),
            off(&image, &reference),
            (mean(&image) / mean(&reference).max(1e-12) - 1.0) * 100.0,
            ms(timing.pack),
            ms(first.compile),
            ms(timing.upload),
            timing.dispatches,
            ms(timing.longest),
        );
    }
    Ok(())
}
