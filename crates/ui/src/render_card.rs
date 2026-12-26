//! What renders render with: the graphics card while it can, else the
//! processor (see `docs/reference/render-gpu.md`). [`Cards`] is shared by the
//! editor and the render workers: a card is looked for by the first render
//! that wants one, on its own thread, and kept for the session. [`Device`]
//! is one render's choice, frame after frame.

use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use egui_wgpu::wgpu;
use grid4d_raytrace::{Progressive, RenderCamera, RenderControl, RenderOptions, RenderScene};
use grid4d_raytrace_gpu::{Choice, Frame, GpuError, GpuRenderer};
use serde::{Deserialize, Serialize};

use crate::i18n::{key, tr};

/// Preferences ▸ Render ▸ Render With.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RenderWith {
    /// The card when it can render the scene, else the processor.
    #[default]
    Automatic,
    /// The same, tried harder, and the Picture Viewer says why when it could not.
    GraphicsCard,
    /// Never the card.
    Processor,
}

impl RenderWith {
    pub const ALL: [Self; 3] = [Self::Automatic, Self::GraphicsCard, Self::Processor];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Automatic => key("Automatic"),
            Self::GraphicsCard => key("Graphics Card"),
            Self::Processor => key("Processor"),
        }
    }

    /// The ways to a card it takes, in order.
    const fn ways(self) -> &'static [usize] {
        match self {
            Self::Automatic => &[0],
            Self::GraphicsCard => &[0, 1],
            Self::Processor => &[],
        }
    }
}

/// How a card is reached, in the order they are tried.
const WAYS: [wgpu::Backends; 2] = [
    wgpu::Backends::VULKAN.union(wgpu::Backends::METAL),
    wgpu::Backends::DX12,
];

/// What rendered a frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenderedBy {
    /// The card of that name.
    Card(String),
    /// The processor, and why it was not the card (`None`: as was asked for).
    Processor(Option<GpuError>),
}

/// What a frame shows, through which camera, and how it is rendered.
#[derive(Clone, Copy)]
pub struct Shot<'a> {
    pub scene: &'a RenderScene,
    pub camera: &'a RenderCamera,
    pub options: &'a RenderOptions,
}

/// A graphics card, or what stands for one in tests.
pub trait Card: Send + Sync {
    fn name(&self) -> String;
    /// What it is reached through.
    fn backend(&self) -> String;
    /// Gets ready to add samples of `shot` to `picture`.
    ///
    /// # Errors
    ///
    /// When it cannot render them.
    fn frame(self: Arc<Self>, shot: Shot<'_>, picture: &Progressive) -> Result<Box<dyn CardFrame>, GpuError>;
    /// A render is over: gives back the memory kept from frame to frame.
    fn rest(&self);
}

/// A frame a card renders.
pub trait CardFrame: Send {
    /// Adds up to `count` samples per pixel of `shot`, the one the frame was
    /// made for; `false` if `control` was cancelled first.
    ///
    /// # Errors
    ///
    /// When the card fails: the picture must be dropped.
    fn add_samples(
        &mut self,
        shot: Shot<'_>,
        picture: &mut Progressive,
        count: u32,
        control: &RenderControl,
    ) -> Result<bool, GpuError>;
    /// The next frame on the same card, like [`Card::frame`]: what is there
    /// already and would be the same stays.
    ///
    /// # Errors
    ///
    /// Those of [`Card::frame`].
    fn next(self: Box<Self>, shot: Shot<'_>, picture: &Progressive) -> Result<Box<dyn CardFrame>, GpuError>;
    /// Asks this frame and those after it to stop within about `time` of being
    /// cancelled.
    fn answer_within(&mut self, time: Duration);
}

impl Card for GpuRenderer {
    fn name(&self) -> String {
        Self::name(self).to_owned()
    }

    fn backend(&self) -> String {
        match Self::backend(self).as_str() {
            "Dx12" => "DirectX 12".to_owned(),
            other => other.to_owned(),
        }
    }

    fn frame(self: Arc<Self>, shot: Shot<'_>, picture: &Progressive) -> Result<Box<dyn CardFrame>, GpuError> {
        let frame = Self::frame(&self, shot.scene, shot.camera, shot.options, picture)?;
        Ok(Box::new(frame))
    }

