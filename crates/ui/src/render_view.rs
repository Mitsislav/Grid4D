//! The Render View's worker (see `docs/reference/render-gpu.md` ▸ *The Render
//! View* and `render-queue.md` ▸ *The interactive Render View*): it renders
//! what the editor sends last, again and again, until the view goes away.
//!
//! What counts is the time from a change to the first picture. So the scene and
//! what the graphics card has of it are kept from one start to the next, the
//! first picture is always finished, and the processor renders while a card
//! gets ready on a thread of its own ([`Side`]).

use std::{
    mem,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

use grid4d_raytrace::{Image, Pictures, Progressive, RenderCamera, RenderControl, RenderOptions, RenderScene};
use grid4d_raytrace_gpu::GpuError;
use grid4d_scene::{RenderSettings, Scene};

use crate::{
    render_card::{CardFrame, Cards, Device, RenderWith, RenderedBy, Shot},
    rendering::{Denoising, Evaluation, Eye, Look, MAX_PASS, QUICK, Update, build_frame},
};

/// The first picture of a start is a small one, shown blocky, where one at full
/// size would take longer.
const PROMPT: Duration = Duration::from_millis(100);
/// How long a start waits for the card before the processor begins.
const PATIENCE: Duration = Duration::from_millis(150);
/// How soon the card stops for something new.
const ANSWER: Duration = Duration::from_millis(15);
/// Between two passes the processor leaves the card's thread as much time as the
/// last one took, up to this: it is ready in two thirds of the time.
const GAP: Duration = Duration::from_millis(50);
/// After this long with nothing to render the scene leaves the card.
const IDLE: Duration = if cfg!(test) {
    Duration::from_millis(50)
} else {
    Duration::from_secs(10)
};

/// What the worker is told while it runs.
pub(crate) enum ViewOrder {
    /// The scene (or the frame, the settings, the size) changed: build it again.
    Scene(Box<ViewScene>),
    /// Only the view's camera moved: render the built scene through this one.
    Camera(RenderCamera, RenderWith),
}

/// Everything the Render View renders, and with what.
pub(crate) struct ViewScene {
    pub scene: Scene,
    pub pictures: Pictures,
    pub frame: i32,
    pub eye: Eye,
    pub look: Look,
    pub with: RenderWith,
}

impl ViewScene {
    /// The samples it takes, in pixels × samples.
    fn total(&self) -> u64 {
        let options = &self.look.options;
        options.pixel_count() * u64::from(options.samples.clamp(1, RenderSettings::MAX_SAMPLES))
    }
}

/// The passes in progress, as the editor sees them.
#[derive(Default)]
struct Run {
    control: Arc<RenderControl>,
    /// The first picture is not in yet. It is finished whatever comes, so that
    /// dragging something shows pictures all the way.
    first: bool,
}

type Slot = Arc<Mutex<Run>>;

fn locked(slot: &Slot) -> MutexGuard<'_, Run> {
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The worker as the editor holds it.
pub(crate) struct ViewJob {
    orders: Sender<ViewOrder>,
    pub updates: Receiver<Update>,
    run: Slot,
    /// Since the last start (the line shows the time of this run).
    pub started: Instant,
    /// Work of the current run, in pixels × samples.
    pub total: u64,
    /// Rendering (not yet every sample in).
    pub busy: bool,
    /// Orders sent, and how many of them the current run follows.
    sent: u64,
    followed: u64,
}

impl Drop for ViewJob {
    /// The view going away stops the worker's pass; dropping `orders` ends it.
    fn drop(&mut self) {
        locked(&self.run).control.cancel();
    }
}

impl ViewJob {
    /// Starts the worker on `first`, rendering with one of `cards` if it may;
    /// `None` if no thread could start.
    pub fn spawn(first: ViewScene, cards: Cards) -> Option<Self> {
        Self::waiting(first, cards, PATIENCE)
    }

    /// The same, waiting for a card up to `patience` at a start.
    fn waiting(first: ViewScene, cards: Cards, patience: Duration) -> Option<Self> {
        let total = first.total();
        let run = Slot::default();
        let (orders, inbox) = mpsc::channel();
        let (sender, updates) = mpsc::channel();
        let worker = Worker {
            device: Side::Here(Device::new(cards, first.with).answering_within(ANSWER), None),
            state: first,
            evaluation: Evaluation::default(),
            built: None,
            orders: inbox,
            waiting: Vec::new(),
            followed: 0,
            run: Arc::clone(&run),
            sender,
            patience,
            start: 0,
            sample: [None; 2],
        };
        let spawned = thread::Builder::new()
            .name("grid4d render view".into())
            .spawn(move || worker.work());
        if let Err(err) = spawned {
            log::error!("could not start the Render View's thread: {err}");
            return None;
        }
        Some(Self {
            orders,
            updates,
            run,
            started: Instant::now(),
            total,
            busy: true,
            sent: 0,
            followed: 0,
        })
    }

    /// Sends `order`, cutting the current pass short unless it is the first
    /// picture's; `false` if the worker is gone.
    pub fn send(&mut self, order: ViewOrder, total: u64) -> bool {
        // The order first: a worker that is not cut short looks for it.
        if self.orders.send(order).is_err() {
            return false;
        }
        let run = locked(&self.run);
        if !run.first {
            run.control.cancel();
        }
        drop(run);
        self.total = total;
        self.busy = true;
        self.sent += 1;
        true
    }

    /// The worker started again, following the first `orders` sent.
    pub fn restarted(&mut self, orders: u64) {
        self.started = Instant::now();
        self.followed = orders;
    }

    /// Something was sent that the last start does not follow yet: what ends
    /// now is not the end.
    pub fn is_behind(&self) -> bool {
        self.followed < self.sent
    }

    /// How far the current run is (0…1), while it renders.
    pub fn fraction(&self) -> Option<f32> {
        if !self.busy {
            return None;
        }
        let done = locked(&self.run).control.progress().min(self.total);
        // Display only: the precision of f32 is plenty.
        #[expect(clippy::cast_precision_loss, reason = "a progress bar")]
        let fraction = done as f32 / self.total.max(1) as f32;
        Some(fraction)
    }
}

/// What is rendered, held by whoever gets it ready.
#[derive(Clone)]
struct Wanted {
    scene: Arc<RenderScene>,
    camera: RenderCamera,
    options: RenderOptions,
    denoised: bool,
}

impl Wanted {
    fn shot(&self) -> Shot<'_> {
        Shot {
            scene: &self.scene,
            camera: &self.camera,
            options: &self.options,
        }
    }

    /// A picture without a sample yet.
    fn empty(&self) -> Progressive {
        let picture = Progressive::new(&self.options);
        if self.denoised {
            picture.with_denoising()
        } else {
            picture
        }
    }

    /// The same at a quarter of the size, one sample.
    fn small(&self) -> Self {
        Self {
            options: RenderOptions {
                width: self.options.width.div_ceil(4),
                height: self.options.height.div_ceil(4),
                samples: 1,
                adaptive: None,
                ..self.options
            },
            denoised: false,
            ..self.clone()
        }
    }

    /// Whether a smaller picture says anything (one of a region is small
    /// already).
    fn can_be_small(&self) -> bool {
        self.options.region.is_none() && self.options.width >= 8 && self.options.height >= 8
    }
}

