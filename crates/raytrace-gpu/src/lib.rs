//! # grid4d-raytrace-gpu
//!
//! Grid4D's final renderer on the graphics card: the path tracer of
//! `grid4d-raytrace` as a wgpu compute shader (see
//! `docs/reference/render-gpu.md`).
//!
//! ```text
//!  RenderScene ──packed(camera, options)──▶ Packed ──GpuRenderer::render──▶ Image
//!  (grid4d-raytrace: triangles,            (plain     (path.wgsl, in short    (the same
//!   hierarchy, surfaces, lights)            rows)      dispatches)             type)
//! ```
//!
//! It follows the same paths with the same random numbers as the processor,
//! which stays the reference and the fallback: what has no packed form yet
//! ([`Unsupported`]) is rendered there.

use std::{
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use grid4d_raytrace::{
    Image, RenderCamera, RenderControl, RenderOptions, RenderScene,
    pack::{GLOBAL_ROWS, Packed, Row, Unsupported},
};
use wgpu::util::DeviceExt as _;

/// The shader; its `STACK` is set to what a scene needs (see [`source`]).
const SHADER: &str = include_str!("path.wgsl");
/// The line of the shader that sets it.
const STACK_LINE: &str = "const STACK: u32 = 64u;";
/// Pixels along each side of a workgroup.
const GROUP: u32 = 8;
/// How long one dispatch should keep the card busy. The desktop is drawn in
/// between, and Windows resets a card that does not answer for 2 seconds.
const DISPATCH: Duration = Duration::from_millis(60);
/// The most samples per pixel in one dispatch. Many at once over a narrow band
/// beat few over the whole picture: fewer waits for the longest path.
const MOST_SAMPLES: u32 = 16;

/// Held while a card is opened: loading Vulkan's drivers from two threads at
/// once fails now and then ("could not be loaded").
static OPENING: Mutex<()> = Mutex::new(());

/// Why the graphics card could not render.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GpuError {
    /// The scene uses something only the processor renders yet.
    Unsupported(Unsupported),
    /// No graphics card (or driver) that can run the shader.
    NoDevice(String),
    /// The scene needs a table larger than the card allows (bytes).
    TooLarge { needed: u64, allowed: u64 },
    /// The card or its driver failed: out of memory, reset or unplugged.
    Failed(String),
}

impl std::fmt::Display for GpuError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported(what) => write!(f, "not rendered on the graphics card yet: {what:?}"),
            Self::NoDevice(why) => write!(f, "no usable graphics card: {why}"),
            Self::TooLarge { needed, allowed } => {
                write!(
                    f,
                    "the scene needs a table of {needed} bytes, the card allows {allowed}"
                )
            }
            Self::Failed(why) => write!(f, "the graphics card failed: {why}"),
        }
    }
}

impl std::error::Error for GpuError {}

impl From<Unsupported> for GpuError {
    fn from(what: Unsupported) -> Self {
        Self::Unsupported(what)
    }
}

/// Which graphics card to render with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Choice {
    /// The fastest one the system offers.
    #[default]
    Fastest,
    /// The one that saves power (often built into the processor).
    Economical,
    /// The system's own rasteriser in software (tests).
    Software,
}

/// A graphics card, ready to render. It has its own device, apart from the
/// viewport's: a long render never holds up the window's queue.
#[derive(Debug)]
pub struct GpuRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    info: wgpu::AdapterInfo,
    layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    lost: Arc<AtomicBool>,
}

/// A finished render and what it took.
#[derive(Clone, Debug)]
pub struct Rendered {
    pub image: Image,
    pub timing: Timing,
}

/// Where a render's time went.
#[derive(Clone, Copy, Debug, Default)]
pub struct Timing {
    /// Turning the scene into plain rows.
    pub pack: Duration,
    /// Building the shader for the card.
    pub compile: Duration,
    /// Copying the scene to the card.
    pub upload: Duration,
    /// Tracing, and reading the picture back.
    pub trace: Duration,
    pub dispatches: u32,
    /// The longest one.
    pub longest: Duration,
}

/// The shader for scenes whose rays keep up to `stack` boxes waiting:
/// rounded up, so scenes of about the same depth share one. Never less than
/// asked for: a box without room to wait would be missing from the picture.
fn source(stack: u32) -> String {
    let stack = stack.max(1).next_multiple_of(16);
    SHADER.replace(STACK_LINE, &format!("const STACK: u32 = {stack}u;"))
}

