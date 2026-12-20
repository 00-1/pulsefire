//! What the pretend headset knows: one instance, one session, one player.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::{Mutex, MutexGuard};

use openxr_sys as sys;
use sys::{Posef, SessionState};

use crate::math;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place {
    Stage,
    Local,
    View,
    Hand(usize),
}

pub struct ActionDef {
    pub kind: sys::ActionType,
    pub subs: Vec<u64>,
}

/// What the script makes the next xrWaitFrame do, as a faulty runtime might.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum WaitFault {
    /// Fail it once with this code; the session stays.
    Fail(sys::Result),
    /// Return this many ms late, as in a compositor hitch.
    Stall(u64),
}

/// A frame runs wait, begin, end.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum FrameStep {
    Idle,
    Waited,
    Begun,
}

pub struct Swapchain {
    pub images: Vec<ash::vk::Image>,
    pub memory: Vec<ash::vk::DeviceMemory>,
    pub size: [u32; 2],
    pub next: u32,
    /// Acquired and not yet released, oldest first, and whether waited for.
    pub out: VecDeque<(u32, bool)>,
    pub last: Option<u32>,
}

pub struct Gpu {
    pub instance: ash::Instance,
    pub pdev: ash::vk::PhysicalDevice,
    pub device: ash::Device,
    pub queue: ash::vk::Queue,
    pub family: u32,
}

pub struct State {
    pub next_handle: u64,
    pub instance: Option<u64>,
    pub exts: HashSet<String>,
    pub paths: Vec<String>,
    pub events: VecDeque<sys::EventDataBuffer>,

    pub session: Option<u64>,
    pub state: SessionState,
    pub running: bool,
    pub exiting: bool,
    /// A runtime that never answers a request to exit.
    pub deaf: bool,
    /// What every call but the destroying ones answers once the runtime is
    /// gone: ERROR_SESSION_LOST or ERROR_INSTANCE_LOST.
    pub lost: Option<sys::Result>,
    /// The next frame wait fails or comes late, once.
    pub wait_fault: Option<WaitFault>,
    /// The session is lost at the next end of a drawn frame: after the game
    /// has submitted its GPU work and released the image, where a real
    /// runtime most often reports it.
    pub lose_at_end: bool,
    /// The next xrEndFrame with a layer is held this many ms inside the
    /// runtime, once: a compositor slow to take a drawn frame.
    pub end_hold: Option<u64>,
    /// An xrEndFrame is being held now.
    pub holding: bool,
    /// Kept out of sight by the script.
    pub hidden: bool,
    /// The game was told that events were lost in this session.
    pub events_lost: bool,
    pub gpu: Option<Gpu>,
    pub swapchains: HashMap<u64, Swapchain>,
    pub spaces: HashMap<u64, (Place, Posef)>,

    pub hz: f32,
    /// Asked for, and taken up by the next frame wait.
    pub hz_next: Option<f32>,
    pub frame: FrameStep,
    pub wake: i64,
    pub display: i64,

    pub actions: HashMap<u64, ActionDef>,
    pub sets: HashSet<u64>,
    pub attached: bool,
    /// Profile path to its (action, input path) pairs.
    pub bindings: BTreeMap<String, Vec<(u64, String)>>,
    /// Live inputs by path: value and when it changed.
    pub inputs: HashMap<String, (f32, i64)>,
    pub synced: HashMap<String, (f32, i64)>,
    pub before: HashMap<String, (f32, i64)>,
    pub active: [bool; 2],
    pub head: Posef,
    /// The cameras see the room; without it the last pose stays, untracked.
    pub tracked: bool,
    /// The headset knows where it is at all. Without it views and the VIEW
    /// space have no valid bits, as before tracking starts or when it is
    /// lost outright, not just dead-reckoned.
    pub located: bool,
    /// No views located for this frame had a valid pose: a layer drawn from
    /// them would show undefined poses.
    pub blind: bool,
    /// Views with a valid pose were located since the last frame ended.
    pub sighted: bool,
    pub hands: [Posef; 2],
    pub local: Posef,

    pub shot: Option<String>,
    pub counts: BTreeMap<&'static str, u64>,
    pub misuse: Vec<String>,
}

// SAFETY: the only raw pointers inside are the events' `next`, always null.
unsafe impl Send for State {}

static STATE: Mutex<Option<State>> = Mutex::new(None);

pub struct Guard(MutexGuard<'static, Option<State>>);
impl std::ops::Deref for Guard {
    type Target = State;
    fn deref(&self) -> &State {
        self.0.as_ref().unwrap()
    }
}
impl std::ops::DerefMut for Guard {
    fn deref_mut(&mut self) -> &mut State {
        self.0.as_mut().unwrap()
    }
}

pub fn state() -> Guard {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    g.get_or_insert_with(State::new);
    Guard(g)
}

pub fn now() -> i64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: valid out-pointer.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    #[allow(clippy::unnecessary_cast)]
    let ns = ts.tv_sec as i64 * 1_000_000_000 + ts.tv_nsec as i64;
    ns
}

