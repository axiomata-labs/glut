//! The one who paints a stranger's drawing: this program once more, started for nothing else. The libraries that read
//! an SVG were not made for one that means harm — a few hundred bytes keep them busy for ever, fill the memory or
//! break the process (security audit 2026-12-27) —, so they work where that costs nothing: a drawing that takes too
//! long, holds too much or goes too deep ends the painter, never Glut, and the next one gets a new painter.
//!
//! Glut writes a drawing to the painter's standard input and reads pixels from its standard output. The painter
//! is given none of its variables but those that lead to the system's typefaces, gives up its rights before
//! the first drawing (`ready`), and watches itself: a Glut that is gone leaves none behind. What it answers is a
//! stranger's word all the same, should a drawing have taken it over: Glut measures it and has a clock of its
//! own.

use std::io::{BufReader, BufWriter, Error, ErrorKind, Read, Result as Io, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::bounds;

/// What starts this program as the painter, before the version that started it.
const FLAG: &str = "--glut-paint";
/// A program put in this one's place meanwhile, by an update, may speak otherwise.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The variables a painter keeps: where the system and the user have their typefaces.
const KEPT: &[&str] = &[
    "HOME",
    "USERPROFILE",
    "SYSTEMROOT",
    "WINDIR",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_CACHE_HOME",
    "FONTCONFIG_FILE",
    "FONTCONFIG_PATH",
];

/// The stack a painter has: the libraries go one call deeper for every element in another.
const STACK: usize = 32 * 1024 * 1024;
/// How far past its end a call may reach: into the pages that guard it.
#[cfg(unix)]
const PAST_THE_STACK: usize = 1024 * 1024;
/// The most memory a painter holds at once, its typefaces' files apart.
const MOST_HELD: usize = 768 * 1024 * 1024;
/// How long a painter waits for another drawing before it ends, and how long it may take to be ready for the first.
const RESTS_AFTER: Duration = Duration::from_secs(60);
const READY_WITHIN: Duration = Duration::from_secs(60);
/// How much longer Glut waits for a painter to end by itself.
const LATE: Duration = Duration::from_secs(2);

/// The longest side of a picture, px.
pub(super) const LONGEST_SIDE: u16 = 8192;
/// The most bytes of a drawing and of a picture, and the most characters of a reason.
const MOST_WRITTEN: u32 = 8 * 1024 * 1024;
const MOST_PAINTED: u64 = 72 * 1024 * 1024;
const LONGEST_REASON: usize = 300;

/// How a painter ended.
const RESTED: i32 = 0;
const TOO_LONG: i32 = 71;
pub(super) const TOO_MUCH: i32 = 72;
const TOO_DEEP: i32 = 73;
const ANOTHER: i32 = 74;
const BROKEN: i32 = 75;
const OPEN: i32 = 76;
/// How Windows ends a program whose stack is full (`STATUS_STACK_OVERFLOW`).
const STACK_FULL: i32 = 0xC000_00FD_u32.cast_signed();

/// The room a picture has: how many pixels to a point it should have, and how many it may have along each side.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Room {
    pub scale: f32,
    pub widest: f32,
    pub highest: f32,
}

/// A drawing as pixels, and how large it says it is.
#[derive(Debug, Clone, PartialEq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    /// Four bytes a pixel, red first, each colour multiplied by its alpha.
    pub rgba: Vec<u8>,
    /// Its own size, in points.
    pub own: (f32, f32),
}

impl Pixels {
    /// The drawing on paper of this colour (`0xrrggbb`), with `around` pixels of it left on every side.
    pub fn on_paper(self, colour: u32, around: u32) -> Self {
        let [_, red, green, blue] = colour.to_be_bytes();
        let (width, height) = (self.width + 2 * around, self.height + 2 * around);
        let mut rgba = [red, green, blue, u8::MAX].repeat(width as usize * height as usize);
        let row = |width: u32| width as usize * 4;
        for (at, drawn) in self.rgba.chunks_exact(row(self.width)).enumerate() {
            let from = (at + around as usize) * row(width) + row(around);
            let under = &mut rgba[from..from + row(self.width)];
            let pairs = under.as_chunks_mut::<4>().0.iter_mut();
            for (under, over) in pairs.zip(drawn.as_chunks::<4>().0) {
                let through = u32::from(u8::MAX - over[3]);
                for part in 0..3 {
                    let shows = u32::from(under[part]) * through / u32::from(u8::MAX);
                    under[part] = over[part].saturating_add(u8::try_from(shows).unwrap_or(u8::MAX));
                }
            }
        }
        Self {
            width,
            height,
            rgba,
            own: self.own,
        }
    }