impl GpuRenderer {
    /// The graphics card `choice`, through Vulkan or Metal if there is one,
    /// else through DirectX 12: there Windows' own shader compiler takes 15
    /// to 50 seconds for what the others build in one to three.
    ///
    /// # Errors
    ///
    /// [`GpuError::NoDevice`] when there is none that can run the shader.
    pub fn find(choice: Choice) -> Result<Self, GpuError> {
        Self::new(choice, wgpu::Backends::VULKAN | wgpu::Backends::METAL)
            .or_else(|_| Self::new(choice, wgpu::Backends::DX12))
    }

    /// The graphics card `choice` among those of `backends`.
    ///
    /// # Errors
    ///
    /// [`GpuError::NoDevice`] when there is none that can run the shader.
    pub fn new(choice: Choice, backends: wgpu::Backends) -> Result<Self, GpuError> {
        // One at a time, even if a thread that held the lock panicked.
        let _opening = OPENING.lock().unwrap_or_else(PoisonError::into_inner);
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: match choice {
                Choice::Fastest | Choice::Software => wgpu::PowerPreference::HighPerformance,
                Choice::Economical => wgpu::PowerPreference::LowPower,
            },
            force_fallback_adapter: choice == Choice::Software,
            ..Default::default()
        }))
        .map_err(|e| GpuError::NoDevice(e.to_string()))?;
        let info = adapter.get_info();
        // A card played by the processor is slower than the renderer written
        // for it, and Windows' one gets the colours wrong.
        if info.device_type == wgpu::DeviceType::Cpu && choice != Choice::Software {
            return Err(GpuError::NoDevice(format!("{} is software", info.name)));
        }
        // The default limits, with tables as large as the card allows.
        let has = adapter.limits();
        let limits = wgpu::Limits {
            max_storage_buffer_binding_size: has.max_storage_buffer_binding_size,
            max_buffer_size: has.max_buffer_size,
            ..wgpu::Limits::default()
        };
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("grid4d final render"),
            required_limits: limits,
            ..Default::default()
        }))
        .map_err(|e| GpuError::NoDevice(e.to_string()))?;
        let lost = Arc::new(AtomicBool::new(false));
        device.set_device_lost_callback({
            let lost = Arc::clone(&lost);
            move |_, _| lost.store(true, Ordering::Relaxed)
        });
        let layout = bind_group_layout(&device);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("path tracer"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        Ok(Self {
            device,
            queue,
            info,
            layout,
            pipeline_layout,
            lost,
        })
    }

    /// The card's name and what it is reached through.
    #[must_use]
    pub fn name(&self) -> String {
        format!("{} ({:?})", self.info.name, self.info.backend)
    }

    /// Renders `scene` through `camera`, every pixel with the samples
    /// `options` asks for. Cancelled through `control`, it ends within a
    /// dispatch and the picture is empty.
    ///
    /// # Errors
    ///
    /// When the scene cannot be rendered here, or the card fails; the
    /// processor can still render it.
    pub fn render(
        &self,
        scene: &RenderScene,
        camera: &RenderCamera,
        options: &RenderOptions,
        control: &RenderControl,
    ) -> Result<Rendered, GpuError> {
        let started = Instant::now();
        let packed = scene.packed(camera, options)?;
        let mut timing = Timing {
            pack: started.elapsed(),
            ..Timing::default()
        };
        let validation = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let memory = self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let result = self.run(&packed, options, control, &mut timing);
        // Popped in reverse order, whatever happened in between.
        let memory = pollster::block_on(memory.pop());
        let validation = pollster::block_on(validation.pop());
        if let Some(error) = memory.or(validation) {
            return Err(GpuError::Failed(error.to_string()));
        }
        if self.lost.load(Ordering::Relaxed) {
            return Err(GpuError::Failed("the device was lost".to_owned()));
        }
        result.map(|image| Rendered { image, timing })
    }

    fn run(
        &self,
        packed: &Packed,
        options: &RenderOptions,
        control: &RenderControl,
        timing: &mut Timing,
    ) -> Result<Image, GpuError> {
        let started = Instant::now();
        let module = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("path.wgsl"),
            source: wgpu::ShaderSource::Wgsl(source(packed.stack).into()),
        });
        let pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("path tracer"),
            layout: Some(&self.pipeline_layout),
            module: &module,
            entry_point: Some("trace"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        timing.compile = started.elapsed();

        let started = Instant::now();
        let (width, height) = options.size();
        let bytes = u64::from(width) * u64::from(height) * 16;
        let tables = [
            &packed.nodes,
            &packed.triangles,
            &packed.normals,
            &packed.objects,
            &packed.lights,
            &packed.areas,
            &packed.entries,
        ];
        let allowed = self.device.limits().max_storage_buffer_binding_size;
        let largest = tables
            .iter()
            .map(|table| u64::try_from(size_of_val(table.as_slice())).unwrap_or(u64::MAX))
            .fold(bytes, u64::max);
        if largest > allowed {
            return Err(GpuError::TooLarge {
                needed: largest,
                allowed,
            });
        }
        let globals = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: u64::try_from(size_of::<[Row; GLOBAL_ROWS + 2]>()).unwrap_or(0),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let tables = tables.map(|table| self.table(table));
        let sums = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sums"),
            size: bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let buffers = std::iter::once(&globals).chain(&tables).chain(std::iter::once(&sums));
        let entries: Vec<wgpu::BindGroupEntry<'_>> = (0u32..)
            .zip(buffers)
            .map(|(binding, buffer)| wgpu::BindGroupEntry {
                binding,
                resource: buffer.as_entire_binding(),
            })
            .collect();
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene"),
            layout: &self.layout,
            entries: &entries,
        });
        self.queue.submit([]);
        self.wait()?;
        timing.upload = started.elapsed();

        let started = Instant::now();
        let [x0, y0, x1, y1] = options.rendered();
        let total = options.samples.max(1);
        let mut pace = Pace::default();
        let mut sample = 0;
        while sample < total {
            let take = pace.samples(x1 - x0).min(total - sample);
            let mut top = y0;
            while top < y1 {
                if control.is_cancelled() {
                    return Ok(Image::new(width, height));
                }
                let bottom = top.saturating_add(pace.rows(x1 - x0, take)).min(y1);
                let batch: [Row; 2] = [[x0, top, sample, take], [x1, bottom, 0, 0]];
                let mut words = packed.globals.to_vec();
                words.extend(batch);
                self.queue.write_buffer(&globals, 0, bytemuck::cast_slice(&words));
                let mut encoder = self
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
                {
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
                    pass.set_pipeline(&pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    pass.dispatch_workgroups((x1 - x0).div_ceil(GROUP), (bottom - top).div_ceil(GROUP), 1);
                }
                let begun = Instant::now();
                self.queue.submit([encoder.finish()]);
                self.wait()?;
                let took = begun.elapsed();
                pace.learn(u64::from(x1 - x0) * u64::from(bottom - top) * u64::from(take), took);
                timing.dispatches += 1;
                timing.longest = timing.longest.max(took);
                top = bottom;
            }
            sample += take;
        }
        let image = self.read(&sums, (width, height), total)?;
        timing.trace = started.elapsed();
        Ok(image)
    }

    /// A table as a storage buffer; an empty one gets a row nobody reads (a
    /// buffer must have a size).
    fn table(&self, rows: &[Row]) -> wgpu::Buffer {
        let nothing = [[0u32; 4]; 6];
        let rows = if rows.is_empty() { &nothing[..] } else { rows };
        self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(rows),
            usage: wgpu::BufferUsages::STORAGE,
        })
    }

    /// Waits until the card has done everything asked of it.
    fn wait(&self) -> Result<(), GpuError> {
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map(|_| ())
            .map_err(|e| GpuError::Failed(e.to_string()))
    }

    /// The picture from the sums: each pixel the average of its samples.
    fn read(&self, sums: &wgpu::Buffer, (width, height): (u32, u32), samples: u32) -> Result<Image, GpuError> {
        let copy = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("picture"),
            size: sums.size(),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_buffer_to_buffer(sums, 0, &copy, 0, sums.size());
        self.queue.submit([encoder.finish()]);
        let (sender, receiver) = mpsc::channel();
        copy.map_async(wgpu::MapMode::Read, .., move |result| {
            // Nobody listens only if this render is over.
            let _ = sender.send(result);
        });
        self.wait()?;
        receiver
            .recv()
            .map_err(|e| GpuError::Failed(e.to_string()))?
            .map_err(|e| GpuError::Failed(e.to_string()))?;
        let view = copy.get_mapped_range(..).map_err(|e| GpuError::Failed(e.to_string()))?;
        let mut image = Image::new(width, height);
        // At most 4096: exact.
        let n = f32::from(u16::try_from(samples).unwrap_or(u16::MAX));
        for (pixel, sum) in image.pixels.iter_mut().zip(bytemuck::cast_slice::<u8, [f32; 4]>(&view)) {
            *pixel = sum.map(|v| v / n);
        }
        Ok(image)
    }
}

