//! # grid4d-raytrace-gpu
//!
//! Grid4D's final renderer on the graphics card: the path tracer of
//! `grid4d-raytrace` as a wgpu compute shader (see
//! `docs/reference/render-gpu.md`).
//!
//! ```text
//!  RenderScene ──packed(camera, options)──▶ Packed ──GpuRenderer::frame──▶ Frame ──▶ Progressive
//!  (grid4d-raytrace: triangles,            (plain                          (path.wgsl,   (the processor's:
//!   hierarchy, surfaces, lights)            rows)                           short         adaptive decisions,
//!                                                                           dispatches)   picture, passes)
//! ```
//!
//! It follows the same paths with the same random numbers as the processor,
//! which stays the reference and the fallback: what has no packed form yet
//! ([`Unsupported`]) is rendered there. A shader is trusted only after it has
//! rendered a few small scenes as the processor does ([`proof`]).

use std::{
    collections::HashMap,
    ops::Range,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak, mpsc},
    time::{Duration, Instant},
};

use grid4d_raytrace::{
    FirstHits, Image, Picture, Progressive, RenderCamera, RenderControl, RenderOptions, RenderScene, Texels,
    pack::{GLOBAL_ROWS, Packed, Row, Unsupported},
    proof::{self, Apart},
};
use grid4d_scene::{Pass, Passes};
use half::slice::HalfFloatSliceExt as _;
use wgpu::util::DeviceExt as _;

/// The shader; its `STACK` is set to what a scene needs (see [`source`]).
const SHADER: &str = include_str!("path.wgsl");
/// The line of the shader that sets it.
const STACK_LINE: &str = "const STACK: u32 = 64u;";
/// The line that says whether triangles move.
const MOVING_LINE: &str = "const MOVING: bool = false;";
/// Pixels in a workgroup: 8 × 8 of the picture.
const GROUP: u32 = 64;
/// The most workgroups in a dispatch every card is sure to allow.
const MOST_GROUPS: u32 = 65_535;
/// Pixels that keep a card busy: fewer get more samples at once instead.
const BATCH: u32 = 160 * GROUP;
/// Neighbouring pixels that stay together in the order they are rendered in: 64
/// workgroups. Smaller pieces keep the dispatches more alike, larger ones are a
/// little faster.
const PIECE: usize = 64 * 64;
/// Where a part of the pixels' buffer starts that is not there.
const NONE: u32 = u32::MAX;
/// How long one dispatch should keep the card busy. The desktop is drawn in
/// between, and Windows resets a card that does not answer for 2 seconds.
const DISPATCH: Duration = Duration::from_millis(60);
/// The most samples per pixel in one dispatch of [`BATCH`] pixels or more.
/// Many at once over a narrow band beat few over the whole picture: fewer
/// waits for the longest path.
const MOST_SAMPLES: u32 = 16;
/// Bytes of pictures on their way to the card at once.
const PARCEL: usize = 64 << 20;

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
    /// The scene and the picture do not fit in the card's free memory.
    OutOfMemory,
    /// The card or its driver failed: reset or unplugged.
    Failed(String),
    /// The card renders the trial scene wrong (its driver builds the shader
    /// wrong): none of its pictures can be trusted.
    Wrong(String),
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
            Self::OutOfMemory => write!(f, "the scene does not fit in the graphics card's memory"),
            Self::Failed(why) => write!(f, "the graphics card failed: {why}"),
            Self::Wrong(how) => write!(f, "the graphics card renders wrong: {how}"),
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
pub struct GpuRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    info: wgpu::AdapterInfo,
    layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    /// What went wrong outside a render's own checks (a reset, unplugged).
    failure: Arc<Mutex<Option<String>>>,
    trials: Vec<Trial>,
    /// The shaders built so far, each proven, by their `STACK` and whether
    /// they are for triangles that move.
    shaders: Mutex<HashMap<(u32, bool), wgpu::ComputePipeline>>,
    /// The pictures of the last frame, for the next one.
    album: Mutex<Option<Album>>,
}

