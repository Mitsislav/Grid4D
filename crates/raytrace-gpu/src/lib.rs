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
//! which stays the reference and the fallback: what is too large for the card
//! is rendered there. A shader is trusted only after it has rendered a few
//! small scenes as the processor does ([`proof`]).

use std::{
    collections::HashMap,
    ops::Range,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak, mpsc},
    time::{Duration, Instant},
};

use grid4d_raytrace::{
    Image, PassSums, Picture, Progressive, RenderCamera, RenderControl, RenderOptions, RenderScene, Texels,
    pack::{GLOBAL_ROWS, NONE, Origin, Packed, Row, Same},
    proof::{self, Apart},
};
use grid4d_scene::{Pass, Passes};
use half::slice::HalfFloatSliceExt as _;
use wgpu::util::DeviceExt as _;

/// The shader; a few of its constants are set to what a scene needs (see
/// [`Kind`]).
const SHADER: &str = include_str!("path.wgsl");
/// The lines of the shader that say how many boxes may wait, whether triangles
/// move, whether light is scattered inside objects and whether it is added up by
/// where it comes from.
const STACK_LINE: &str = "const STACK: u32 = 64u;";
const MOVING_LINE: &str = "const MOVING: bool = false;";
const SCATTERING_LINE: &str = "const SCATTERING: bool = false;";
const SPLIT_LINE: &str = "const SPLIT: bool = false;";
/// The rows of the shader's globals after the scene's: this dispatch, and
/// where the parts of the pixels are.
const OWN_ROWS: usize = 6;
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
/// How long one dispatch should keep the card busy, unless a frame is told
/// otherwise ([`Frame::answer_within`]). The desktop is drawn in between, and
/// Windows resets a card that does not answer for 2 seconds.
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
    /// The shaders built so far, each proven.
    shaders: Mutex<HashMap<Kind, wgpu::ComputePipeline>>,
    /// The pictures of the last frame, for the next one.
    album: Mutex<Option<Album>>,
}

/// What a shader is built for. What it need not ask for costs nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Kind {
    /// The boxes that may wait while a ray crosses the hierarchy.
    stack: u32,
    /// Triangles that move.
    moving: bool,
    /// Light scattered inside objects.
    scattering: bool,
    /// Passes with the light by where it comes from.
    split: bool,
}

impl Kind {
    /// What `packed` needs for a picture with `passes`.
    fn of(packed: &Packed, passes: Option<PassSums>) -> Self {
        Self {
            stack: rounded(packed.stack),
            moving: packed.moving,
            scattering: packed.scattering,
            split: passes.is_some_and(|passes| passes.splits_light),
        }
    }

    /// Whether such a shader renders `packed` too.
    fn renders(self, packed: &Packed) -> bool {
        self.stack >= packed.stack && (self.moving || !packed.moving) && (self.scattering || !packed.scattering)
    }

    /// The shader's text.
    fn source(self) -> String {
        [
            (STACK_LINE, format!("const STACK: u32 = {}u;", self.stack)),
            (MOVING_LINE, format!("const MOVING: bool = {};", self.moving)),
            (
                SCATTERING_LINE,
                format!("const SCATTERING: bool = {};", self.scattering),
            ),
            (SPLIT_LINE, format!("const SPLIT: bool = {};", self.split)),
        ]
        .iter()
        .fold(SHADER.to_owned(), |text, (line, own)| text.replace(line, own))
    }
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
    /// Without samples yet, for a shader that splits the light and for one that
    /// does not: they gather everything it adds up.
    empty: [Progressive; 2],
    /// With all passes.
    expected: Image,
}

impl Trial {
    fn new((scene, camera, options): (RenderScene, RenderCamera, RenderOptions)) -> Self {
        let all: Passes = Pass::ALL.into_iter().collect();
        let splits = |pass| pass == Pass::LightGroups || Pass::LIGHTING.contains(&pass);
        let data = all.iter().filter(|&pass| !splits(pass)).collect();
        let empty = [all, data].map(|passes| Progressive::with_passes(&options, passes, &scene));
        let mut picture = empty[0].clone();
        picture.add_samples(&scene, &camera, &options, u32::MAX, &RenderControl::default());
        Self {
            packed: scene.packed(&camera, &options),
            options,
            empty,
            expected: picture.image(),
        }
    }