/// What the Render View renders with. Getting a card ready can take seconds the
/// first time (it is opened and tried, or a shader is built), so that happens on
/// a thread of its own, which has the device meanwhile.
enum Side {
    /// At hand, with the last frame a card rendered.
    Here(Device, Option<Box<dyn CardFrame>>),
    /// A frame of the start with this number is being got ready.
    Away(u64, Receiver<Ready>),
    /// Its thread is gone.
    Lost,
}

struct Ready {
    device: Device,
    /// The card's frame, and the picture it was made for.
    frame: Option<(Box<dyn CardFrame>, Progressive)>,
    by: RenderedBy,
}

/// What came of asking for a card: it renders this picture, or the processor
/// does (`None`).
type Answer = (Option<Progressive>, RenderedBy);

impl Side {
    /// Gets the card ready for start number `start`, which renders `wanted` if
    /// `with` lets it, waiting for it no longer than `patience`, or `earlier`
    /// while it is still busy with an earlier start. `None`: not yet.
    fn ready(
        &mut self,
        start: u64,
        wanted: &Wanted,
        with: RenderWith,
        [patience, earlier]: [Duration; 2],
    ) -> Option<Answer> {
        loop {
            match mem::replace(self, Self::Lost) {
                Self::Here(mut device, last) => {
                    if !device.asks_a_card() {
                        // At once; it only says why.
                        let (_, by) = device.frame(wanted.shot(), &wanted.empty(), None);
                        *self = Self::Here(device, None);
                        return Some((None, by));
                    }
                    let (sender, receiver) = mpsc::channel();
                    let wanted = wanted.clone();
                    let get_ready = move || {
                        let picture = wanted.empty();
                        let (frame, by) = device.frame(wanted.shot(), &picture, last);
                        let frame = frame.map(|frame| (frame, picture));
                        // Nobody waits if the view went away: all is given back.
                        let _ = sender.send(Ready { device, frame, by });
                    };
                    let spawned = thread::Builder::new()
                        .name("grid4d render card".into())
                        .spawn(get_ready);
                    if let Err(err) = spawned {
                        log::error!("could not start a thread for the graphics card: {err}");
                        return Some((None, RenderedBy::Processor(None)));
                    }
                    *self = Self::Away(start, receiver);
                }
                Self::Away(of, receiver) => match receiver.recv_timeout(if of == start { patience } else { earlier }) {
                    Ok(Ready { mut device, frame, by }) => {
                        let (frame, picture) = frame.unzip();
                        if of == start {
                            *self = Self::Here(device, frame);
                            return Some((picture, by));
                        }
                        // Of an earlier start: this one keeps what it can of it.
                        device.again(with);
                        *self = Self::Here(device, frame);
                    }
                    Err(RecvTimeoutError::Timeout) => {
                        *self = Self::Away(of, receiver);
                        return None;
                    }
                    Err(RecvTimeoutError::Disconnected) => return Some((None, RenderedBy::Processor(None))),
                },
                Self::Lost => return Some((None, RenderedBy::Processor(None))),
            }
        }
    }

    /// Goes on with `wanted` on the card, whose last frame showed the same
    /// scene: its picture, or what renders instead.
    fn go_on(&mut self, wanted: &Wanted) -> Result<Progressive, RenderedBy> {
        let Self::Here(device, frame) = self else {
            return Err(RenderedBy::Processor(None));
        };
        let picture = wanted.empty();
        let (next, by) = device.frame(wanted.shot(), &picture, frame.take());
        *frame = next;
        if frame.is_some() { Ok(picture) } else { Err(by) }
    }

    fn add_samples(
        &mut self,
        wanted: &Wanted,
        picture: &mut Progressive,
        count: u32,
        control: &RenderControl,
    ) -> Result<bool, GpuError> {
        match self {
            Self::Here(_, Some(frame)) => frame.add_samples(wanted.shot(), picture, count, control),
            _ => Err(GpuError::Failed("no frame".to_owned())),
        }
    }

    /// The card failed: the processor renders the rest of this start.
    fn fail(&mut self, error: GpuError) -> RenderedBy {
        match self {
            Self::Here(device, frame) => {
                *frame = None;
                device.fail(error)
            }
            _ => RenderedBy::Processor(Some(error)),
        }
    }