    fn rest(&self) {
        Self::rest(self);
    }
}

impl CardFrame for Frame {
    fn add_samples(
        &mut self,
        shot: Shot<'_>,
        picture: &mut Progressive,
        count: u32,
        control: &RenderControl,
    ) -> Result<bool, GpuError> {
        Self::add_samples(self, picture, shot.options, count, control)
    }

    fn next(self: Box<Self>, shot: Shot<'_>, picture: &Progressive) -> Result<Box<dyn CardFrame>, GpuError> {
        let frame = Self::next(*self, shot.scene, shot.camera, shot.options, picture)?;
        Ok(Box::new(frame))
    }

    fn answer_within(&mut self, time: Duration) {
        Self::answer_within(self, time);
    }
}

/// Opens the card reached the given way (its place in [`WAYS`]).
type Open = Arc<dyn Fn(usize) -> Result<Arc<dyn Card>, GpuError> + Send + Sync>;

/// What is known of a card reached one way.
#[derive(Clone, Default)]
enum Way {
    #[default]
    Untried,
    /// `proven`: it has rendered a frame already.
    Open { card: Arc<dyn Card>, proven: bool },
    /// Not used again in this session.
    Unusable(GpuError),
}

#[derive(Default)]
struct State {
    /// `None`: there are no cards (tests, unless they bring their own).
    open: Option<Open>,
    ways: [Way; WAYS.len()],
    /// Times a card failed during a render.
    failures: u32,
    /// What the user has not been told yet.
    news: Option<GpuError>,
}

/// A card that failed this often is not used again in this session.
const FAILURES: u32 = 2;

/// The session's graphics cards.
#[derive(Clone, Default)]
pub struct Cards(Arc<Mutex<State>>);

impl std::fmt::Debug for Cards {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Cards")
            .field(&self.status(RenderWith::GraphicsCard))
            .finish()
    }
}

impl Cards {
    /// The machine's cards, each opened when a render first wants it.
    #[must_use]
    pub fn of_this_machine() -> Self {
        Self::opened_by(Arc::new(|way| {
            let backends = WAYS.get(way).copied().unwrap_or(wgpu::Backends::empty());
            let card = GpuRenderer::new(Choice::Fastest, backends)?;
            log::info!("Renders with {} ({})", card.name(), card.backend());
            Ok(card as Arc<dyn Card>)
        }))
    }

    fn opened_by(open: Open) -> Self {
        Self(Arc::new(Mutex::new(State {
            open: Some(open),
            ..State::default()
        })))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The card `with` uses — its name and what it is reached through — or
    /// why there is none; `None` while no render has looked for one.
    #[must_use]
    pub fn status(&self, with: RenderWith) -> Option<Result<(String, String), GpuError>> {
        let state = self.state();
        let mut why = None;
        for &way in with.ways() {
            match &state.ways[way] {
                Way::Untried => return None,
                Way::Open { card, .. } => return Some(Ok((card.name(), card.backend()))),
                Way::Unusable(error) => {
                    why.get_or_insert_with(|| error.clone());
                }
            }
        }
        why.map(Err)
    }

    /// A failed trial or a card that failed, not told yet.
    #[must_use]
    pub fn take_news(&self) -> Option<GpuError> {
        self.state().news.take()
    }

    /// The card reached `way`, opened if it was not; and whether it has
    /// rendered before.
    fn card(&self, way: usize) -> Result<(Arc<dyn Card>, bool), GpuError> {
        let open = {
            let state = self.state();
            match &state.ways[way] {
                Way::Open { card, proven } => return Ok((Arc::clone(card), *proven)),
                Way::Unusable(error) => return Err(error.clone()),
                Way::Untried => state.open.clone(),
            }
        };
        // Not while holding the lock: the preferences show the status.
        let opened = open.map_or_else(
            || Err(GpuError::NoDevice("not looked for".to_owned())),
            |open| open(way),
        );
        let mut state = self.state();
        match opened {
            Ok(card) => {
                state.ways[way] = Way::Open {
                    card: Arc::clone(&card),
                    proven: false,
                };
                Ok((card, false))
            }
            Err(error) => {
                log::info!("Rendering on the graphics card: {error}");
                state.ways[way] = Way::Unusable(error.clone());
                Err(error)
            }
        }
    }

    fn proven(&self, way: usize) {
        if let Way::Open { proven, .. } = &mut self.state().ways[way] {
            *proven = true;
        }
    }

    /// Notes that the card reached `way` cannot be used: not again in this
    /// session, or, if it failed during a render, not before the next one.
    fn refuse(&self, way: usize, error: &GpuError) {
        log::warn!("Rendering on the graphics card: {error}");
        let mut state = self.state();
        let mut again = false;
        if !matches!(error, GpuError::Wrong(_)) {
            state.failures += 1;
            again = state.failures < FAILURES;
        }
        state.ways[way] = if again {
            Way::Untried
        } else {
            Way::Unusable(error.clone())
        };
        // The first time only: later the Picture Viewer's line says it.
        if state.failures <= 1 {
            state.news = Some(error.clone());
        }
    }
}

/// What one render renders its frames with.
pub(crate) struct Device {
    cards: Cards,
    with: RenderWith,
    /// The card failed during this render: the processor does the rest.
    failed: Option<GpuError>,
    /// The way to the card the current frame is rendered on.
    way: usize,
    /// The card that rendered the last frame a card did.
    card: Option<Arc<dyn Card>>,
    /// How soon frames stop when they are cancelled (`None`: as the card likes).
    answer: Option<Duration>,
}

impl Drop for Device {
    fn drop(&mut self) {
        self.rest();
    }
}

impl Device {
    pub fn new(cards: Cards, with: RenderWith) -> Self {
        Self {
            cards,
            with,
            failed: None,
            way: 0,
            card: None,
            answer: None,
        }
    }

