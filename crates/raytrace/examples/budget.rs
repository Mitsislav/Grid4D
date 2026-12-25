//! The render-time budget: reference scenes rendered at fixed settings, timed,
//! and compared with a 4096-sample reference of themselves (see
//! `docs/performance.md` ▸ *Render time*). Phase 16 measures here before and
//! after its changes.
//!
//! ```text
//! cargo run --release -p grid4d-raytrace --example budget -- [scene …] [--pictures <folder>]
//! ```
//!
//! Scenes: `demo`, `studio`, `interior`, `dense`, `pictures`, `daylight`,
//! `motion`, `wax` (all when none is named).
//! With `--pictures`, each scene's reference, 16- and 64-sample pictures and
//! the 64-sample one denoised are saved there as PNG, to look at.
//!
//! For each scene: the time to evaluate it and build its triangles and BVH; a 1280 × 720 render at 16
//! samples (the size of the phase's acceptance shot); and at 320 × 180 the
//! time and the error of 16, 64 and 256 samples against the reference (a
//! different seed, 4096 samples), as the root mean square of the 8-bit sRGB
//! values (0 – 255; lower is cleaner).

use std::{
    error::Error,
    path::PathBuf,
    time::{Duration, Instant},
};

use grid4d_raytrace::{Adaptive, Progressive, RenderControl, RenderOptions, denoise, render};

#[path = "shared/scenes.rs"]
mod scenes;

use scenes::{build, daylight, demo, dense, interior, motion, ms, options, pictured, rmse, save, studio, wax};

/// The best of `runs` timings of `f`, and its last result.
fn timed<T>(runs: u32, mut f: impl FnMut() -> T) -> (Duration, T) {
    let mut best = Duration::MAX;
    let mut last = None;
    for _ in 0..runs.max(1) {
        let started = Instant::now();
        let result = f();
        best = best.min(started.elapsed());
        last = Some(result);
    }
    (best, last.unwrap_or_else(f))
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut names = Vec::new();
    let mut pictures: Option<PathBuf> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--pictures" {
            pictures = args.next().map(PathBuf::from);
        } else {
            names.push(arg);
        }
    }
    if let Some(folder) = &pictures {
        std::fs::create_dir_all(folder)?;
    }
    let scenes = [demo, studio, interior, dense, pictured, daylight, motion, wax];
    println!(
        "| Scene | Triangles | Build | 1280 × 720, 16 samples | 16 samples | 64 | 256 | Adaptive 0.02 | Adaptive 0.01 | 16 + denoiser | 64 + denoiser | 128 + denoiser | Adaptive 0.02 + denoiser | 4096 (reference) |"
    );
    println!(
        "|-------|-----------|-------|------------------------|------------|----|-----|---------------|---------------|---------------|---------------|----------------|--------------------------|------------------|"
    );
    for make in scenes {
        let scene = make();
        if !names.is_empty() && !names.iter().any(|n| n == scene.name) {
            continue;
        }
        let (built, wide) = timed(3, || build(&scene, 16.0 / 9.0));
        let (full, _) = timed(2, || render(&wide, &scene.camera, &options(&scene, 1280, 720, 16, 0)));
        let (reference_time, reference) =
            timed(1, || render(&wide, &scene.camera, &options(&scene, 320, 180, 4096, 1)));
        let mut cells = Vec::new();
        for samples in [16, 64, 256] {
            let (time, image) = timed(2, || {
                render(&wide, &scene.camera, &options(&scene, 320, 180, samples, 0))
            });
            cells.push(format!("{} / {:.2}", ms(time), rmse(&image, &reference)));
            if samples != 256
                && let Some(folder) = &pictures
            {
                save(&image, &folder.join(format!("{}-{samples}.png", scene.name)))?;
            }
        }
        // Adaptive sampling from 16 samples, up to 1024: time, error and
        // the samples a pixel got on average.
        for threshold in [0.02, 0.01] {
            let adaptive = RenderOptions {
                adaptive: Some(Adaptive {
                    min_samples: 16,
                    threshold,
                }),
                ..options(&scene, 320, 180, 1024, 0)
            };
            let (time, image) = timed(2, || render(&wide, &scene.camera, &adaptive));
            let average = image.sample_counts.iter().map(|&n| f64::from(n)).sum::<f64>()
                / image.sample_counts.len().max(1) as f64;
            cells.push(format!(
                "{} / {:.2} ({average:.0} spp)",
                ms(time),
                rmse(&image, &reference)
            ));
        }
        // The same, denoised (the time includes the denoiser).
        let adaptive = Some(Adaptive {
            min_samples: 16,
            threshold: 0.02,
        });
        for (samples, adaptive) in [(16, None), (64, None), (128, None), (1024, adaptive)] {
            let options = RenderOptions {
                adaptive,
                ..options(&scene, 320, 180, samples, 0)
            };
            let (time, image) = timed(2, || {
                let mut progressive = Progressive::new(&options).with_denoising();
                progressive.add_samples(&wide, &scene.camera, &options, u32::MAX, &RenderControl::default());
                let mut image = progressive.image();
                denoise(&mut image, 1.0);
                image
            });
            cells.push(format!("{} / {:.2}", ms(time), rmse(&image, &reference)));
            if samples == 64
                && let Some(folder) = &pictures
            {
                save(&image, &folder.join(format!("{}-64-denoised.png", scene.name)))?;
            }
        }
        if let Some(folder) = &pictures {
            save(&reference, &folder.join(format!("{}-4096.png", scene.name)))?;
        }
        println!(
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            scene.name,
            wide.triangle_count(),
            ms(built),
            ms(full),
            cells[0],
            cells[1],
            cells[2],
            cells[3],
            cells[4],
            cells[5],
            cells[6],
            cells[7],
            cells[8],
            ms(reference_time),
        );
    }
    Ok(())
}