    /// Gives the card's memory back; `false` while a frame is being got ready.
    fn rest(&mut self) -> bool {
        if let Self::Away(_, receiver) = self {
            match receiver.try_recv() {
                Ok(Ready { device, .. }) => *self = Self::Here(device, None),
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => *self = Self::Lost,
            }
        }
        if let Self::Here(device, frame) = self {
            *frame = None;
            device.rest();
        }
        true
    }
}

/// The seconds a pixel of `options` took of `took`.
fn per_pixel(took: Duration, options: &RenderOptions) -> f64 {
    #[expect(clippy::cast_precision_loss, reason = "a number of pixels")]
    let pixels = options.pixel_count().max(1) as f64;
    took.as_secs_f64() / pixels
}

/// How a run of passes ended.
enum RunEnd {
    /// Every sample is in.
    Done,
    /// The editor sent something new.
    Interrupted,
    /// The editor is gone.
    Gone,
}

struct Worker {
    state: ViewScene,
    evaluation: Evaluation,
    built: Option<(Arc<RenderScene>, RenderCamera)>,
    orders: Receiver<ViewOrder>,
    /// Orders taken but not followed yet, the oldest first.
    waiting: Vec<ViewOrder>,
    /// How many were followed.
    followed: u64,
    run: Slot,
    sender: Sender<Update>,
    device: Side,
    patience: Duration,
    /// Counts the starts.
    start: u64,
    /// How many seconds the first sample of a pixel took, on the processor and on
    /// the card.
    sample: [Option<f64>; 2],
}

impl Worker {
    /// Renders the first scene, then whatever the editor sends — a new camera
    /// through the scene that is built, or a scene to build — until the editor
    /// drops its end. Before each new start the old picture stays.
    fn work(mut self) {
        let mut rebuild = true;
        loop {
            if rebuild {
                self.build();
            }
            let done = match self.render(rebuild) {
                RunEnd::Gone => return,
                RunEnd::Interrupted => false,
                RunEnd::Done => {
                    if self.sender.send(Update::Done { stopped: false }).is_err() {
                        return;
                    }
                    true
                }
            };
            match self.next_orders(done) {
                Some(scene) => rebuild = scene,
                None => return,
            }
        }
    }

    /// Builds the scene, taking over what is the same from the one before.
    fn build(&mut self) {
        let ViewScene {
            scene,
            pictures,
            frame,
            eye,
            look,
            ..
        } = &mut self.state;
        self.evaluation.fps = look.fps;
        if self.evaluation.start != look.start {
            self.evaluation.start = look.start;
            self.evaluation.history = None;
        }
        let kept = self.built.take().map(|(scene, _)| scene.kept());
        let (scene, camera) = build_frame(
            &mut self.evaluation,
            (scene, pictures),
            *frame,
            *eye,
            &look.options,
            (look.segments, look.replay.as_mut()),
            kept,
        );
        self.built = Some((Arc::new(scene), camera));
    }

    /// Follows the newest of what the editor sent: a scene replaces the scene,
    /// a camera the camera (one after a scene is applied to it). With every
    /// sample in (`done`), waits for something. Whether the scene must be
    /// built; `None`: the editor is gone.
    fn next_orders(&mut self, done: bool) -> Option<bool> {
        while done && self.waiting.is_empty() {
            match self.orders.recv_timeout(IDLE) {
                Ok(order) => self.waiting.push(order),
                Err(RecvTimeoutError::Timeout) if self.device.rest() => self.waiting.push(self.orders.recv().ok()?),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return None,
            }
        }
        if !self.look_for_orders() {
            return None;
        }
        let mut rebuild = false;
        for order in mem::take(&mut self.waiting) {
            self.followed += 1;
            match order {
                ViewOrder::Scene(scene) => {
                    self.state = *scene;
                    rebuild = true;
                }
                ViewOrder::Camera(camera, with) => {
                    self.state.with = with;
                    if let Eye::Fixed(_) = self.state.eye {
                        self.state.eye = Eye::Fixed(camera);
                        if let Some((_, through)) = &mut self.built {
                            *through = camera;
                        }
                    }
                }
            }
        }
        Some(rebuild)
    }

    /// Takes what the editor sent; `false` if it is gone.
    fn look_for_orders(&mut self) -> bool {
        loop {
            match self.orders.try_recv() {
                Ok(order) => self.waiting.push(order),
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => return false,
            }
        }
    }

    /// Whether something newer than this run came.
    fn is_outdated(&mut self) -> Option<RunEnd> {
        if !self.look_for_orders() {
            Some(RunEnd::Gone)
        } else if self.waiting.is_empty() {
            None
        } else {
            Some(RunEnd::Interrupted)
        }
    }

    /// Whether the first picture should be a small one: unless a sample of
    /// everything is known to be there soon.
    fn starts_small(&self, wanted: &Wanted, on_card: bool) -> bool {
        // Of a number of pixels: far below what f64 holds exactly.
        #[expect(clippy::cast_precision_loss, reason = "a number of pixels")]
        let pixels = wanted.options.pixel_count() as f64;
        let soon = self.sample[usize::from(on_card)].is_some_and(|s| s * pixels < PROMPT.as_secs_f64());
        wanted.can_be_small() && !soon
    }

    /// Shows `image` as the picture after `samples` samples per pixel; `false`
    /// if nobody looks.
    fn show(&self, image: &Image, samples: u32, size: [u32; 2]) -> bool {
        let update = Update::Pass {
            // The Render View has no transparency.
            rgba: Vec::new(),
            rgb: image.to_rgb8(),
            samples,
            frame: self.state.frame,
            sampling: None,
            size,
        };
        self.sender.send(update).is_ok()
    }