/// Pictures on the card.
struct Album {
    pictures: Vec<Weak<Picture>>,
    texels: wgpu::Buffer,
}

impl Album {
    /// Whether it holds just `pictures`, in this order.
    fn holds(&self, pictures: &[Arc<Picture>]) -> bool {
        let mut pairs = self.pictures.iter().zip(pictures);
        self.pictures.len() == pictures.len() && pairs.all(|(own, picture)| own.as_ptr() == Arc::as_ptr(picture))
    }
}

impl std::fmt::Debug for GpuRenderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("GpuRenderer")
            .field(&self.name())
            .field(&self.backend())
            .finish()
    }
}

/// A trial scene and how the processor renders it.
struct Trial {
    packed: Packed,
    options: RenderOptions,
    /// Without samples yet. It gathers everything a card adds up: the light,
    /// half of it, and what is met first.
    empty: Progressive,
    expected: Image,
}

impl Trial {
    fn new((scene, camera, options): (RenderScene, RenderCamera, RenderOptions)) -> Result<Self, Unsupported> {
        let mut passes = Passes::NONE;
        for pass in [Pass::Depth, Pass::Normal, Pass::Albedo] {
            passes.set(pass, true);
        }
        let empty = Progressive::with_passes(&options, passes, &scene);
        let mut picture = empty.clone();
        picture.add_samples(&scene, &camera, &options, u32::MAX, &RenderControl::default());
        Ok(Self {
            packed: scene.packed(&camera, &options)?,
            options,
            empty,
            expected: picture.image(),
        })
    }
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
    /// Building the shader for the card and trying it, the first time.
    pub compile: Duration,
    /// Copying the scene to the card.
    pub upload: Duration,
    /// The bytes of pictures among it: none if they were there already.
    pub pictures: u64,
    /// Tracing, and reading the picture back.
    pub trace: Duration,
    pub dispatches: u32,
    /// The longest one.
    pub longest: Duration,
}

/// The room for waiting boxes a shader gets for scenes that need `stack`:
/// rounded up, so scenes of about the same depth share one. Never less than
/// asked for: a box without room to wait would be missing from the picture.
fn rounded(stack: u32) -> u32 {
    stack.max(1).next_multiple_of(16)
}

/// The shader with room for `stack` boxes, for triangles that move or for none.
fn source(stack: u32, moving: bool) -> String {
    SHADER
        .replace(STACK_LINE, &format!("const STACK: u32 = {stack}u;"))
        .replace(MOVING_LINE, &format!("const MOVING: bool = {moving};"))
}

/// The bytes of `rows` rows.
fn row_bytes(rows: u32) -> u64 {
    u64::from(rows) * 16
}

/// The bytes of the texels of `pictures`.
fn picture_bytes(pictures: &[Arc<Picture>]) -> u64 {
    pictures.iter().map(|picture| picture.words() * 4).sum()
}

fn failed(error: impl std::fmt::Display) -> GpuError {
    GpuError::Failed(error.to_string())
}

impl GpuRenderer {
    /// The graphics card `choice`, through Vulkan or Metal if there is one,
    /// else through DirectX 12: there Windows' own shader compiler takes a
    /// minute or more for what the others build in one to three seconds.
    ///
    /// # Errors
    ///
    /// [`GpuError::NoDevice`] when there is none that can run the shader.
    pub fn find(choice: Choice) -> Result<Arc<Self>, GpuError> {
        Self::new(choice, wgpu::Backends::VULKAN | wgpu::Backends::METAL)
            .or_else(|_| Self::new(choice, wgpu::Backends::DX12))
    }