    /// The pixels with no colour multiplied by its alpha, as a file or a screen wants them.
    pub fn unmultiplied(mut self) -> Vec<u8> {
        for pixel in self.rgba.as_chunks_mut::<4>().0 {
            let alpha = u32::from(pixel[3]);
            for part in &mut pixel[..3] {
                let whole = (u32::from(*part) * 255).checked_div(alpha).unwrap_or(0);
                *part = u8::try_from(whole).unwrap_or(u8::MAX);
            }
        }
        self.rgba
    }
}

/// Glut's side: starts a painter for the first drawing, and another where one ended.
pub struct Painter {
    /// What to start, asked for anew each time: another program may lie there by then.
    program: Box<dyn Fn() -> Result<PathBuf, String> + Send>,
    /// How long one drawing may take.
    longest: Duration,
    /// How long Glut waits for a painter to be ready.
    pub ready_within: Duration,
    at_work: Option<AtWork>,
}

struct AtWork {
    process: Arc<Mutex<Child>>,
    asks: ChildStdin,
    answers: BufReader<ChildStdout>,
    /// Glut's clock is told what the painter does ([`stand_by`]).
    clock: Sender<Watch>,
}

impl Painter {
    /// A painter that is `program`, one that calls [`serve`]; it is given `longest` for each drawing.
    pub fn new(
        program: impl Fn() -> Result<PathBuf, String> + Send + 'static,
        longest: Duration,
    ) -> Self {
        Self {
            program: Box::new(program),
            longest,
            ready_within: READY_WITHIN,
            at_work: None,
        }
    }

    /// The drawing `svg` as pixels. Waits for them: never on the thread that draws the screen.
    ///
    /// # Errors
    ///
    /// In a few words why it is not drawn.
    pub fn paint(&mut self, svg: &str, room: Room) -> Result<Pixels, String> {
        let mut was_there = self.at_work.is_some();
        loop {
            let one = match self.at_work.take() {
                Some(one) => self.at_work.insert(one),
                None => self
                    .at_work
                    .insert(AtWork::start(&(self.program)()?, self.ready_within)?),
            };
            if let Ok(painted) = one.paint(svg, room, self.longest) {
                return painted;
            }
            // One from before that had just gone to rest did not see the drawing: a new one does. A new one rests for
            // no drawing, so none is started twice for the same.
            match self.at_work.take().and_then(AtWork::ended) {
                Some(RESTED) if std::mem::take(&mut was_there) => {}
                ended => return Err(reason(ended).into()),
            }
        }
    }
}

/// Why nothing came of a drawing whose painter ended so.
fn reason(ended: Option<i32>) -> &'static str {
    match ended {
        Some(TOO_LONG) => "the drawing takes too long to paint",
        Some(TOO_MUCH) => "the drawing needs too much memory",
        Some(TOO_DEEP | STACK_FULL) => "the drawing's parts lie too deep in each other",
        Some(ANOTHER) => "Glut was updated meanwhile: start it anew to see drawings",
        Some(OPEN) => "the system does not let Glut shut in the one who paints",
        // `BROKEN`, or whatever the system says of a process that ended by a signal.
        _ => "the drawing broke the one who paints it",
    }
}