    /// The first picture is in: from now on something new cuts a pass short.
    /// Whether it came already.
    fn first_is_in(&mut self) -> Option<RunEnd> {
        locked(&self.run).first = false;
        self.is_outdated()
    }

    /// The passes through the scene as it is built (`fresh`: just now): the
    /// first picture, then the whole one sharpening, denoised as the settings
    /// say.
    fn render(&mut self, fresh: bool) -> RunEnd {
        let Some((scene, camera)) = &self.built else {
            return RunEnd::Gone;
        };
        let denoising = self.state.look.denoising;
        let full = Wanted {
            scene: Arc::clone(scene),
            camera: *camera,
            options: self.state.look.options,
            denoised: denoising != Denoising::Off,
        };
        let options = &full.options;
        let (width, height) = options.size();
        let control = Arc::new(RenderControl::default());
        *locked(&self.run) = Run {
            control: Arc::clone(&control),
            first: true,
        };
        if self
            .sender
            .send(Update::Restart {
                built: fresh,
                orders: self.followed,
            })
            .is_err()
        {
            return RunEnd::Gone;
        }
        self.start += 1;
        if let Side::Here(device, _) = &mut self.device {
            device.again(self.state.with);
        }

        // The card if it is ready soon; else the processor begins.
        let small_on_card = self.starts_small(&full, true);
        let asked = if small_on_card { full.small() } else { full.clone() };
        let (mut on_card, mut waiting, mut ready) = (false, false, None);
        match self
            .device
            .ready(self.start, &asked, self.state.with, [self.patience, Duration::ZERO])
        {
            None => waiting = true,
            Some((picture, by)) => {
                (on_card, ready) = (picture.is_some(), picture);
                if self.sender.send(Update::By(by)).is_err() {
                    return RunEnd::Gone;
                }
            }
        }
        let mut shows_one = false;
        if on_card && small_on_card || !on_card && self.starts_small(&full, false) {
            let small = full.small();
            let mut picture = ready.take().unwrap_or_else(|| small.empty());
            let started = Instant::now();
            let added = if on_card {
                self.device.add_samples(&small, &mut picture, 1, &control)
            } else {
                Ok(picture.add_samples(&full.scene, &full.camera, &small.options, 1, &control))
            };
            let measured = per_pixel(started.elapsed(), &small.options);
            control.rewind(0);
            match added {
                Ok(false) => return RunEnd::Interrupted,
                Ok(true) => {
                    let blocky = picture.image().scaled_nearest(width, height);
                    if !self.show(&blocky, 0, [width, height]) {
                        return RunEnd::Gone;
                    }
                    // While something is dragged no bigger one is ever finished. A
                    // small one is slower per pixel, never faster.
                    let sample = &mut self.sample[usize::from(on_card)];
                    *sample = Some(sample.map_or(measured, |known| known.min(measured)));
                    shows_one = true;
                    if let Some(end) = self.first_is_in() {
                        return end;
                    }
                }
                Err(error) => {
                    on_card = false;
                    let _ = self.sender.send(Update::By(self.device.fail(error)));
                }
            }
            if on_card {
                match self.device.go_on(&full) {
                    Ok(picture) => ready = Some(picture),
                    Err(by) => {
                        on_card = false;
                        let _ = self.sender.send(Update::By(by));
                    }
                }
            }
        }

        let mut progressive = ready.unwrap_or_else(|| full.empty());
        let (mut most, mut shown, mut gap) = (MAX_PASS, 0, Duration::ZERO);
        while !progressive.is_complete(options) {
            if waiting && let Some((picture, by)) = self.device.ready(self.start, &asked, self.state.with, [gap; 2]) {
                waiting = false;
                let answer = match picture {
                    // It was got ready for the small picture, which is out by now.
                    Some(_) if small_on_card => self.device.go_on(&full).map(|picture| (picture, by)),
                    Some(picture) => Ok((picture, by)),
                    None => Err(by),
                };
                let by = match answer {
                    Ok((picture, by)) => {
                        // From its first sample; what is shown stays until it has more.
                        (on_card, progressive) = (true, picture);
                        control.rewind(0);
                        by
                    }
                    Err(by) => by,
                };
                let _ = self.sender.send(Update::By(by));
            }
            // 1, 1, 2, 4, … samples, but one at a time while the card is awaited.
            let before = progressive.samples();
            let pass = if waiting { 1 } else { before.clamp(1, most) };
            let started = Instant::now();
            let added = if on_card {
                self.device.add_samples(&full, &mut progressive, pass, &control)
            } else {
                Ok(progressive.add_samples(&full.scene, &full.camera, options, pass, &control))
            };
            let took = started.elapsed();
            gap = took.min(GAP);
            match added {
                Ok(true) => {}
                Ok(false) => return RunEnd::Interrupted,
                Err(error) => {
                    // From the first sample, on the processor.
                    (on_card, most, progressive) = (false, MAX_PASS, full.empty());
                    control.rewind(0);
                    let _ = self.sender.send(Update::By(self.device.fail(error)));
                    continue;
                }
            }
            if before == 0 {
                self.sample[usize::from(on_card)] = Some(per_pixel(took, options));
            } else if on_card && pass == most && took < QUICK {
                most = most.saturating_mul(2);
            }
            // One that takes over does not show less than there was.
            if progressive.samples() >= shown {
                shown = progressive.samples();
                let image = match denoising {
                    Denoising::Live(strength) if shown >= 4 => {
                        let mut image = progressive.image();
                        grid4d_raytrace::denoise(&mut image, strength);
                        image
                    }
                    _ => progressive.preview(),
                };
                if !self.show(&image, shown, [width, height]) {
                    return RunEnd::Gone;
                }
            }
            let outdated = if mem::replace(&mut shows_one, true) {
                self.is_outdated()
            } else {
                self.first_is_in()
            };
            if let Some(end) = outdated {
                return end;
            }
        }
        RunEnd::Done
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Barrier, atomic::Ordering};