/// How much one dispatch does, found as a render goes: samples of pixels that
/// take about [`DISPATCH`].
#[derive(Clone, Copy, Debug)]
struct Pace {
    work: u64,
}

impl Default for Pace {
    /// Little at first: even a slow card has it done in time.
    fn default() -> Self {
        Self { work: 1 << 18 }
    }
}

impl Pace {
    /// Samples per pixel in a dispatch over a picture `width` pixels wide:
    /// as many as a band of one workgroup's height leaves time for.
    fn samples(self, width: u32) -> u32 {
        let band = u64::from(width.max(1)) * u64::from(GROUP);
        u32::try_from(self.work / band)
            .unwrap_or(MOST_SAMPLES)
            .clamp(1, MOST_SAMPLES)
    }

    /// Rows of pixels in a dispatch of `samples` each: whole workgroups.
    fn rows(self, width: u32, samples: u32) -> u32 {
        let band = u64::from(width.max(1)) * u64::from(GROUP) * u64::from(samples.max(1));
        let bands = u32::try_from(self.work / band).unwrap_or(u32::MAX);
        bands.max(1).saturating_mul(GROUP)
    }

    /// After a dispatch of `work` that took `took`: the next ones do as much
    /// as takes the time wanted, at most four times more or less at once (a
    /// card that was idle starts slowly).
    fn learn(&mut self, work: u64, took: Duration) {
        let wanted = u64::try_from(DISPATCH.as_micros()).unwrap_or(1);
        let took = u64::try_from(took.as_micros()).unwrap_or(u64::MAX).max(1);
        let fits = work.saturating_mul(wanted) / took;
        self.work = fits.clamp(self.work / 4, self.work.saturating_mul(4)).max(1);
    }
}