    /// The graphics card `choice` among those of `backends`.
    ///
    /// # Errors
    ///
    /// [`GpuError::NoDevice`] when there is none that can run the shader.
    pub fn new(choice: Choice, backends: wgpu::Backends) -> Result<Arc<Self>, GpuError> {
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
        // The first failure counts; those after it come from it.
        let failure = Arc::new(Mutex::new(None));
        let note = |failure: &Mutex<Option<String>>, why: String| {
            let mut failure = failure.lock().unwrap_or_else(PoisonError::into_inner);
            failure.get_or_insert(why);
        };
        device.set_device_lost_callback({
            let failure = Arc::clone(&failure);
            move |_, why| note(&failure, format!("the device was lost: {why}"))
        });
        // Without this wgpu would panic.
        device.on_uncaptured_error(Arc::new({
            let failure = Arc::clone(&failure);
            move |error: wgpu::Error| note(&failure, error.to_string())
        }));
        let layout = bind_group_layout(&device);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("path tracer"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        Ok(Arc::new(Self {
            device,
            queue,
            info,
            layout,
            pipeline_layout,
            failure,
            trials: proof::scenes().into_iter().map(Trial::new).collect::<Result<_, _>>()?,
            shaders: Mutex::default(),
            album: Mutex::default(),
        }))
    }

    /// The card's name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.info.name
    }

    /// What it is reached through: Vulkan, Metal or Dx12.
    #[must_use]
    pub fn backend(&self) -> String {
        format!("{:?}", self.info.backend)
    }

    /// Renders `scene` through `camera`, all the samples `options` asks for.
    /// Cancelled through `control`, it ends within a dispatch and the picture
    /// lacks samples.
    ///
    /// # Errors
    ///
    /// When the scene cannot be rendered here, or the card fails; the
    /// processor can still render it.
    pub fn render(
        self: &Arc<Self>,
        scene: &RenderScene,
        camera: &RenderCamera,
        options: &RenderOptions,
        control: &RenderControl,
    ) -> Result<Rendered, GpuError> {
        let mut picture = Progressive::new(options);
        let mut frame = self.frame(scene, camera, options, &picture)?;
        frame.add_samples(&mut picture, options, u32::MAX, control)?;
        Ok(Rendered {
            image: picture.image(),
            timing: frame.timing,
        })
    }

    /// Copies `scene` to the card, to add samples of it to `picture`. The
    /// first scene of its depth waits for the shader to be built and tried.
    ///
    /// # Errors
    ///
    /// When the scene, or what `picture` gathers, cannot be rendered here, or
    /// the card fails; the processor can still render it.
    pub fn frame(
        self: &Arc<Self>,
        scene: &RenderScene,
        camera: &RenderCamera,
        options: &RenderOptions,
        picture: &Progressive,
    ) -> Result<Frame, GpuError> {
        if !picture.needs_firsts_only() {
            return Err(Unsupported::Passes.into());
        }
        let started = Instant::now();
        let packed = scene.packed(camera, options)?;
        let pack = started.elapsed();
        let started = Instant::now();
        let shader = self.shader(packed.stack, packed.moving)?;
        let compile = started.elapsed();
        let started = Instant::now();
        let loaded = self.guarded(|| {
            self.fits(&packed, options, picture)?;
            let (texels, copied) = self.kept(&packed.pictures)?;
            Ok((self.load(shader, &packed, &texels, options, picture)?, copied))
        });
        if loaded.is_err() {
            // What the card had no room for is not there either.
            self.rest();
        }
        let (mut frame, pictures) = loaded?;
        frame.timing = Timing {
            pack,
            compile,
            upload: started.elapsed(),
            pictures,
            ..Timing::default()
        };
        Ok(frame)
    }

    /// Gives back what is kept on the card from one frame to the next, the
    /// pictures: for when a render is over.
    pub fn rest(&self) {
        *self.album() = None;
        // The memory is free once the card has been asked about it.
        let _ = self.device.poll(wgpu::PollType::Poll);
    }