    use grid4d_raytrace::{Picture, Texels};
    use grid4d_render::OrbitCamera;
    use grid4d_scene::{Document, Node, ObjectKind, ObjectKindTag, Texture};

    use super::*;
    use crate::{
        render_card::tests::{Played, played, working},
        rendering::{ViewKey, render_camera, tests::small, view_scene},
    };

    const PLAYED: &str = "Played Card";

    fn turned(by: f32) -> OrbitCamera {
        let mut camera = OrbitCamera::default();
        camera.orbit(by, 0.0);
        camera
    }

    /// `doc` through `camera` in a view of 40 × 30 pixels.
    fn order(doc: &Document, pictures: &Pictures, camera: OrbitCamera) -> ViewScene {
        let key = ViewKey {
            view: 0,
            camera,
            size: [40, 30],
            revision: doc.scene.revision(),
            settings: doc.render.clone(),
            frame: 0,
            object: None,
        };
        view_scene(doc, pictures.clone(), &camera, &key, (None, RenderWith::Automatic))
    }

    fn demo(samples: u32) -> Document {
        let mut doc = Document::with_demo_scene();
        small(&mut doc, samples);
        doc
    }

    /// What the worker told, start by start.
    #[derive(Default)]
    struct Told {
        starts: Vec<Start>,
        builds: u32,
        followed: u64,
        done: bool,
    }

    #[derive(Default)]
    struct Start {
        /// The samples of each picture, and the last of them.
        samples: Vec<u32>,
        last: Vec<u8>,
        by: Vec<RenderedBy>,
    }

    impl Told {
        /// The next thing the worker says.
        fn listen(&mut self, job: &ViewJob) {
            self.done = false;
            match job.updates.recv_timeout(Duration::from_secs(20)).unwrap() {
                Update::Restart { built, orders } => {
                    self.followed = orders;
                    self.starts.push(Start::default());
                    self.builds += u32::from(built);
                }
                Update::Pass { rgb, samples, .. } => {
                    let start = self.starts.last_mut().unwrap();
                    start.samples.push(samples);
                    start.last = rgb;
                }
                Update::By(by) => self.starts.last_mut().unwrap().by.push(by),
                Update::Done { stopped } => self.done = !stopped,
                Update::PreparingCard | Update::Frame { .. } => panic!("the Render View has no frames"),
            }
        }

        /// Until every sample is in of what was sent last.
        fn finish(&mut self, job: &ViewJob) -> &Start {
            loop {
                self.listen(job);
                if self.done && self.followed == job.sent {
                    return self.starts.last().unwrap();
                }
            }
        }

        /// Until a picture at full size is there.
        fn first_sample(&mut self, job: &ViewJob) {
            while self
                .starts
                .last()
                .is_none_or(|s| s.samples.last().is_none_or(|&n| n == 0))
            {
                self.listen(job);
            }
        }
    }

    /// Renders with a card that is ready at once, however busy the machine is.
    fn with_ready(scene: ViewScene, cards: Cards) -> ViewJob {
        ViewJob::waiting(scene, cards, Duration::from_secs(20)).unwrap()
    }

    /// The finished picture of `scene`, by the processor from nothing.
    fn anew(scene: ViewScene) -> Vec<u8> {
        let job = ViewJob::spawn(scene, Cards::default()).unwrap();
        mem::take(&mut Told::default().finish(&job).last.clone())
    }

    #[test]
    fn the_card_renders_the_view_and_keeps_what_it_has() {
        let mut doc = demo(4000);
        let pictures = Pictures::new();
        let card = working(1 << 20);
        let kept = Arc::clone(&card.kept);
        let card = Mutex::new(Some(card));
        let cards = played(move |_| Ok(card.lock().unwrap().take().unwrap()));
        let mut job = with_ready(order(&doc, &pictures, turned(0.0)), cards);
        let mut told = Told::default();
        told.first_sample(&job);
        assert_eq!(told.starts[0].by, [RenderedBy::Card(PLAYED.to_owned())]);
        assert_eq!(told.starts[0].samples[0], 0, "a small picture first");
        // The small picture's frame led to the whole one's.
        assert_eq!(kept.load(Ordering::Relaxed), 1);

        // Another colour while it renders: from what the card has.
        doc.render.samples = 6;
        let id = doc.scene.iter().find(|(_, node)| node.data.name == "Cube").unwrap().0;
        doc.scene.get_mut(id).unwrap().data.display_color = [0.9, 0.1, 0.1];
        let red = order(&doc, &pictures, turned(0.0));
        let total = red.total();
        assert!(job.send(ViewOrder::Scene(Box::new(red)), total));
        let start = told.finish(&job);
        assert_eq!(start.last, anew(order(&doc, &pictures, turned(0.0))));
        assert_eq!(*start.samples.last().unwrap(), 6);
        assert_eq!((told.starts.len(), told.builds), (2, 2));
        assert!(kept.load(Ordering::Relaxed) >= 2);
        assert!(!locked(&job.run).control.is_cancelled());
        assert_eq!(locked(&job.run).control.progress(), total, "every sample counted once");
    }