    /// How far `got`, which may lack passes, is from what it should be.
    fn apart(&self, got: &Image) -> Apart {
        let mut expected = self.expected.clone();
        expected
            .passes
            .retain(|pass| got.passes.iter().any(|own| own.name == pass.name));
        Apart::of(got, &expected)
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
    /// The bytes of the scene's tables among it, beside the lights: none if
    /// they were there already ([`Frame::next`]).
    pub tables: u64,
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

/// What the scene's tables are for: the shader reads them, and the next
/// frame's may take rows from them.
const TABLE: wgpu::BufferUsages = wgpu::BufferUsages::STORAGE
    .union(wgpu::BufferUsages::COPY_SRC)
    .union(wgpu::BufferUsages::COPY_DST);

/// The bytes of a table.
fn table_bytes(rows: &[Row]) -> u64 {
    u64::try_from(size_of_val(rows)).unwrap_or(u64::MAX)
}

/// The bytes of `rows` rows.
fn row_bytes(rows: u64) -> u64 {
    rows.saturating_mul(16)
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
            trials: proof::scenes().into_iter().map(Trial::new).collect(),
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
    /// When the scene is too large for the card, or the card fails; the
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
    /// When the scene or the picture is too large for the card, or the card
    /// fails; the processor can still render it.
    pub fn frame(
        self: &Arc<Self>,
        scene: &RenderScene,
        camera: &RenderCamera,
        options: &RenderOptions,
        picture: &Progressive,
    ) -> Result<Frame, GpuError> {
        self.start(None, scene, camera, options, picture)
    }

    /// [`Self::frame`], keeping what `earlier` has on the card that is the same.
    fn start(
        self: &Arc<Self>,
        earlier: Option<Frame>,
        scene: &RenderScene,
        camera: &RenderCamera,
        options: &RenderOptions,
        picture: &Progressive,
    ) -> Result<Frame, GpuError> {
        let started = Instant::now();
        let (packed, origin) = scene.packed_after(camera, options, earlier.as_ref().map(|frame| &frame.origin));
        let pack = started.elapsed();
        let started = Instant::now();
        let shader = self.shader(Kind::of(&packed, picture.pass_sums()))?;
        let compile = started.elapsed();
        let started = Instant::now();
        let loaded = self.guarded(|| {
            // What the new frame does not need makes room first.
            let parts = Parts::new(options, picture);
            let mut left = earlier.map_or_else(Left::default, |frame| frame.leave(packed.same, parts));
            self.device.poll(wgpu::PollType::Poll).map_err(failed)?;
            self.fits(&packed, options, picture)?;
            let (texels, copied) = match left.texels.take() {
                Some(texels) => (texels, 0),
                None => self.kept(&packed.pictures)?,
            };
            Ok((self.load(shader, (&packed, origin), left, texels, parts)?, copied))
        });
        if loaded.is_err() {
            // What the card had no room for is not there either.
            self.rest();
        }
        let (mut frame, pictures) = loaded?;
        let tables = [
            &packed.nodes,
            &packed.triangles,
            &packed.normals,
            &packed.objects,
            &packed.details,
        ];
        frame.timing = Timing {
            pack,
            compile,
            upload: started.elapsed(),
            tables: tables.map(|table| table_bytes(table)).iter().sum(),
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
        self.wait(self.queue.submit([]))?;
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
                self.wait(self.queue.submit([]))?;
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
            packed.details.len() + if packed.same.corners { packed.corner_rows } else { 0 },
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

    /// The shader for scenes and pictures that need `kind`: built and tried
    /// once.
    fn shader(self: &Arc<Self>, mut kind: Kind) -> Result<wgpu::ComputePipeline, GpuError> {
        // Deep enough for the trial scenes too.
        for trial in &self.trials {
            kind.stack = kind.stack.max(rounded(trial.packed.stack));
        }
        let mut shaders = self.shaders.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(shader) = shaders.get(&kind) {
            return Ok(shader.clone());
        }
        let shader = self.guarded(|| {
            let module = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("path.wgsl"),
                source: wgpu::ShaderSource::Wgsl(kind.source().into()),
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
        // One made for more than a trial needs renders it as well.
        let trials = (1..).zip(&self.trials);
        for (number, trial) in trials.filter(|(_, trial)| kind.renders(&trial.packed)) {
            let apart = self.tried(shader.clone(), trial, kind.split)?;
            if !apart.is_rounding() {
                return Err(GpuError::Wrong(format!(
                    "{:.2} % of the pixels of trial scene {number} are off, {:+.3} % brighter, {:.2} % of a pass",
                    apart.off * 100.0,
                    apart.brighter * 100.0,
                    apart.passes * 100.0
                )));
            }
        }
        shaders.insert(kind, shader.clone());
        Ok(shader)
    }

    /// How far `trial` rendered with `shader` is from what it should be.
    fn tried(self: &Arc<Self>, shader: wgpu::ComputePipeline, trial: &Trial, split: bool) -> Result<Apart, GpuError> {
        let options = &trial.options;
        let [all, data] = &trial.empty;
        let mut picture = if split { all } else { data }.clone();
        let packed = &trial.packed;
        let mut frame = self.guarded(|| {
            let texels = self.copied(&packed.pictures)?;
            let parts = Parts::new(options, &picture);
            self.load(shader, (packed, Origin::default()), Left::default(), texels, parts)
        })?;
        frame.add_samples(&mut picture, options, u32::MAX, &RenderControl::default())?;
        Ok(trial.apart(&picture.image()))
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
    /// its pictures; what is `left` there of the frame before is not made again.
    fn load(
        self: &Arc<Self>,
        shader: wgpu::ComputePipeline,
        (packed, origin): (&Packed, Origin),
        left: Left,
        texels: wgpu::Buffer,
        parts: Parts,
    ) -> Result<Frame, GpuError> {
        // The lights' tables are read seldom: they share a buffer.
        let lamps = [&packed.lights[..], &packed.areas, &packed.entries].concat();
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let tables = Tables {
            nodes: left.nodes.unwrap_or_else(|| self.table(&packed.nodes)),
            triangles: left.triangles.unwrap_or_else(|| self.table(&packed.triangles)),
            normals: left.normals.unwrap_or_else(|| self.table(&packed.normals)),
            objects: left.objects.unwrap_or_else(|| self.table(&packed.objects)),
            lamps: self.table(&lamps),
            details: match left.details {
                Some(details) if packed.same.looks => details,
                earlier => self.details(packed, earlier.as_ref(), &mut encoder),
            },
            texels,
        };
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
            u64::try_from(size_of::<[Row; GLOBAL_ROWS + OWN_ROWS]>()).unwrap_or(0),
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        );
        let (pixels, copy) = if let Some((pixels, copy)) = left.sums {
            encoder.clear_buffer(&pixels, 0, Some(row_bytes(parts.list)));
            (pixels, copy)
        } else {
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
            (pixels, copy)
        };
        let buffers = std::iter::once(&globals).chain(tables.in_order()).chain([&pixels]);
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
        self.wait(self.queue.submit([encoder.finish()]))?;
        Ok(Frame {
            card: Arc::clone(self),
            shader,
            bind_group,
            globals,
            rows: packed.globals,
            origin,
            tables,
            pixels,
            copy,
            parts,
            listed: None,
            pace: left.pace,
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
            usage: TABLE,
        })
    }

    /// The table of the details, its last rows copied from the `earlier` one if
    /// they were left out.
    fn details(
        &self,
        packed: &Packed,
        earlier: Option<&wgpu::Buffer>,
        encoder: &mut wgpu::CommandEncoder,
    ) -> wgpu::Buffer {
        let behind = row_bytes(u64::try_from(packed.corner_rows).unwrap_or(u64::MAX));
        let Some(earlier) = earlier.filter(|_| packed.same.corners && behind > 0) else {
            return self.table(&packed.details);
        };
        let before = table_bytes(&packed.details);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: before + behind,
            usage: TABLE,
            mapped_at_creation: false,
        });
        self.queue
            .write_buffer(&buffer, 0, bytemuck::cast_slice(&packed.details));
        let start = earlier.size().saturating_sub(behind);
        encoder.copy_buffer_to_buffer(earlier, start, &buffer, before, behind);
        buffer
    }

    /// Waits until the card has done `work` (what other renders ask of it
    /// after that may still be to do).
    fn wait(&self, work: wgpu::SubmissionIndex) -> Result<(), GpuError> {
        let until = wgpu::PollType::Wait {
            submission_index: Some(work),
            timeout: None,
        };
        self.device.poll(until).map(|_| ()).map_err(failed)
    }
}

/// A scene on the card.
struct Tables {
    nodes: wgpu::Buffer,
    triangles: wgpu::Buffer,
    normals: wgpu::Buffer,
    objects: wgpu::Buffer,
    lamps: wgpu::Buffer,
    details: wgpu::Buffer,
    texels: wgpu::Buffer,
}

impl Tables {
    /// As the shader binds them.
    fn in_order(&self) -> [&wgpu::Buffer; 7] {
        [
            &self.nodes,
            &self.triangles,
            &self.normals,
            &self.objects,
            &self.lamps,
            &self.details,
            &self.texels,
        ]
    }
}

/// What a frame leaves on the card for the next one.
#[derive(Default)]
struct Left {
    nodes: Option<wgpu::Buffer>,
    triangles: Option<wgpu::Buffer>,
    normals: Option<wgpu::Buffer>,
    objects: Option<wgpu::Buffer>,
    details: Option<wgpu::Buffer>,
    texels: Option<wgpu::Buffer>,
    /// The pixels' sums and the way back.
    sums: Option<(wgpu::Buffer, wgpu::Buffer)>,
    pace: Pace,
}

/// Where the parts of the pixels' buffer start, in rows (see `path.wgsl`);
/// the sums come first.
#[derive(Clone, Copy, Debug)]
struct Parts {
    halves: Option<u64>,
    /// With what each pixel has there.
    passes: Option<(u64, PassSums)>,
    list: u64,
    /// All of them.
    rows: u64,
}

impl Parts {
    fn new(options: &RenderOptions, picture: &Progressive) -> Self {
        let (width, height) = options.size();
        let count = u64::from(width) * u64::from(height);
        let mut rows = count;
        let mut take = |each: usize| {
            let start = rows;
            rows += count * u64::try_from(each).unwrap_or(u64::MAX);
            start
        };
        let halves = picture.wants_halves().then(|| take(1));
        let passes = picture.pass_sums().map(|sums| (take(sums.rows), sums));
        let list = rows;
        Self {
            halves,
            passes,
            list,
            rows: list + count.div_ceil(4),
        }
    }

    /// As the shader wants them: the last rows of its globals. A picture whose
    /// rows a word cannot count is too large for any card.
    fn rows(&self) -> [Row; OWN_ROWS - 1] {
        let word = |n: u64| u32::try_from(n).unwrap_or(NONE);
        let nothing = PassSums {
            rows: 0,
            slots: [[NONE; 4]; 4],
            splits_light: false,
        };
        let (start, sums) = self.passes.map_or((NONE, nothing), |(start, sums)| (word(start), sums));
        let [a, b, c, d] = sums.slots;
        let each = u32::try_from(sums.rows).unwrap_or(NONE);
        [
            [self.halves.map_or(NONE, word), start, word(self.list), each],
            a,
            b,
            c,
            d,
        ]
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
    /// What the tables were made from.
    origin: Origin,
    tables: Tables,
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
    /// The next frame on the same card, to add samples of `scene` to `picture`:
    /// like [`GpuRenderer::frame`], but what is on the card already and would be
    /// the same stays there. (A scene keeps its shape's tables only if it was
    /// made with [`RenderScene::textured_after`] from this one's.)
    ///
    /// # Errors
    ///
    /// Those of [`GpuRenderer::frame`]; nothing of this frame is left then.
    pub fn next(
        self,
        scene: &RenderScene,
        camera: &RenderCamera,
        options: &RenderOptions,
        picture: &Progressive,
    ) -> Result<Self, GpuError> {
        let card = Arc::clone(&self.card);
        card.start(Some(self), scene, camera, options, picture)
    }

    /// Hands over the tables that are the `same` in the next frame, and the room
    /// for the sums if its `parts` take as much; the rest leaves the card.
    fn leave(self, same: Same, parts: Parts) -> Left {
        let Tables {
            nodes,
            triangles,
            normals,
            objects,
            details,
            texels,
            ..
        } = self.tables;
        let as_large = (self.parts.rows, self.parts.list) == (parts.rows, parts.list);
        Left {
            nodes: same.nodes.then_some(nodes),
            triangles: same.triangles.then_some(triangles),
            normals: same.normals.then_some(normals),
            objects: same.looks.then_some(objects),
            details: (same.looks || same.corners).then_some(details),
            texels: same.looks.then_some(texels),
            sums: as_large.then_some((self.pixels, self.copy)),
            pace: self.pace,
        }
    }

    /// Makes dispatches that keep the card busy for about `time` (60 ms unless
    /// told otherwise), here and in the frames made from this one with
    /// [`Self::next`]: that is how soon a cancelled render stops.
    pub fn answer_within(&mut self, time: Duration) {
        self.pace.wanted = time;
    }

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
                rows.extend(self.parts.rows());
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
                card.wait(card.queue.submit([encoder.finish()]))?;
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
        let copied = card.queue.submit([encoder.finish()]);
        let (sender, receiver) = mpsc::channel();
        self.copy.map_async(wgpu::MapMode::Read, .., move |result| {
            // Nobody listens only if this render is over.
            let _ = sender.send(result);
        });
        card.wait(copied)?;
        receiver.recv().map_err(failed)?.map_err(failed)?;
        {
            let view = self.copy.get_mapped_range(..).map_err(failed)?;
            let part = |start: Option<u64>| {
                let start = start.and_then(|rows| usize::try_from(row_bytes(rows)).ok());
                start.and_then(|start| view.get(start..)).unwrap_or(&[])
            };
            // Each takes as many as there are pixels, from its part's start.
            picture.set_sums(whole(part(Some(0))));
            picture.set_halves(whole(part(self.parts.halves)));
            picture.set_passes(whole(part(self.parts.passes.map(|(start, _)| start))));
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
/// take about as long as `wanted`.
#[derive(Clone, Copy, Debug)]
struct Pace {
    work: u64,
    wanted: Duration,
}

impl Default for Pace {
    /// Little at first: even a slow card has it done in time.
    fn default() -> Self {
        Self {
            work: 1 << 18,
            wanted: DISPATCH,
        }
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
        let wanted = u64::try_from(self.wanted.as_micros()).unwrap_or(1);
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
        let kinds = (0..8u32).map(|bits| Kind {
            stack: 16 + bits * 16,
            moving: bits & 1 != 0,
            scattering: bits & 2 != 0,
            split: bits & 4 != 0,
        });
        for source in kinds.map(Kind::source) {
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
        for line in [STACK_LINE, MOVING_LINE, SCATTERING_LINE, SPLIT_LINE] {
            assert_eq!(SHADER.matches(line).count(), 1, "{line}");
        }
        assert_eq!([3, 33, 96, 97].map(rounded), [16, 48, 96, 112]);
        let plain = Kind {
            stack: 112,
            moving: false,
            scattering: false,
            split: false,
        };
        assert!(plain.source().contains("const STACK: u32 = 112u;") && plain.source().contains(MOVING_LINE));
        let moving = Kind { moving: true, ..plain };
        assert!(moving.source().contains("const MOVING: bool = true;"));
        // A shader renders what needs no more than it has.
        let needs = |moving, scattering| Packed {
            stack: 112,
            moving,
            scattering,
            ..Packed::default()
        };
        assert!(plain.renders(&needs(false, false)) && moving.renders(&needs(true, false)));
        assert!(!plain.renders(&needs(true, false)) && !moving.renders(&needs(true, true)));
        assert!(moving.renders(&needs(false, false)));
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
        // Asked to answer sooner, they shrink at once.
        let mut soon = pace;
        soon.wanted = DISPATCH / 4;
        for _ in 0..2 {
            let samples = soon.samples(all);
            let work = u64::from(soon.pixels(samples)) * u64::from(samples);
            soon.learn(work, time(work));
        }
        let took = time(u64::from(soon.pixels(soon.samples(all))) * u64::from(soon.samples(all)));
        assert!(took <= DISPATCH / 4 && took * 2 > DISPATCH / 4, "{took:?}");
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
        assert_eq!(rows("Globals"), Some(u32::try_from(GLOBAL_ROWS + OWN_ROWS).unwrap()));
        for (name, expected) in [("Pair", 4), ("Triangle", 3), ("Normals", 3), ("Object", 5)] {
            assert_eq!(rows(name), Some(expected), "{name}");
        }
    }
}