    fn album(&self) -> MutexGuard<'_, Option<Album>> {
        self.album.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `pictures` on the card — those of the frame before, if they are the
    /// same — and how many bytes had to be copied.
    fn kept(&self, pictures: &[Arc<Picture>]) -> Result<(wgpu::Buffer, u64), GpuError> {
        let mut album = self.album();
        if let Some(album) = album.as_ref().filter(|album| album.holds(pictures)) {
            return Ok((album.texels.clone(), 0));
        }
        // Make room first.
        *album = None;
        self.wait()?;
        let texels = self.copied(pictures)?;
        *album = Some(Album {
            pictures: pictures.iter().map(Arc::downgrade).collect(),
            texels: texels.clone(),
        });
        Ok((texels, picture_bytes(pictures)))
    }

    /// The texels of `pictures`, one after the other, copied to the card.
    fn copied(&self, pictures: &[Arc<Picture>]) -> Result<wgpu::Buffer, GpuError> {
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pictures"),
            // A buffer must have a size.
            size: picture_bytes(pictures).max(16),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut offset = 0;
        for picture in pictures {
            let bytes: &[u8] = match picture.texels() {
                Texels::Srgb8(bytes) | Texels::Linear8(bytes) => bytes,
                Texels::Half(values) => bytemuck::cast_slice(values.reinterpret_cast()),
            };
            for parcel in bytes.chunks(PARCEL) {
                self.queue.write_buffer(&buffer, offset, parcel);
                offset += u64::try_from(parcel.len()).unwrap_or(u64::MAX);
                // Each waits in memory of its own until it is there.
                self.queue.submit([]);
                self.wait()?;
            }
        }
        Ok(buffer)
    }

    /// Whether the card has buffers as large as the scene's tables and the
    /// picture's sums.
    fn fits(&self, packed: &Packed, options: &RenderOptions, picture: &Progressive) -> Result<(), GpuError> {
        let limits = self.device.limits();
        let allowed = limits.max_storage_buffer_binding_size.min(limits.max_buffer_size);
        let bytes = |rows: usize| u64::try_from(rows).unwrap_or(u64::MAX).saturating_mul(16);
        let lamps = packed.lights.len() + packed.areas.len() + packed.entries.len();
        let tables = [
            packed.nodes.len(),
            packed.triangles.len(),
            packed.normals.len(),
            packed.objects.len(),
            lamps,
            packed.details.len(),
        ];
        let needed = tables
            .into_iter()
            .map(bytes)
            .chain([picture_bytes(&packed.pictures)])
            .fold(row_bytes(Parts::new(options, picture).rows), u64::max);
        if needed > allowed {
            return Err(GpuError::TooLarge { needed, allowed });
        }
        Ok(())
    }