    #[test]
    fn the_processor_renders_until_the_card_is_ready() {
        let (doc, pictures) = (demo(3000), Pictures::new());
        let opened = Arc::new(Barrier::new(2));
        let opening = Arc::clone(&opened);
        let cards = played(move |_| {
            opening.wait();
            Ok(working(1 << 20))
        });
        let mut job = ViewJob::spawn(order(&doc, &pictures, turned(0.0)), cards).unwrap();
        let mut told = Told::default();
        told.first_sample(&job);
        assert!(told.starts[0].by.is_empty(), "nobody knows yet");
        opened.wait();
        let start = told.finish(&job);
        assert_eq!(start.by, [RenderedBy::Card(PLAYED.to_owned())]);
        assert!(start.samples.is_sorted(), "never less than was there");
        assert_eq!(start.last, anew(order(&doc, &pictures, turned(0.0))));
        // The next start has it at once.
        assert!(job.send(ViewOrder::Camera(render_camera(&turned(0.3)), RenderWith::Automatic), 1));
        let start = told.finish(&job);
        assert_eq!(start.by, [RenderedBy::Card(PLAYED.to_owned())]);
        assert_eq!(start.last, anew(order(&doc, &pictures, turned(0.3))));
        // And one told to do without it does.
        assert!(job.send(ViewOrder::Camera(render_camera(&turned(0.0)), RenderWith::Processor), 1));
        assert_eq!(told.finish(&job).by, [RenderedBy::Processor(None)]);
    }

    /// The card comes back for a start that is over: the newest one says what
    /// renders.
    #[test]
    fn a_card_got_ready_for_an_earlier_start_serves_the_newest() {
        for (with, by) in [
            (RenderWith::Processor, RenderedBy::Processor(None)),
            (RenderWith::Automatic, RenderedBy::Card(PLAYED.to_owned())),
        ] {
            let (doc, pictures) = (demo(3000), Pictures::new());
            let opened = Arc::new(Barrier::new(2));
            let opening = Arc::clone(&opened);
            let cards = played(move |_| {
                opening.wait();
                Ok(working(1 << 20))
            });
            let mut job = ViewJob::spawn(order(&doc, &pictures, turned(0.0)), cards).unwrap();
            let mut told = Told::default();
            told.first_sample(&job);
            assert!(job.send(ViewOrder::Camera(render_camera(&turned(0.3)), with), 1));
            while told.starts.len() < 2 {
                told.listen(&job);
            }
            opened.wait();
            let start = told.finish(&job);
            assert_eq!(start.by, [by]);
            assert_eq!(start.last, anew(order(&doc, &pictures, turned(0.3))));
        }
    }

    #[test]
    fn a_card_that_fails_costs_the_view_nothing_but_time() {
        let (doc, pictures) = (demo(40), Pictures::new());
        let cards = played(|_| Ok(working(9)));
        let mut job = with_ready(order(&doc, &pictures, turned(0.0)), cards.clone());
        let mut told = Told::default();
        let unplugged = || RenderedBy::Processor(Some(GpuError::Failed("unplugged".to_owned())));
        let card = || RenderedBy::Card(PLAYED.to_owned());
        // It is tried again by the next start, once.
        for (turn, by) in [
            (0.0, vec![card(), unplugged()]),
            (0.2, vec![card(), unplugged()]),
            (0.4, vec![unplugged()]),
        ] {
            if turn > 0.0 {
                assert!(job.send(
                    ViewOrder::Camera(render_camera(&turned(turn)), RenderWith::Automatic),
                    1
                ));
            }
            let start = told.finish(&job);
            assert_eq!(start.by, by, "turned by {turn}");
            assert!(start.samples.is_sorted(), "{:?}", start.samples);
            assert_eq!(start.last, anew(order(&doc, &pictures, turned(turn))));
        }
        assert!(cards.take_news().is_some(), "and the user is told");
    }