    /// Its frames stop within about `time` of being cancelled.
    pub fn answering_within(mut self, time: Duration) -> Self {
        self.answer = Some(time);
        self
    }

    /// Another render begins: it may try a card again that failed in the one
    /// before.
    pub fn again(&mut self, with: RenderWith) {
        self.with = with;
        self.failed = None;
    }

    /// Whether the next frame asks a card, which may take a while.
    pub fn asks_a_card(&self) -> bool {
        let state = self.cards.state();
        let usable = |&way: &usize| !matches!(state.ways[way], Way::Unusable(_));
        self.failed.is_none() && state.open.is_some() && self.with.ways().iter().any(usable)
    }

    /// Nothing is rendered for a while: gives back the memory kept for the next
    /// frame.
    pub fn rest(&mut self) {
        if let Some(card) = self.card.take() {
            card.rest();
        }
    }

    /// Whether the next frame may wait for a card to be opened and tried.
    pub fn is_preparing(&self) -> bool {
        if self.failed.is_some() {
            return false;
        }
        let state = self.cards.state();
        let first = self.with.ways().iter().find_map(|&way| match &state.ways[way] {
            Way::Untried => Some(true),
            Way::Open { proven, .. } => Some(!proven),
            Way::Unusable(_) => None,
        });
        state.open.is_some() && first.unwrap_or(false)
    }

    /// The card's frame of `shot` for `picture` if a card can render it, and
    /// what renders it. `earlier`: the frame before, to keep what is the same.
    pub fn frame(
        &mut self,
        shot: Shot<'_>,
        picture: &Progressive,
        mut earlier: Option<Box<dyn CardFrame>>,
    ) -> (Option<Box<dyn CardFrame>>, RenderedBy) {
        if let Some(error) = &self.failed {
            return (None, RenderedBy::Processor(Some(error.clone())));
        }
        let mut why = None;
        for &way in self.with.ways() {
            let error = match self.cards.card(way) {
                Ok((card, _)) => {
                    let name = card.name();
                    // One of another card is of no use, and makes room.
                    let same = self.card.as_ref().is_some_and(|own| Arc::ptr_eq(own, &card));
                    let made = match earlier.take().filter(|_| same) {
                        Some(earlier) => earlier.next(shot, picture),
                        None => Arc::clone(&card).frame(shot, picture),
                    };
                    match made {
                        Ok(mut frame) => {
                            if let Some(time) = self.answer {
                                frame.answer_within(time);
                            }
                            self.cards.proven(way);
                            self.way = way;
                            self.card = Some(card);
                            return (Some(frame), RenderedBy::Card(name));
                        }
                        Err(error @ (GpuError::TooLarge { .. } | GpuError::OutOfMemory)) => {
                            // The scene's doing, whatever way the card is reached.
                            return (None, RenderedBy::Processor(Some(error)));
                        }
                        Err(error) => {
                            self.cards.refuse(way, &error);
                            if matches!(error, GpuError::Failed(_)) {
                                self.failed = Some(error.clone());
                                return (None, RenderedBy::Processor(Some(error)));
                            }
                            error
                        }
                    }
                }
                Err(error) => error,
            };
            // The first way is the one to know about.
            why.get_or_insert(error);
        }
        (None, RenderedBy::Processor(why))
    }