    /// The shader for scenes that need `stack`, with triangles that move or
    /// without: built and tried once.
    fn shader(self: &Arc<Self>, stack: u32, moving: bool) -> Result<wgpu::ComputePipeline, GpuError> {
        // Deep enough for the trial scenes too.
        let deepest = self.trials.iter().map(|trial| trial.packed.stack).fold(stack, u32::max);
        let stack = rounded(deepest);
        let mut shaders = self.shaders.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(shader) = shaders.get(&(stack, moving)) {
            return Ok(shader.clone());
        }
        let shader = self.guarded(|| {
            let module = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("path.wgsl"),
                source: wgpu::ShaderSource::Wgsl(source(stack, moving).into()),
            });
            Ok(self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("path tracer"),
                layout: Some(&self.pipeline_layout),
                module: &module,
                entry_point: Some("trace"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                cache: None,
            }))
        })?;
        // One made for triangles that move renders the others as well.
        for (number, trial) in (1..)
            .zip(&self.trials)
            .filter(|(_, trial)| moving || !trial.packed.moving)
        {
            let apart = self.tried(shader.clone(), trial)?;
            if !apart.is_rounding() {
                return Err(GpuError::Wrong(format!(
                    "{:.2} % of the pixels of trial scene {number} are off, {:+.3} % brighter, {:.2} % of a pass",
                    apart.off * 100.0,
                    apart.brighter * 100.0,
                    apart.passes * 100.0
                )));
            }
        }
        shaders.insert((stack, moving), shader.clone());
        Ok(shader)
    }

    /// How far `trial` rendered with `shader` is from what it should be.
    fn tried(self: &Arc<Self>, shader: wgpu::ComputePipeline, trial: &Trial) -> Result<Apart, GpuError> {
        let options = &trial.options;
        let mut picture = trial.empty.clone();
        let packed = &trial.packed;
        let mut frame = self.guarded(|| {
            let texels = self.copied(&packed.pictures)?;
            self.load(shader, packed, &texels, options, &picture)
        })?;
        frame.add_samples(&mut picture, options, u32::MAX, &RenderControl::default())?;
        Ok(Apart::of(&picture.image(), &trial.expected))
    }

    /// What `work` asks of the card, and what the card says about it.
    fn guarded<T>(&self, work: impl FnOnce() -> Result<T, GpuError>) -> Result<T, GpuError> {
        let validation = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let memory = self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let result = work();
        // Popped in reverse order, whatever happened in between.
        let memory = pollster::block_on(memory.pop());
        let validation = pollster::block_on(validation.pop());
        if memory.is_some() {
            return Err(GpuError::OutOfMemory);
        }
        if let Some(error) = validation {
            return Err(failed(error));
        }
        let failure = self.failure.lock().unwrap_or_else(PoisonError::into_inner);
        match &*failure {
            Some(why) => Err(GpuError::Failed(why.clone())),
            None => result,
        }
    }

    /// The scene's tables and room for every pixel's sums on the card, beside
    /// its pictures.
    fn load(
        self: &Arc<Self>,
        shader: wgpu::ComputePipeline,
        packed: &Packed,
        texels: &wgpu::Buffer,
        options: &RenderOptions,
        picture: &Progressive,
    ) -> Result<Frame, GpuError> {
        // The lights' tables are read seldom: they share a buffer.
        let lamps = [&packed.lights[..], &packed.areas, &packed.entries].concat();
        let tables = [
            &packed.nodes,
            &packed.triangles,
            &packed.normals,
            &packed.objects,
            &lamps,
            &packed.details,
        ];
        let parts = Parts::new(options, picture);
        let buffer = |label, size, usage| {
            self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let globals = buffer(
            "globals",
            u64::try_from(size_of::<[Row; GLOBAL_ROWS + 2]>()).unwrap_or(0),
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        );
        let tables = tables.map(|table| self.table(table));
        let pixels = buffer(
            "pixels",
            row_bytes(parts.rows),
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
        );
        let copy = buffer(
            "picture",
            row_bytes(parts.list),
            wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        );
        let buffers = std::iter::once(&globals).chain(&tables).chain([texels, &pixels]);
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
        Ok(Frame {
            card: Arc::clone(self),
            shader,
            bind_group,
            globals,
            rows: packed.globals,
            pixels,
            copy,
            parts,
            listed: None,
            pace: Pace::default(),
            timing: Timing::default(),
        })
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
            .map_err(failed)
    }
}

/// Where the parts of the pixels' buffer start, in rows (see `path.wgsl`);
/// the sums come first.
#[derive(Clone, Copy, Debug)]
struct Parts {
    halves: Option<u32>,
    firsts: Option<u32>,
    list: u32,
    /// All of them.
    rows: u32,
}