/// Binding 0 the globals, 1 – 7 the scene's tables, 8 the sums: as many
/// storage buffers as every card is sure to allow.
fn bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    let mut entries = vec![entry(0, wgpu::BufferBindingType::Uniform)];
    entries.extend((1..=7).map(|binding| entry(binding, wgpu::BufferBindingType::Storage { read_only: true })));
    entries.push(entry(8, wgpu::BufferBindingType::Storage { read_only: false }));
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("path tracer"),
        entries: &entries,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use super::*;

    #[test]
    fn shaders_validate() {
        for stack in [1, 40, 96] {
            let module =
                naga::front::wgsl::parse_str(&source(stack)).unwrap_or_else(|e| panic!("{}", e.emit_to_string(SHADER)));
            naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty())
                .validate(&module)
                .unwrap_or_else(|e| panic!("{}", e.emit_to_string(SHADER)));
        }
    }

    #[test]
    fn the_stack_follows_the_scene() {
        assert!(SHADER.contains(STACK_LINE));
        assert!(source(3).contains("const STACK: u32 = 16u;"));
        assert!(source(33).contains("const STACK: u32 = 48u;"));
        assert!(source(96).contains("const STACK: u32 = 96u;"));
        assert!(source(97).contains("const STACK: u32 = 112u;"));
    }

    #[test]
    fn dispatches_grow_to_the_time_wanted() {
        // A card that traces 100 million samples a second.
        let time = |work: u64| Duration::from_nanos(work * 10);
        let mut pace = Pace::default();
        // The first one finds the card asleep.
        pace.learn(1 << 18, Duration::from_millis(80));
        for _ in 0..10 {
            let samples = pace.samples(1280);
            let rows = pace.rows(1280, samples);
            assert_eq!(rows % GROUP, 0);
            let work = u64::from(1280 * rows * samples);
            pace.learn(work, time(work));
        }
        assert_eq!(pace.samples(1280), MOST_SAMPLES);
        let work = u64::from(1280 * pace.rows(1280, MOST_SAMPLES) * MOST_SAMPLES);
        let took = time(work);
        assert!(took <= DISPATCH && took * 2 > DISPATCH, "{took:?}");
        // A scene a thousand times slower: a sample of one band at a time.
        for _ in 0..10 {
            let samples = pace.samples(1280);
            let work = u64::from(1280 * pace.rows(1280, samples) * samples);
            pace.learn(work, time(work * 1000));
        }
        assert_eq!((pace.samples(1280), pace.rows(1280, 1)), (1, GROUP));
    }

    /// The shader's structs are as long as the rows packed for them.
    #[test]
    fn struct_sizes_match_the_rows() {
        let module = naga::front::wgsl::parse_str(SHADER).unwrap();
        let rows = |name: &str| {
            module
                .types
                .iter()
                .find(|(_, ty)| ty.name.as_deref() == Some(name))
                .map(|(_, ty)| match ty.inner {
                    naga::TypeInner::Struct { span, .. } => span / 16,
                    _ => 0,
                })
        };
        assert_eq!(rows("Globals"), Some(u32::try_from(GLOBAL_ROWS + 2).unwrap()));
        for (name, expected) in [
            ("Pair", 4),
            ("Triangle", 3),
            ("Normals", 3),
            ("Object", 4),
            ("Light", 4),
            ("Area", 6),
            ("Entry", 1),
        ] {
            assert_eq!(rows(name), Some(expected), "{name}");
        }
    }
}