impl AtWork {
    fn start(program: &Path, ready_within: Duration) -> Result<Self, String> {
        let kept = KEPT
            .iter()
            .filter_map(|name| Some((name, std::env::var_os(name)?)));
        let mut process = Command::new(program)
            .args([FLAG, VERSION])
            .env_clear()
            .envs(kept)
            .current_dir(program.parent().unwrap_or(program))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| format!("the one who paints did not start: {err}"))?;
        let ends = process.stdin.take().zip(process.stdout.take());
        let (asks, answers) = ends.ok_or("the one who paints did not start")?;
        let process = Arc::new(Mutex::new(process));
        let (clock, told) = channel();
        let stands_by = std::thread::Builder::new().name("glut-painter".into());
        let watched = Arc::clone(&process);
        stands_by
            .spawn(move || stand_by(&watched, &told, ready_within))
            .map_err(|err| format!("the one who paints did not start: {err}"))?;
        Ok(Self {
            process,
            asks,
            answers: BufReader::new(answers),
            clock,
        })
    }

    /// An error of the outer kind says that the painter is gone.
    fn paint(&mut self, svg: &str, room: Room, longest: Duration) -> Io<Result<Pixels, String>> {
        let size = u32::try_from(svg.len()).map_err(|_| ErrorKind::InvalidInput)?;
        self.clock.send(Watch::Begins(longest)).ok();
        let mut asks = BufWriter::new(&mut self.asks);
        asks.write_all(&size.to_le_bytes())?;
        for number in [room.scale, room.widest, room.highest, longest.as_secs_f32()] {
            asks.write_all(&number.to_le_bytes())?;
        }
        asks.write_all(svg.as_bytes())?;
        asks.flush()?;
        drop(asks);
        let painted = painted(&mut self.answers, room);
        self.clock.send(Watch::Rests).ok();
        painted
    }

    /// Waits for its end, which its closed input brings where it is not there yet, and says how it was.
    fn ended(self) -> Option<i32> {
        let Self { process, asks, .. } = self;
        drop(asks);
        let begun = Instant::now();
        while begun.elapsed() < LATE {
            if let Some(ended) = held(&process).try_wait().ok()? {
                return ended.code();
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        end(&process);
        None
    }
}

/// Glut's own clock: a painter that did not end itself in time is ended, and one gone to rest is no longer kept
/// in the system's books. It stands by as long as Glut has that painter.
fn stand_by(process: &Mutex<Child>, told: &Receiver<Watch>, ready_within: Duration) {
    let mut waits = ready_within + LATE;
    loop {
        waits = match told.recv_timeout(waits) {
            Ok(Watch::Begins(longest)) => ready_within + longest + LATE,
            Ok(Watch::Rests) => RESTS_AFTER + LATE,
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => return end(process),
        };
    }
}

fn end(process: &Mutex<Child>) {
    let mut process = held(process);
    // Where it has ended already, both say so and no more.
    process.kill().and_then(|()| process.wait()).ok();
}

fn held(process: &Mutex<Child>) -> MutexGuard<'_, Child> {
    process.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a painter answers. One that was taken over says anything: no side is longer than `room` has it, but for the
/// pixel a side is rounded up to.
fn painted(from: &mut impl Read, room: Room) -> Io<Result<Pixels, String>> {
    let is_painted = number(from)? == 1;
    if !is_painted {
        let size = number(from)? as usize;
        let mut reason = vec![0; size.min(4 * LONGEST_REASON)];
        from.read_exact(&mut reason)?;
        return Ok(Err(String::from_utf8_lossy(&reason).into_owned()));
    }
    let (width, height) = (number(from)?, number(from)?);
    let own = (length(from)?, length(from)?);
    let is_side = |side: u32, longest: f32| {
        let longest = longest.min(LONGEST_SIDE.into()).ceil() + 1.;
        side > 0 && f64::from(side) <= f64::from(longest)
    };
    let is_length = |length: f32| length.is_finite() && length > 0.;
    if !is_side(width, room.widest)
        || !is_side(height, room.highest)
        || !is_length(own.0)
        || !is_length(own.1)
    {
        return Err(Error::from(ErrorKind::InvalidData));
    }
    let size = u64::from(width) * u64::from(height) * 4;
    if size > MOST_PAINTED {
        return Err(Error::from(ErrorKind::InvalidData));
    }
    let mut rgba = vec![0; usize::try_from(size).map_err(|_| ErrorKind::InvalidData)?];
    from.read_exact(&mut rgba)?;
    Ok(Ok(Pixels {
        width,
        height,
        rgba,
        own,
    }))
}

fn number(from: &mut impl Read) -> Io<u32> {
    let mut bytes = [0; 4];
    from.read_exact(&mut bytes)?;
    Ok(u32::from_le_bytes(bytes))
}

fn length(from: &mut impl Read) -> Io<f32> {
    number(from).map(f32::from_bits)
}

/// Works as the painter where this program was started as one, and says with what it ends; `None` where it was not.
/// Called before anything else in `main`: `ready` is done before the first drawing and counts for none — it reads what
/// every drawing needs and gives up the process's rights, or there is no painter —, `paint` makes the pixels.
pub fn serve(
    ready: fn() -> Result<(), String>,
    paint: fn(&str, Room) -> Result<Pixels, String>,
) -> Option<i32> {
    let mut asked = std::env::args_os().skip(1);
    if asked.next()? != FLAG {
        return None;
    }
    if asked.next().is_none_or(|version| version != VERSION) {
        return Some(ANOTHER);
    }
    bounds::hold_at_most(MOST_HELD);
    leave_quietly();
    let (tells, told) = channel();
    let painter = std::thread::Builder::new().stack_size(STACK);
    let painter = painter.spawn(move || {
        let top = 0_u8;
        STACK_BEGINS.store((&raw const top).addr(), Relaxed);
        if ready().is_err() {
            leave(OPEN);
        }
        // An end of either side ends the painter: there is nobody left to tell.
        tells.send(Watch::Rests).ok();
        work(paint, &tells).ok();
    });
    if painter.is_err() {
        return Some(TOO_MUCH);
    }
    // This thread watches the other: no loop there keeps it from ending the process.
    let mut waits = (READY_WITHIN, TOO_LONG);
    loop {
        waits = match told.recv_timeout(waits.0) {
            Ok(Watch::Begins(longest)) => (longest, TOO_LONG),
            Ok(Watch::Rests) => (RESTS_AFTER, RESTED),
            Err(RecvTimeoutError::Timeout) => leave(waits.1),
            // Glut is gone, or the thread broke: it is no rest, which would have a painter started again.
            Err(RecvTimeoutError::Disconnected) => return Some(BROKEN),
        };
    }
}

/// What the painting thread tells the one that watches it.
enum Watch {
    /// A drawing, which may take that long.
    Begins(Duration),
    Rests,
}

fn work(paint: fn(&str, Room) -> Result<Pixels, String>, tells: &Sender<Watch>) -> Io<()> {
    let mut asks = std::io::stdin().lock();
    let mut answers = BufWriter::new(std::io::stdout().lock());
    let told = |watch| {
        tells
            .send(watch)
            .map_err(|_| Error::from(ErrorKind::BrokenPipe))
    };
    loop {
        let size = number(&mut asks)?;
        let room = Room {
            scale: length(&mut asks)?,
            widest: length(&mut asks)?,
            highest: length(&mut asks)?,
        };
        let longest = Duration::try_from_secs_f32(length(&mut asks)?);
        let longest = longest.map_err(|_| ErrorKind::InvalidData)?;
        if size > MOST_WRITTEN {
            return Err(ErrorKind::InvalidData.into());
        }
        let mut svg = vec![0; size as usize];
        asks.read_exact(&mut svg)?;
        let svg = String::from_utf8(svg).map_err(|_| ErrorKind::InvalidData)?;
        told(Watch::Begins(longest))?;
        let painted = paint(&svg, room);
        told(Watch::Rests)?;
        match painted {
            Ok(pixels) => {
                for number in [
                    1,
                    pixels.width,
                    pixels.height,
                    pixels.own.0.to_bits(),
                    pixels.own.1.to_bits(),
                ] {
                    answers.write_all(&number.to_le_bytes())?;
                }
                answers.write_all(&pixels.rgba)?;
            }
            Err(reason) => {
                let reason: String = reason.chars().take(LONGEST_REASON).collect();
                let size = u32::try_from(reason.len()).unwrap_or(0);
                answers.write_all(&0_u32.to_le_bytes())?;
                answers.write_all(&size.to_le_bytes())?;
                answers.write_all(reason.as_bytes())?;
            }
        }
        answers.flush()?;
    }
}

/// Ends the process at once, whatever its threads do.
pub(super) fn leave(code: i32) -> ! {
    #[cfg(unix)]
    // SAFETY: it takes a number, touches none of this program's memory and never comes back.
    unsafe {
        libc::_exit(code)
    }
    #[cfg(not(unix))]
    std::process::exit(code)
}

/// Where the painting thread's stack begins; it grows down from there.
static STACK_BEGINS: AtomicUsize = AtomicUsize::new(0);

/// Whether something at `address` is past the end of the painting thread's stack, or on it.
#[cfg(unix)]
fn is_the_stacks(address: usize) -> bool {
    let begins = STACK_BEGINS.load(Relaxed);
    begins
        .checked_sub(address)
        .is_some_and(|deep| deep <= STACK + PAST_THE_STACK)
}

/// Memory that is not there ends the painter with a code: no crash the system would tell the owner of. A stack that is
/// full is told from everything else.
fn leave_quietly() {
    #[cfg(unix)]
    {
        type Handler = extern "C" fn(libc::c_int, *mut libc::siginfo_t, *mut libc::c_void);
        extern "C" fn gone(_: libc::c_int, about: *mut libc::siginfo_t, _: *mut libc::c_void) {
            // SAFETY: the system hands a handler set with `SA_SIGINFO` what the signal is about.
            let address = unsafe { (*about).si_addr() }.addr();
            leave(if is_the_stacks(address) {
                TOO_DEEP
            } else {
                BROKEN
            });
        }
        let gone: Handler = gone;
        // SAFETY: the handler reads a number and ends the process, which a handler may; it runs on the stack Rust gives
        // each thread for it. The two calls read `action` alone, which is whole.
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = gone as libc::sighandler_t;
            action.sa_flags = libc::SA_ONSTACK | libc::SA_SIGINFO;
            libc::sigemptyset(&raw mut action.sa_mask);
            for signal in [libc::SIGSEGV, libc::SIGBUS] {
                libc::sigaction(signal, &raw const action, std::ptr::null_mut());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Pixels, Room, painted};

    #[test]
    fn a_painter_hands_back_no_more_than_the_room_it_was_given() {
        let room = Room {
            scale: 2.,
            widest: 3.,
            highest: 2.5,
        };
        let answers = |width: u32, height: u32| {
            let own = [2_f32, 1.].map(f32::to_le_bytes);
            let mut bytes: Vec<u8> = [1, width, height]
                .iter()
                .flat_map(|n| n.to_le_bytes())
                .collect();
            bytes.extend(own.iter().flatten());
            bytes.resize(bytes.len() + (width * height * 4) as usize, 0);
            painted(&mut bytes.as_slice(), room)
        };
        let whole = answers(4, 4).unwrap().unwrap();
        assert_eq!((whole.width, whole.height), (4, 4));
        for (width, height) in [(5, 1), (1, 5), (0, 1), (1, 0)] {
            assert!(answers(width, height).is_err(), "{width} × {height}");
        }
    }

    #[test]
    fn on_paper_what_shows_through_is_the_papers() {
        let drawn = Pixels {
            width: 2,
            height: 1,
            // Half see-through red, its colour multiplied by its alpha, and nothing.
            rgba: vec![0x80, 0, 0, 0x80, 0, 0, 0, 0],
            own: (1., 0.5),
        };
        assert_eq!(drawn.clone().unmultiplied(), [0xff, 0, 0, 0x80, 0, 0, 0, 0]);
        let large = drawn.on_paper(0x10_20_30, 3);
        assert_eq!((large.width, large.height), (8, 7));
        let at = |x: u32, y: u32| {
            let from = (y * large.width + x) as usize * 4;
            large.rgba[from..from + 4].to_vec()
        };
        assert_eq!(at(0, 0), [0x10, 0x20, 0x30, 0xff]);
        assert_eq!(at(3, 3), [0x80 + 0x07, 0x0f, 0x17, 0xff]);
        assert_eq!(at(4, 3), [0x10, 0x20, 0x30, 0xff]);
    }
}