impl Parts {
    fn new(options: &RenderOptions, picture: &Progressive) -> Self {
        let (width, height) = options.size();
        // At most 16384 × 16384: four rows each and the list fit.
        let count = width * height;
        let mut rows = count;
        let mut take = |wanted: bool, each: u32| {
            wanted.then(|| {
                let start = rows;
                rows += count * each;
                start
            })
        };
        let halves = take(picture.wants_halves(), 1);
        let firsts = take(picture.wants_firsts(), 2);
        let list = rows;
        Self {
            halves,
            firsts,
            list,
            rows: list + count.div_ceil(4),
        }
    }
}

/// A frame being rendered: its scene and its pixels' sums on the card.
pub struct Frame {
    card: Arc<GpuRenderer>,
    shader: wgpu::ComputePipeline,
    bind_group: wgpu::BindGroup,
    globals: wgpu::Buffer,
    /// What every dispatch shares of them.
    rows: [Row; GLOBAL_ROWS],
    pixels: wgpu::Buffer,
    /// The sums on their way back.
    copy: wgpu::Buffer,
    parts: Parts,
    /// How many pixels the list on the card has; `None`: no list yet.
    listed: Option<usize>,
    pace: Pace,
    timing: Timing,
}

impl std::fmt::Debug for Frame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Frame")
            .field("timing", &self.timing)
            .finish_non_exhaustive()
    }
}

impl Frame {
    /// Adds up to `count` samples per pixel to `picture`, the one the frame
    /// was made for, as [`Progressive::add_samples`] does on the processor:
    /// `false` if `control` was cancelled first, and the picture must be
    /// dropped.
    ///
    /// # Errors
    ///
    /// When the card fails; the picture then lacks samples and must be dropped.
    pub fn add_samples(
        &mut self,
        picture: &mut Progressive,
        options: &RenderOptions,
        count: u32,
        control: &RenderControl,
    ) -> Result<bool, GpuError> {
        let started = Instant::now();
        let card = Arc::clone(&self.card);
        let added = card.guarded(|| {
            picture.add_samples_elsewhere(options, count, control, |picture, range| {
                Ok(self.trace(picture, range, control)? && self.read(picture)?)
            })
        });
        self.timing.trace += started.elapsed();
        added
    }

    #[must_use]
    pub fn timing(&self) -> Timing {
        self.timing
    }

    /// Traces samples `range` of the pixels still sampled, in dispatches short
    /// enough to stop between them.
    fn trace(&mut self, picture: &Progressive, range: Range<u32>, control: &RenderControl) -> Result<bool, GpuError> {
        let card = Arc::clone(&self.card);
        // Adaptive sampling only ever takes pixels off the list.
        if self.listed != Some(picture.sampled_count()) {
            let list = mixed(&picture.sampled());
            card.queue
                .write_buffer(&self.pixels, row_bytes(self.parts.list), bytemuck::cast_slice(&list));
            self.listed = Some(list.len());
        }
        let pixels = u32::try_from(picture.sampled_count()).unwrap_or(u32::MAX);
        let mut sample = range.start;
        while sample < range.end {
            let take = self.pace.samples(pixels).min(range.end - sample);
            let mut first = 0;
            while first < pixels {
                if control.is_cancelled() {
                    return Ok(false);
                }
                let count = self.pace.pixels(take).min(pixels - first);
                let mut rows = self.rows.to_vec();
                rows.push([first, count, sample, take]);
                rows.push([
                    self.parts.halves.unwrap_or(NONE),
                    self.parts.firsts.unwrap_or(NONE),
                    self.parts.list,
                    0,
                ]);
                card.queue.write_buffer(&self.globals, 0, bytemuck::cast_slice(&rows));
                let mut encoder = card
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
                {
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
                    pass.set_pipeline(&self.shader);
                    pass.set_bind_group(0, &self.bind_group, &[]);
                    pass.dispatch_workgroups(count.div_ceil(GROUP), 1, 1);
                }
                let begun = Instant::now();
                card.queue.submit([encoder.finish()]);
                card.wait()?;
                let took = begun.elapsed();
                let work = u64::from(count) * u64::from(take);
                self.pace.learn(work, took);
                control.advance(work);
                self.timing.dispatches += 1;
                self.timing.longest = self.timing.longest.max(took);
                first += count;
            }
            sample += take;
        }
        Ok(true)
    }