    /// The card failed while it rendered a frame: the processor renders it
    /// again, and the frames after it.
    pub fn fail(&mut self, error: GpuError) -> RenderedBy {
        self.cards.refuse(self.way, &error);
        self.card = None;
        self.failed = Some(error.clone());
        RenderedBy::Processor(Some(error))
    }
}

/// Why a card did not render, for the user.
#[must_use]
pub fn reason(error: &GpuError) -> String {
    match error {
        GpuError::NoDevice(_) => tr("no graphics card can be used").to_owned(),
        GpuError::TooLarge { .. } | GpuError::OutOfMemory => {
            tr("the scene or the picture is too large for the graphics card").to_owned()
        }
        GpuError::Failed(_) => tr("the graphics card stopped working during a render").to_owned(),
        GpuError::Wrong(_) => tr("the graphics card failed its trial").to_owned(),
    }
}

/// The message for a card that is not used any more ([`Cards::take_news`]).
pub(crate) fn alert(error: &GpuError) -> crate::file::Alert {
    let message = match error {
        GpuError::Wrong(_) => tr(
            "Before its first render, Grid4D has the graphics card render a small test scene. The result was wrong, so the processor renders instead. A newer driver for the graphics card may help.",
        ),
        _ => tr(
            "The graphics card stopped working during a render. The processor renders the frame again and goes on with the rest, so nothing is lost.",
        ),
    };
    crate::file::Alert {
        title: key("The Graphics Card Is Not Used"),
        message: message.to_owned(),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    /// A card played by the processor: fails when `left` samples per pixel
    /// are used up.
    pub struct Played {
        pub left: Arc<Mutex<u32>>,
        /// What its trial says.
        pub trial: Result<(), GpuError>,
        /// Renders that ended.
        pub rests: Arc<AtomicU32>,
        /// Frames made from the one before.
        pub kept: Arc<AtomicU32>,
    }

    struct PlayedFrame(Arc<Played>);

    impl Card for Played {
        fn name(&self) -> String {
            "Played Card".to_owned()
        }

        fn backend(&self) -> String {
            "Tests".to_owned()
        }

        fn frame(self: Arc<Self>, _: Shot<'_>, _: &Progressive) -> Result<Box<dyn CardFrame>, GpuError> {
            self.trial.clone()?;
            Ok(Box::new(PlayedFrame(self)))
        }

        fn rest(&self) {
            self.rests.fetch_add(1, Ordering::Relaxed);
        }
    }

    impl CardFrame for PlayedFrame {
        fn add_samples(
            &mut self,
            shot: Shot<'_>,
            picture: &mut Progressive,
            count: u32,
            control: &RenderControl,
        ) -> Result<bool, GpuError> {
            let added = picture.add_samples(shot.scene, shot.camera, shot.options, count, control);
            let mut left = self.0.left.lock().unwrap();
            if *left < count {
                return Err(GpuError::Failed("unplugged".to_owned()));
            }
            *left -= count;
            Ok(added)
        }

        fn next(self: Box<Self>, shot: Shot<'_>, picture: &Progressive) -> Result<Box<dyn CardFrame>, GpuError> {
            self.0.kept.fetch_add(1, Ordering::Relaxed);
            Arc::clone(&self.0).frame(shot, picture)
        }

        fn answer_within(&mut self, _: Duration) {}
    }

    /// Cards that are opened as `open` says for each way.
    pub fn played(open: impl Fn(usize) -> Result<Played, GpuError> + Send + Sync + 'static) -> Cards {
        Cards::opened_by(Arc::new(move |way| Ok(Arc::new(open(way)?) as Arc<dyn Card>)))
    }

    /// A card that works for `samples` samples per pixel.
    pub fn working(samples: u32) -> Played {
        Played {
            left: Arc::new(Mutex::new(samples)),
            trial: Ok(()),
            rests: Arc::default(),
            kept: Arc::default(),
        }
    }

    fn frame(device: &mut Device) -> RenderedBy {
        let (scene, camera, options) = grid4d_raytrace::proof::scene();
        let shot = Shot {
            scene: &scene,
            camera: &camera,
            options: &options,
        };
        device.frame(shot, &Progressive::new(&options), None).1
    }

    #[test]
    fn a_card_that_fails_its_trial_is_told_once_and_the_next_way_tried() {
        let wrong = || GpuError::Wrong("off".to_owned());
        let cards = played(move |way| {
            Ok(Played {
                trial: if way == 0 { Err(wrong()) } else { Ok(()) },
                ..working(100)
            })
        });
        assert_eq!(cards.status(RenderWith::Automatic), None, "not looked for yet");

        let mut device = Device::new(cards.clone(), RenderWith::Automatic);
        assert!(device.is_preparing());
        assert_eq!(frame(&mut device), RenderedBy::Processor(Some(wrong())));
        assert_eq!(cards.take_news(), Some(wrong()));
        assert_eq!(cards.status(RenderWith::Automatic), Some(Err(wrong())));
        assert!(!device.is_preparing(), "it is not tried again");
        assert_eq!(frame(&mut device), RenderedBy::Processor(Some(wrong())));
        assert_eq!(cards.take_news(), None, "told once");

        // Graphics Card tries DirectX 12 too.
        let mut device = Device::new(cards.clone(), RenderWith::GraphicsCard);
        assert!(device.is_preparing());
        assert_eq!(frame(&mut device), RenderedBy::Card("Played Card".to_owned()));
        assert!(!device.is_preparing());
        let name = ("Played Card".to_owned(), "Tests".to_owned());
        assert_eq!(cards.status(RenderWith::GraphicsCard), Some(Ok(name)));

        let mut device = Device::new(cards, RenderWith::Processor);
        assert!(!device.is_preparing());
        assert_eq!(frame(&mut device), RenderedBy::Processor(None));
    }

    #[test]
    fn a_card_that_failed_is_looked_for_again_by_the_next_render_once() {
        let cards = played(|_| Ok(working(100)));
        let failed = || GpuError::Failed("reset".to_owned());
        for (round, news) in [Some(failed()), None].into_iter().enumerate() {
            let mut device = Device::new(cards.clone(), RenderWith::Automatic);
            assert!(matches!(frame(&mut device), RenderedBy::Card(_)), "round {round}");
            assert_eq!(device.fail(failed()), RenderedBy::Processor(Some(failed())));
            // The rest of its frames too.
            assert_eq!(frame(&mut device), RenderedBy::Processor(Some(failed())));
            assert_eq!(cards.take_news(), news, "round {round}");
        }
        let mut device = Device::new(cards, RenderWith::Automatic);
        assert_eq!(frame(&mut device), RenderedBy::Processor(Some(failed())));
    }

    #[test]
    fn a_card_rests_when_its_render_is_over() {
        let rests = Arc::new(AtomicU32::new(0));
        let counted = Arc::clone(&rests);
        let cards = played(move |_| {
            Ok(Played {
                rests: Arc::clone(&counted),
                ..working(100)
            })
        });
        let mut device = Device::new(cards.clone(), RenderWith::Automatic);
        for _ in 0..3 {
            assert!(matches!(frame(&mut device), RenderedBy::Card(_)));
        }
        assert_eq!(rests.load(Ordering::Relaxed), 0, "not between frames");
        drop(device);
        assert_eq!(rests.load(Ordering::Relaxed), 1);
        // One that rendered nothing on it leaves it alone.
        drop(Device::new(cards, RenderWith::Automatic));
        assert_eq!(rests.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn without_cards_the_processor_renders() {
        let mut device = Device::new(Cards::default(), RenderWith::Automatic);
        assert!(!device.is_preparing());
        assert!(matches!(
            frame(&mut device),
            RenderedBy::Processor(Some(GpuError::NoDevice(_)))
        ));
    }
}