    /// This machine's own card through a camera, a colour and an object that
    /// change, each while the picture before is still sharpening.
    #[test]
    #[ignore = "needs a graphics card"]
    fn a_real_card_follows_changes_as_the_processor_does() {
        let mut doc = demo(64);
        let pictures = Pictures::new();
        let sized = |doc: &Document, turn: f32| {
            let mut scene = order(doc, &pictures, turned(turn));
            (scene.look.options.width, scene.look.options.height) = (480, 270);
            scene
        };
        let mut job = ViewJob::spawn(sized(&doc, 0.0), Cards::of_this_machine()).unwrap();
        let mut told = Told::default();
        // Until the card has it.
        while told.finish(&job).by.is_empty() {
            thread::sleep(Duration::from_millis(100));
            assert!(job.send(ViewOrder::Scene(Box::new(sized(&doc, 0.0))), 1));
        }
        let cube = doc.scene.iter().find(|(_, node)| node.data.name == "Cube").unwrap().0;
        for what in ["camera", "colour", "object", "all"] {
            let data = &mut doc.scene.get_mut(cube).unwrap().data;
            if what == "colour" || what == "all" {
                data.display_color = [data.display_color[1], 0.7, 0.1];
            }
            if what == "object" || what == "all" {
                data.transform.position.x += 25.0;
            }
            let turn = if what == "camera" { 0.3 } else { 0.0 };
            let order = if what == "camera" {
                ViewOrder::Camera(render_camera(&turned(turn)), RenderWith::Automatic)
            } else {
                ViewOrder::Scene(Box::new(sized(&doc, turn)))
            };
            assert!(job.send(order, 1));
            let start = told.finish(&job);
            assert!(matches!(start.by[..], [RenderedBy::Card(_)]), "{:?}", start.by);
            let expected = anew(sized(&doc, turn));
            assert_eq!(start.last.len(), expected.len());
            let pairs = start.last.chunks(3).zip(expected.chunks(3));
            let off = pairs
                .filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 2))
                .count();
            println!("{what}: {off} of {} pixels off", 480 * 270);
            assert!(off <= 480 * 270 / 500, "{what}: {off} pixels off");
        }
    }

    /// While something is dragged every start gets as far as a picture, and the
    /// last one is what stays.
    #[test]
    fn every_start_shows_a_picture_and_the_newest_wins() {
        let (mut doc, pictures) = (demo(3000), Pictures::new());
        let mut job = ViewJob::spawn(order(&doc, &pictures, turned(0.0)), Cards::default()).unwrap();
        let cube = doc.scene.iter().find(|(_, node)| node.data.name == "Cube").unwrap().0;
        let (mut told, mut turn) = (Told::default(), 0.0);
        for step in 0..=30 {
            // Each comes as soon as the one before begins its first picture.
            while told.starts.len() <= step {
                told.listen(&job);
            }
            if step == 30 {
                doc.render.samples = 8;
            }
            turn += 0.02;
            if step % 3 == 0 {
                doc.scene.get_mut(cube).unwrap().data.transform.position.x += 5.0;
                let scene = order(&doc, &pictures, turned(turn));
                assert!(job.send(ViewOrder::Scene(Box::new(scene)), 1));
            } else {
                assert!(job.send(
                    ViewOrder::Camera(render_camera(&turned(turn)), RenderWith::Automatic),
                    1
                ));
            }
        }
        told.finish(&job);
        assert_eq!(told.starts.len(), 32);
        assert!(told.starts.iter().all(|start| !start.samples.is_empty()));
        assert_eq!(told.starts[31].last, anew(order(&doc, &pictures, turned(turn))));
    }

    /// A change that comes while a scene is being built, or while its first
    /// picture is, does not wait for that scene's last sample.
    #[test]
    fn a_change_during_a_start_is_noticed_after_its_first_picture() {
        let (many, few) = (demo(RenderSettings::MAX_SAMPLES), demo(2));
        let pictures = Pictures::new();
        let mut job = ViewJob::spawn(order(&few, &pictures, turned(0.0)), Cards::default()).unwrap();
        let mut told = Told::default();
        told.finish(&job);
        for round in 0..12 {
            // Its samples take many times longer than what follows.
            let mut long = order(&many, &pictures, turned(0.0));
            (long.look.options.width, long.look.options.height) = (400, 300);
            assert!(job.send(ViewOrder::Scene(Box::new(long)), 1));
            thread::sleep(Duration::from_micros(200) * round);
            assert!(job.send(ViewOrder::Scene(Box::new(order(&few, &pictures, turned(0.0)))), 1));
            told.finish(&job);
            assert!(
                told.starts
                    .iter()
                    .flat_map(|start| &start.samples)
                    .all(|&n| n < RenderSettings::MAX_SAMPLES)
            );
        }
    }

    #[test]
    fn only_the_first_picture_is_not_cut_short() {
        let (orders, inbox) = mpsc::channel();
        let run = Slot::default();
        let mut job = ViewJob {
            orders,
            updates: mpsc::channel().1,
            run: Arc::clone(&run),
            started: Instant::now(),
            total: 1,
            busy: true,
            sent: 0,
            followed: 0,
        };
        let control = Arc::clone(&locked(&run).control);
        let mut moved = || job.send(ViewOrder::Camera(render_camera(&turned(0.0)), RenderWith::Automatic), 1);
        locked(&run).first = true;
        assert!(moved() && !control.is_cancelled());
        locked(&run).first = false;
        assert!(moved() && control.is_cancelled());
        assert_eq!(inbox.try_iter().count(), 2);
        // The end of a start before those is not the end.
        assert!(job.is_behind());
        job.restarted(1);
        assert!(job.is_behind());
        job.restarted(2);
        assert!(!job.is_behind());
        // The view going away stops that too.
        *locked(&run) = Run {
            first: true,
            ..Run::default()
        };
        drop(job);
        assert!(locked(&run).control.is_cancelled());
    }

    #[test]
    fn the_card_rests_when_nothing_changes_for_a_while() {
        let (doc, pictures) = (demo(4), Pictures::new());
        let rests = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let counted = Arc::clone(&rests);
        let cards = played(move |_| {
            Ok(Played {
                rests: Arc::clone(&counted),
                ..working(1 << 20)
            })
        });
        let mut job = with_ready(order(&doc, &pictures, turned(0.0)), cards);
        let mut told = Told::default();
        told.finish(&job);
        let deadline = Instant::now() + Duration::from_secs(20);
        while rests.load(Ordering::Relaxed) == 0 {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(5));
        }
        assert!(job.send(ViewOrder::Camera(render_camera(&turned(0.5)), RenderWith::Automatic), 1));
        let start = told.finish(&job);
        assert_eq!(start.by, [RenderedBy::Card(PLAYED.to_owned())]);
        assert_eq!(start.last, anew(order(&doc, &pictures, turned(0.5))));
    }

    /// The grey pictures deformers read are made again for another picture.
    #[test]
    fn a_displace_deformer_shows_its_new_picture() {
        let mut doc = Document::new("relief");
        small(&mut doc, 4);
        let texture = doc.scene.textures_mut().insert(Texture::linked("height.png".into()));
        let ball = doc
            .scene
            .insert(Node::new("Ball", ObjectKindTag::Sphere.default_kind()));
        let mut kind = ObjectKindTag::Displace.default_kind();
        if let ObjectKind::Displace {
            displace,
            texture: slot,
        } = &mut kind
        {
            (displace.source, displace.height) = (grid4d_geom::deformers::DisplaceSource::Texture, 60.0);
            *slot = Some(texture);
        }
        doc.scene.insert_child(ball, Node::new("Displace", kind)).unwrap();
        let height = |grey: u8| {
            let texels = Texels::Linear8([grey, grey, grey, 255].repeat(4).into());
            let mut pictures = Pictures::new();
            pictures.insert(texture, Arc::new(Picture::new(2, 2, texels).unwrap()));
            pictures
        };
        let (low, high) = (height(0), height(255));
        let mut job = ViewJob::spawn(order(&doc, &low, turned(0.0)), Cards::default()).unwrap();
        let mut told = Told::default();
        let before = told.finish(&job).last.clone();
        let scene = order(&doc, &high, turned(0.0));
        assert!(job.send(ViewOrder::Scene(Box::new(scene)), 1));
        let after = told.finish(&job).last.clone();
        assert_ne!(before, after, "it moves the surface");
        assert_eq!(after, anew(order(&doc, &high, turned(0.0))));
    }
}