    /// Hands the sums over to `picture`.
    fn read(&self, picture: &mut Progressive) -> Result<bool, GpuError> {
        let card = &self.card;
        let mut encoder = card
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_buffer_to_buffer(&self.pixels, 0, &self.copy, 0, self.copy.size());
        card.queue.submit([encoder.finish()]);
        let (sender, receiver) = mpsc::channel();
        self.copy.map_async(wgpu::MapMode::Read, .., move |result| {
            // Nobody listens only if this render is over.
            let _ = sender.send(result);
        });
        card.wait()?;
        receiver.recv().map_err(failed)?.map_err(failed)?;
        {
            let view = self.copy.get_mapped_range(..).map_err(failed)?;
            let part = |start: Option<u32>| {
                let start = start.and_then(|rows| usize::try_from(row_bytes(rows)).ok());
                start.and_then(|start| view.get(start..)).unwrap_or(&[])
            };
            // Each takes as many as there are pixels, from its part's start.
            picture.set_sums(whole(part(Some(0))));
            picture.set_halves(whole(part(self.parts.halves)));
            picture.set_firsts(whole::<FirstHits>(part(self.parts.firsts)));
        }
        self.copy.unmap();
        Ok(true)
    }
}

/// `bytes` as values, as many as are whole.
fn whole<T: bytemuck::Pod>(bytes: &[u8]) -> &[T] {
    let end = bytes.len() - bytes.len() % size_of::<T>();
    // Nothing at all lies anywhere, not where a value could.
    if end == 0 {
        &[]
    } else {
        bytemuck::cast_slice(&bytes[..end])
    }
}

/// The pixels of `list` in another order: pieces from all over the picture
/// follow each other. In their own order, a dispatch over nothing but sky would
/// teach [`Pace`] to do so much at once that the next one, over nothing but
/// glass, could take a hundred times as long.
fn mixed(list: &[u32]) -> Vec<u32> {
    let pieces = list.len() / PIECE;
    // Steps of about the golden section spread any few that follow each other
    // evenly; without a common divisor they come by every piece once.
    let mut step = (pieces * 618 / 1000).max(1);
    while common_divisor(step, pieces) > 1 {
        step += 1;
    }
    let whole = (0..pieces).flat_map(|k| {
        let first = k * step % pieces * PIECE;
        &list[first..first + PIECE]
    });
    // The rest comes last: it would push others off their workgroups.
    whole.chain(&list[pieces * PIECE..]).copied().collect()
}