impl State {
    fn new() -> State {
        State {
            next_handle: 1,
            instance: None,
            exts: HashSet::new(),
            paths: Vec::new(),
            events: VecDeque::new(),
            session: None,
            state: SessionState::UNKNOWN,
            running: false,
            exiting: false,
            deaf: false,
            lost: None,
            wait_fault: None,
            lose_at_end: false,
            end_hold: None,
            holding: false,
            hidden: false,
            events_lost: false,
            gpu: None,
            swapchains: HashMap::new(),
            spaces: HashMap::new(),
            hz: 72.0,
            hz_next: None,
            frame: FrameStep::Idle,
            wake: 0,
            display: 0,
            actions: HashMap::new(),
            sets: HashSet::new(),
            attached: false,
            bindings: BTreeMap::new(),
            inputs: HashMap::new(),
            synced: HashMap::new(),
            before: HashMap::new(),
            active: [true; 2],
            head: math::pose([0.0, 1.6, 0.0], 0.0, 0.0),
            tracked: true,
            located: true,
            blind: false,
            sighted: false,
            hands: [math::pose([-0.2, 1.3, -0.3], 0.0, 0.0), math::pose([0.2, 1.3, -0.3], 0.0, 0.0)],
            local: math::pose([0.0, 1.6, 0.0], 0.0, 0.0),
            shot: None,
            counts: BTreeMap::new(),
            misuse: Vec::new(),
        }
    }

    pub fn handle(&mut self) -> u64 {
        self.next_handle += 1;
        self.next_handle
    }

    pub fn count(&mut self, what: &'static str) {
        *self.counts.entry(what).or_default() += 1;
    }

    /// A call the game may not make while its own xrEndFrame is still
    /// running on another thread: OpenXR asks the caller to keep them apart.
    pub fn not_ending(&mut self, call: &str) {
        if self.holding {
            self.wrong(format!("{call} while a frame is still ending"));
        }
    }

    /// The game did something the specification forbids.
    pub fn wrong(&mut self, what: impl Into<String>) {
        let what = what.into();
        crate::log(&format!("MISUSE {what}"));
        if self.misuse.len() < 50 {
            self.misuse.push(what);
        }
    }

    pub fn event<T>(&mut self, e: T) {
        const { assert!(std::mem::size_of::<T>() <= std::mem::size_of::<sys::EventDataBuffer>()) };
        let mut b = sys::EventDataBuffer { ty: sys::EventDataBuffer::TYPE, next: std::ptr::null(), varying: [0; 4000] };
        // SAFETY: every event starts like the buffer (type, next) and fits in it.
        unsafe { (&mut b as *mut sys::EventDataBuffer).cast::<T>().write(e) };
        self.events.push_back(b);
    }

    /// The queue ran over: the game learns only how many events are gone.
    pub fn lose_events(&mut self) {
        let lost_event_count = self.events.len() as u32;
        self.events.clear();
        self.events_lost = true;
        self.event(sys::EventDataEventsLost { ty: sys::EventDataEventsLost::TYPE, next: std::ptr::null(), lost_event_count });
    }

    /// Out of sight but still running, until `show`.
    pub fn hide(&mut self) {
        self.hidden = true;
        if self.state == SessionState::FOCUSED {
            self.go(SessionState::VISIBLE);
        }
        self.go(SessionState::SYNCHRONIZED);
    }

    pub fn go(&mut self, to: SessionState) {
        let Some(session) = self.session else { return };
        if self.state == to {
            return;
        }
        crate::log(&format!("session {:?} -> {to:?}", self.state));
        self.state = to;
        self.event(sys::EventDataSessionStateChanged {
            ty: sys::EventDataSessionStateChanged::TYPE,
            next: std::ptr::null(),
            session: sys::Handle::from_raw(session),
            state: to,
            time: sys::Time::from_nanos(now()),
        });
    }

    /// Down the ladder to STOPPING, as when the app leaves the display.
    pub fn stop(&mut self) {
        if !self.running {
            return;
        }
        if self.state == SessionState::FOCUSED {
            self.go(SessionState::VISIBLE);
        }
        if self.state == SessionState::VISIBLE {
            self.go(SessionState::SYNCHRONIZED);
        }
        self.go(SessionState::STOPPING);
    }

    pub fn focused(&self) -> bool {
        self.running && self.state == SessionState::FOCUSED
    }

    pub fn path(&self, p: u64) -> Option<&str> {
        self.paths.get((p as usize).checked_sub(1)?).map(String::as_str)
    }

    pub fn make_path(&mut self, s: &str) -> u64 {
        let i = self.paths.iter().position(|p| p == s).unwrap_or_else(|| {
            self.paths.push(s.into());
            self.paths.len() - 1
        });
        i as u64 + 1
    }

    /// The controller the wearer holds: a Touch Plus if the game knows it.
    pub fn profile(&self) -> Option<&String> {
        ["touch_controller_plus", "oculus/touch_controller"].iter().find_map(|n| self.bindings.keys().find(|k| k.ends_with(n)))
    }

    pub fn sources(&self, action: u64, sub: u64) -> Vec<&str> {
        let hand = self.path(sub).unwrap_or("");
        let all = self.profile().and_then(|p| self.bindings.get(p));
        all.into_iter().flatten().filter(|(a, p)| *a == action && p.starts_with(hand)).map(|(_, p)| p.as_str()).collect()
    }

    pub fn world(&self, space: u64) -> Option<(Posef, bool)> {
        let (place, offset) = *self.spaces.get(&space)?;
        let (at, on) = match place {
            Place::Stage => (Posef::IDENTITY, true),
            Place::Local => (self.local, true),
            Place::View => (self.head, self.located),
            Place::Hand(h) => (self.hands[h], self.active[h] && self.focused()),
        };
        Some((math::compose(at, offset), on))
    }

    pub fn set(&mut self, path: &str, v: f32) {
        let t = now();
        let e = self.inputs.entry(path.into()).or_insert((0.0, t));
        if e.0 != v {
            *e = (v, t);
        }
    }
}

pub fn hand_of(path: &str) -> Option<usize> {
    if path.starts_with("/user/hand/left") {
        Some(0)
    } else if path.starts_with("/user/hand/right") {
        Some(1)
    } else {
        None
    }
}