#[cfg(test)]
#[path = "../../raytrace/examples/shared/scenes.rs"]
#[expect(dead_code, reason = "shared with the examples of the renderers")]
mod scenes;

/// How soon changes are seen on this machine's graphics card.
#[cfg(test)]
mod timing {
    use grid4d_scene::{ObjectKindTag, Passes, Tag};

    use super::*;

    /// `scene` in a view of 1280 × 720.
    fn order(scene: &scenes::Scene) -> ViewScene {
        ViewScene {
            scene: scene.doc.scene.clone(),
            pictures: scene.pictures.clone(),
            frame: 0,
            eye: Eye::Fixed(scene.camera),
            look: Look {
                options: scenes::options(scene, 1280, 720, 64, 0),
                replay: None,
                segments: None,
                passes: Passes::NONE,
                denoising: Denoising::Off,
                fps: 30,
                start: 0,
            },
            with: RenderWith::Automatic,
        }
    }

    /// Sends `order`; how long until its first picture is here, and that
    /// picture's samples.
    fn first_picture(job: &mut ViewJob, order: ViewOrder) -> (Duration, u32) {
        while job.updates.try_recv().is_ok() {}
        let sent = Instant::now();
        assert!(job.send(order, 1));
        let mut started = false;
        loop {
            match job.updates.recv_timeout(Duration::from_secs(60)).unwrap() {
                Update::Restart { .. } => started = true,
                Update::Pass { samples, .. } if started => return (sent.elapsed(), samples),
                _ => {}
            }
        }
    }

    /// The middle one of some, and the samples of the last.
    fn middle(times: impl Iterator<Item = (Duration, u32)>) -> String {
        let (mut times, samples): (Vec<_>, Vec<_>) = times.unzip();
        times.sort();
        let whole = if samples.last() == Some(&0) { " (small)" } else { "" };
        format!("{:.0} ms{whole}", times[times.len() / 2].as_secs_f64() * 1000.0)
    }

    #[test]
    #[ignore = "needs a graphics card, idle, and a release build"]
    fn how_soon_changes_are_seen() {
        let cards = Cards::of_this_machine();
        for make in [
            scenes::demo,
            scenes::studio,
            scenes::interior,
            scenes::pictured,
            scenes::daylight,
            scenes::wax,
            scenes::dense,
        ] {
            let mut scene = make();
            let began = Instant::now();
            let mut job = ViewJob::spawn(order(&scene), cards.clone()).unwrap();
            let (mut first, mut card) = (None, None);
            while card.is_none() {
                match job.updates.recv_timeout(Duration::from_secs(60)).unwrap() {
                    Update::Pass { .. } => first = first.or(Some(began.elapsed())),
                    Update::By(by) => card = Some((by, began.elapsed())),
                    // The processor had every sample before the card was ready.
                    Update::Done { .. } => {
                        thread::sleep(Duration::from_millis(100));
                        assert!(job.send(ViewOrder::Camera(scene.camera, RenderWith::Automatic), 1));
                    }
                    _ => {}
                }
            }
            // What was learnt about the scene's speed counts from the second on.
            first_picture(&mut job, ViewOrder::Scene(Box::new(order(&scene))));
            let step = |n: u8| f32::from(n) * 0.1;
            let camera = middle((0..5).map(|n| {
                let mut camera = scene.camera;
                camera.world.w_axis.x += step(n) * 20.0;
                first_picture(&mut job, ViewOrder::Camera(camera, RenderWith::Automatic))
            }));
            let painted = scene
                .doc
                .scene
                .iter()
                .filter_map(|(id, node)| {
                    Some((
                        id,
                        node.data.tags.iter().find_map(|tag| match tag {
                            Tag::Material(tag) => tag.material,
                            _ => None,
                        })?,
                    ))
                })
                .last();
            let colour = painted.map(|(_, material)| {
                middle((0..5).map(|n| {
                    let materials = scene.doc.scene.materials_mut();
                    materials.get_mut(material).unwrap().color = [step(n), 0.5, 0.3];
                    first_picture(&mut job, ViewOrder::Scene(Box::new(order(&scene))))
                }))
            });
            let nodes: Vec<_> = scene.doc.scene.iter().map(|(id, n)| (id, n.data.kind.tag())).collect();
            let mut moved = |id: Option<grid4d_scene::NodeId>| {
                id.map(|id| {
                    middle((0..5).map(|_| {
                        scene.doc.scene.get_mut(id).unwrap().data.transform.position.x += 3.0;
                        first_picture(&mut job, ViewOrder::Scene(Box::new(order(&scene))))
                    }))
                })
            };
            let light = moved(
                nodes
                    .iter()
                    .find(|(_, tag)| *tag == ObjectKindTag::Light)
                    .map(|(id, _)| *id),
            );
            let solid = [
                ObjectKindTag::Sphere,
                ObjectKindTag::Cube,
                ObjectKindTag::Polygon,
                ObjectKindTag::Torus,
            ];
            let object = moved(nodes.iter().find(|(_, tag)| solid.contains(tag)).map(|(id, _)| *id));
            println!(
                "{}: first {:?}, card {:?}; camera {camera}, colour {}, light {}, object {}",
                scene.name,
                first.unwrap_or_default(),
                card.unwrap(),
                colour.unwrap_or_default(),
                light.unwrap_or_default(),
                object.unwrap_or_default(),
            );
        }
    }
}