fn common_divisor(a: usize, b: usize) -> usize {
    if b == 0 { a } else { common_divisor(b, a % b) }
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
    /// Samples per pixel in a dispatch while `pixels` are sampled: as many as
    /// [`BATCH`] of them leave time for.
    fn samples(self, pixels: u32) -> u32 {
        let batch = pixels.clamp(1, BATCH);
        let most = MOST_SAMPLES * (BATCH / batch).min(16);
        u32::try_from(self.work / u64::from(batch))
            .unwrap_or(most)
            .clamp(1, most)
    }

    /// Pixels in a dispatch of `samples` each: whole workgroups.
    fn pixels(self, samples: u32) -> u32 {
        let groups = self.work / (u64::from(GROUP) * u64::from(samples.max(1)));
        u32::try_from(groups).unwrap_or(MOST_GROUPS).clamp(1, MOST_GROUPS) * GROUP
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

/// Binding 0 the globals, 1 – 7 the scene's tables, 8 the pixels: as many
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
        for (stack, moving) in [(16, false), (48, true), (96, false)] {
            let source = source(stack, moving);
            let module =
                naga::front::wgsl::parse_str(&source).unwrap_or_else(|e| panic!("{}", e.emit_to_string(&source)));
            // Half floats in pictures: every card through Vulkan, Metal and
            // DirectX 12 reads them.
            let needed = naga::valid::Capabilities::SHADER_FLOAT16_IN_FLOAT32;
            naga::valid::Validator::new(naga::valid::ValidationFlags::all(), needed)
                .validate(&module)
                .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&source)));
        }
    }

    #[test]
    fn the_shader_follows_the_scene() {
        assert!(SHADER.contains(STACK_LINE) && SHADER.contains(MOVING_LINE));
        assert_eq!([3, 33, 96, 97].map(rounded), [16, 48, 96, 112]);
        assert!(source(112, false).contains("const STACK: u32 = 112u;"));
        assert!(source(16, true).contains("const MOVING: bool = true;") && source(16, false).contains(MOVING_LINE));
    }

    #[test]
    fn dispatches_grow_to_the_time_wanted() {
        // A card that traces 100 million samples a second.
        let time = |work: u64| Duration::from_nanos(work * 10);
        let mut pace = Pace::default();
        // The first one finds the card asleep.
        pace.learn(1 << 18, Duration::from_millis(80));
        let all = 1280 * 720;
        for _ in 0..10 {
            let samples = pace.samples(all);
            let pixels = pace.pixels(samples);
            assert_eq!(pixels % GROUP, 0);
            let work = u64::from(pixels) * u64::from(samples);
            pace.learn(work, time(work));
        }
        assert_eq!(pace.samples(all), MOST_SAMPLES);
        let took = time(u64::from(pace.pixels(MOST_SAMPLES)) * u64::from(MOST_SAMPLES));
        assert!(took <= DISPATCH && took * 2 > DISPATCH, "{took:?}");
        // The last few noisy pixels get more samples at once.
        assert_eq!(pace.samples(BATCH / 4), MOST_SAMPLES * 4);
        assert_eq!(pace.samples(1), MOST_SAMPLES * 16);
        // A scene ten thousand times slower: a workgroup's samples one at a time.
        for _ in 0..10 {
            let samples = pace.samples(all);
            let work = u64::from(pace.pixels(samples)) * u64::from(samples);
            pace.learn(work, time(work * 10_000));
        }
        assert_eq!((pace.samples(all), pace.pixels(1)), (1, GROUP * 9));
        // However fast: no more workgroups than every card takes.
        pace.work = u64::MAX;
        assert_eq!(pace.pixels(1), MOST_GROUPS * GROUP);
    }

    #[test]
    fn every_dispatch_gets_pixels_from_all_over_the_picture() {
        for n in [0, 1, PIECE - 1, PIECE, PIECE * 2 + 5, 1280 * 720, 3840 * 2160 + 77] {
            let list: Vec<u32> = (0..u32::try_from(n).unwrap()).collect();
            let order = mixed(&list);
            // Workgroups stay whole, but for the last.
            for pixels in order.as_chunks::<64>().0 {
                assert!(pixels.windows(2).all(|pair| pair[1] == pair[0] + 1), "{n}");
            }
            // A run of 8 pieces reaches every quarter.
            for run in order[..n / PIECE * PIECE].as_chunks::<{ PIECE * 8 }>().0 {
                let mut quarters: Vec<usize> = run
                    .iter()
                    .step_by(PIECE)
                    .map(|&i| usize::try_from(i).unwrap() * 4 / n)
                    .collect();
                quarters.sort_unstable();
                quarters.dedup();
                assert_eq!(quarters.len(), 4, "{n}");
            }
            let mut sorted = order;
            sorted.sort_unstable();
            assert_eq!(sorted, list, "{n}");
        }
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
        for (name, expected) in [("Pair", 4), ("Triangle", 3), ("Normals", 3), ("Object", 5)] {
            assert_eq!(rows(name), Some(expected), "{name}");
        }
    }
}
