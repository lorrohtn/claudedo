//! ClaudeDo's own eye on the screen, for two questions: has the screen
//! changed, and does it stand still again? And, since 0.5.0, when Claude
//! asks for it: what text is on it (ocr.rs)?
//!
//! Since 0.4.2. Claude waits for what takes long: a logon, a program that
//! starts, a page that loads. It has to say how long, it cannot know, and so
//! it says too much. While such a wait is on, ClaudeDo watches the screen
//! itself and ends the wait as soon as the screen has changed and stands
//! still again (engine.rs, `Listener::wait`). The asked time stays the
//! longest: a wait never takes longer than it did before, except that a wait
//! for a text (since 0.5.0) can read the screen once more right at its end.
//! Since 0.5.0 a look
//! that follows an action is let through as soon as the screen has answered
//! it (`Calm`), and never later than before.
//!
//! What is looked at: the window in front, as far as it is on its screen,
//! at its full size and in grey. Until 0.5.0 it was the whole screen made
//! eight times smaller each way; a short word that appeared, such as Done or
//! a new prompt in a Remote Desktop window, fell between the points of such
//! a picture, and the wait ran its full time. Now every pixel counts. The
//! picture is cut into tiles of 16 pixels (more where Windows shows things
//! larger than normal), and what goes on is a number: how many tiles differ.
//! A few tiles that change and change back while a wait is on, such as a
//! blinking caret, a clock or a spinner that turns, are left out for the rest
//! of that wait (`Mask`).
//!
//! Such a picture is held in memory only: the newest one is kept to lay the
//! next one beside it, and with the end of the task it is gone. Text can be
//! read from it, in memory; it is never written to a file, never put in the
//! log, never handed to Claude's side and never sent anywhere. Only when
//! Claude asks for the text on the screen (read_text, or a wait for a text)
//! is a picture handed to the OCR of Windows itself, on this PC, and the text
//! it reads goes to Claude, as a screenshot would.
//!
//! What this file asks of Windows: which window is in front, its edges and
//! the screen it is on (as guard.rs does), and a copy of that part of the
//! screen: the screen's own device context, copied into a bitmap in memory.
//! The windows ClaudeDo draws over the screens while Claude works are left
//! out of every picture of the screen (veil.rs), so the line, the note and
//! Claude's pointer are not in it. The mouse pointer of Windows is never in
//! such a copy either.
//!
//! When it runs: only during a task, and only from the moment Claude has
//! looked at the screen or done something on it. One picture before each
//! thing Claude does and after each look, a few while a look waits for the
//! screen to answer, and about six a second for as long as a wait is on.
//! With the switch in the settings off, none of that runs: a wait takes as
//! long as Claude asked for and a look waits a fixed moment. read_text is
//! the one thing that still copies the window in front then, once, when
//! Claude asks for it (ocr.rs): it shows Claude no more than a Screenshot of
//! that window would.
//!
//! The deciding (`Vigil`, `Calm`, `Mask`) and the comparing (`changed`,
//! `differ`) touch nothing of Windows, so they are tested. Taking a picture
//! (`see`, `grab`) is run by no test.
//!
//! On macOS the window server is asked which window is in front (guard.rs,
//! `front_bounds`), and Core Graphics gives a copy of that part of its
//! screen, made as large as it is in points. That is only done where the
//! user has already allowed ClaudeDo to record the screen: ClaudeDo never
//! asks for that permission from here. Without it there is no picture, and a
//! wait takes as long as Claude asked.

#[cfg(windows)]
use std::ffi::c_void;
use std::time::Duration;

#[cfg(windows)]
use windows::Win32::Foundation::RECT;
#[cfg(windows)]
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
#[cfg(windows)]
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetDC, GetMonitorInfoW, MonitorFromRect, MonitorFromWindow, ReleaseDC, SelectObject, SetBrushOrgEx, SetStretchBltMode,
    StretchBlt, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HALFTONE, MONITORINFO, MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY, SRCCOPY,
};
#[cfg(windows)]
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowRect};

/// How far the grey of one pixel may be off before the pixel counts as
/// another: a far screen that is still being sharpened shifts its colours a
/// little without anything having happened.
const TOLERANCE: u8 = 24;

/// How many pixels of a tile have to differ before the tile counts as changed.
const TILE_PIXELS: usize = 2;

/// The side of a tile in pixels where Windows shows things at their normal
/// size. Where it shows them larger (150 %, 200 %), the tiles grow with it,
/// so a word covers about as many tiles on every screen.
const SMALLEST_TILE: usize = 16;

/// From how many tiles on a change counts at all. Less than this is a caret
/// or one digit of a clock; a short word such as Done is more.
pub const NOISE: usize = 3;

/// The same for a look that waits for the screen to answer (`Calm`): a caret
/// that jumps to the next line can touch four tiles, and must not let a look
/// through before the answer itself is there.
pub const CALM_NOISE: usize = 5;

/// How many tiles may change back in one picture and still be taken for
/// something that blinks. More than that is a dialog or a layer that went
/// away again (`Mask`).
const BLINK_MOST: usize = 12;

/// How often a tile has to change back before it is taken for something
/// that blinks: once is a status or a toast that came and went, and what
/// comes in its place next must still count.
const BLINKS: u8 = 2;

/// How often the screen is looked at while a wait is on.
pub const EVERY: Duration = Duration::from_millis(150);

/// How long the screen has to stand still after it answered an action before
/// a look is let through (`Calm`), on this PC itself and where a Remote
/// Desktop window is in front. Never longer than the hold of before 0.5.0
/// (engine.rs, `NEAR_SETTLE` and `FAR_SETTLE`), which stays the longest.
const CALM_NEAR: Duration = Duration::from_millis(200);

const CALM_FAR: Duration = Duration::from_millis(350);

/// How often the screen is looked at while a look waits for it to answer.
pub const CALM_EVERY: Duration = Duration::from_millis(40);

/// How long the screen has to stand still after it changed, on this PC itself
/// and where a Remote Desktop window is in front. Longer than the moment a
/// look gets after a click (engine.rs, `NEAR_SETTLE` and `FAR_SETTLE`): what
/// Claude waits for comes in steps more often than the answer to a click
/// does, and a wait that ends on a step in between costs Claude a look and a
/// thought, which is more than these parts of a second.
const REST_NEAR: Duration = Duration::from_millis(1000);

const REST_FAR: Duration = Duration::from_millis(1500);

/// After a change that is only small it has to stand still this much longer:
/// a small change is more often a step on the way than the end of it.
const REST_MORE: Duration = Duration::from_millis(500);

/// However often Claude waits again, the screen never has to stand still
/// longer than this.
const MOST_REST: Duration = Duration::from_secs(4);

/// For this long after Claude did something, a small change is what the
/// action itself shows: the letters that were typed, a button that lights up.
/// It does not count as what Claude waits for.
const ECHO_NEAR: Duration = Duration::from_millis(300);

const ECHO_FAR: Duration = Duration::from_millis(500);

/// A part of the desktop: left, top, right and bottom, in its pixels.
pub type Area = (i32, i32, i32, i32);

/// One picture of the window in front, at its full size and in grey. It
/// lives in memory only.
#[derive(Clone)]
pub struct Picture {
    /// The part of the desktop it shows.
    area: Area,
    /// The window that was in front when it was taken, by its number.
    window: isize,
    wide: usize,
    high: usize,
    /// The side of a tile, in pixels.
    tile: usize,
    /// One byte a pixel, row by row from the top.
    grey: Vec<u8>,
}

impl Picture {
    /// How many tiles it is cut into, across and down.
    fn tiles(&self) -> (usize, usize) {
        (self.wide.div_ceil(self.tile), self.high.div_ceil(self.tile))
    }

    /// How many tiles it has: what a change is counted in.
    pub fn points(&self) -> usize {
        let (across, down) = self.tiles();
        (across * down).max(1)
    }

    #[cfg(test)]
    fn plain(wide: usize, high: usize, grey: u8) -> Self {
        Self { area: (0, 0, wide as i32, high as i32), window: 0, wide, high, tile: SMALLEST_TILE, grey: vec![grey; wide * high] }
    }
}

/// The side of a tile for a screen Windows shows things on at this many dots
/// per inch (96 is normal size). Nothing known: normal size.
fn tile_for(dpi: u32) -> usize {
    (SMALLEST_TILE * dpi as usize / 96).max(SMALLEST_TILE)
}

/// Which tiles of two pictures differ. None: they are not of the same
/// window or not of the same part of the desktop, so they differ
/// everywhere: another window came to the front, also one that fills the
/// same part of the desktop, or the one in front moved or changed its size.
pub fn changed(one: &Picture, other: &Picture) -> Option<Vec<bool>> {
    if one.area != other.area || one.window != other.window || one.wide != other.wide || one.high != other.high || one.tile != other.tile || one.grey.len() != other.grey.len() {
        return None;
    }
    let (across, down) = one.tiles();
    let mut counts = vec![0usize; across * down];
    for (row, (a, b)) in one.grey.chunks_exact(one.wide).zip(other.grey.chunks_exact(one.wide)).enumerate() {
        let band = &mut counts[(row / one.tile) * across..][..across];
        for (count, (a, b)) in band.iter_mut().zip(a.chunks(one.tile).zip(b.chunks(one.tile))) {
            *count += a.iter().zip(b).filter(|(a, b)| a.abs_diff(**b) > TOLERANCE).count();
        }
    }
    Some(counts.into_iter().map(|count| count >= TILE_PIXELS).collect())
}

/// How many tiles of two pictures differ. Pictures of two different parts of
/// the desktop differ in every tile. The engine counts with a mask
/// (`Mask::count`); the tests count with this.
#[cfg(test)]
pub fn differ(one: &Picture, other: &Picture) -> usize {
    changed(one, other).map_or_else(|| one.points().max(other.points()), |tiles| tiles.iter().filter(|tile| **tile).count())
}

/// The tiles that changed and changed back while a wait is on, more than
/// once: a caret that blinks, a clock that ticks, a spinner that turns. For
/// the rest of that wait they no longer count. Only a few tiles at a time
/// are taken for that: a dialog or a layer over the whole page that goes
/// away again changes many tiles back at once, and what comes there next
/// still counts. So does what comes where a status or a toast went away once.
#[derive(Default)]
pub struct Mask {
    /// Which tiles differed from the picture before the wait, the last time.
    was: Vec<bool>,
    /// How often each tile changed back to it.
    back: Vec<u8>,
    /// Which tiles blink.
    blink: Vec<bool>,
    /// Which tiles have differed from it at all in this wait.
    touched: Vec<bool>,
}

impl Mask {
    /// One more look at which tiles differ from the picture before the wait.
    /// A tile that differed and is back the way it was, for the second
    /// time, blinks from now on. Gives back how many tiles differ for the
    /// first time in this wait: a change that creeps, such as a bar that
    /// grows a tile every second or two, reaches a new tile each time,
    /// where a caret or a clock changes the same tiles over and over.
    pub fn see(&mut self, from_ground: Option<&[bool]>) -> usize {
        let Some(tiles) = from_ground else { return 0 };
        if self.was.len() != tiles.len() {
            self.was = vec![false; tiles.len()];
            self.back = vec![0; tiles.len()];
            self.blink = vec![false; tiles.len()];
            self.touched = vec![false; tiles.len()];
        }
        let mut first = 0;
        for (touched, now) in self.touched.iter_mut().zip(tiles) {
            if *now && !*touched {
                *touched = true;
                first += 1;
            }
        }
        let back = self.was.iter().zip(tiles).filter(|(was, now)| **was && !**now).count();
        for (((was, times), blink), now) in self.was.iter_mut().zip(self.back.iter_mut()).zip(self.blink.iter_mut()).zip(tiles) {
            if *was && !*now && back <= BLINK_MOST {
                *times = times.saturating_add(1);
                if *times >= BLINKS {
                    *blink = true;
                }
            }
            *was = *now;
        }
        first
    }

    /// The picture before the wait is another one from now on: what differed
    /// from the old one says nothing about the new one. What blinks, blinks on.
    pub fn reground(&mut self) {
        self.was.iter_mut().for_each(|was| *was = false);
    }

    /// How many of these changed tiles count: all but the ones that blink.
    /// None: everything differs.
    pub fn count(&self, tiles: Option<&[bool]>, all: usize) -> usize {
        match tiles {
            None => all,
            Some(tiles) if tiles.len() != self.blink.len() => tiles.iter().filter(|tile| **tile).count(),
            Some(tiles) => tiles.iter().zip(&self.blink).filter(|(tile, blink)| **tile && !**blink).count(),
        }
    }
}

/// From how many tiles on a change is a large one: a hundredth of the window.
fn large(points: usize) -> usize {
    (points / 100).max(40)
}

/// How long after an action a small change still counts as that action's own.
pub fn echo(far: bool) -> Duration {
    if far {
        ECHO_FAR
    } else {
        ECHO_NEAR
    }
}

/// How long the screen stands still, changed and without the text Claude waits
/// for, before the first wait after an action ends.
const SETTLED: Duration = Duration::from_secs(15);
/// The same for a wait after that; and how long the first wait after an action
/// lasts at the most when nothing on the screen changes.
pub const IDLE: Duration = Duration::from_secs(60);

/// How a wait ended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    /// The screen changed and stood still again: the wait ended before its
    /// time. `small`: only a small part of the screen changed.
    Ready { small: bool },
    /// The time ran out and the screen never changed.
    Unchanged,
    /// The time ran out while the screen was changing, or had only just stopped.
    Changing,
    /// Nobody watched: the switch is off, nothing was done on the screen
    /// before this wait, or Windows gave no picture.
    Unwatched,
    /// The text Claude waited for is on the screen: the wait ended before
    /// its time (since 0.5.0).
    Found,
    /// The time ran out and the text Claude waited for did not appear.
    /// `changed`: the screen did change in that time.
    Missing { changed: bool },
    /// The time ran out before Windows had read the screen as it was during
    /// the wait: whether the text came is not known.
    Unread,
}

/// Seconds as a person writes them: "5 s", "1.5 s".
fn span(time: Duration) -> String {
    let tenths = (time.as_secs_f64() * 10.0).round() as u64;
    if tenths % 10 == 0 {
        format!("{} s", tenths / 10)
    } else {
        format!("{}.{} s", tenths / 10, tenths % 10)
    }
}

/// How long a wait took that ended without what Claude waited for: all of its
/// time, or less where waiting on without a look was of no use (`Vigil::idle`).
fn full(asked: Duration, took: Duration) -> String {
    if took + Duration::from_secs(1) < asked {
        format!("{} of the {} you allowed, and stopped there for you to look", span(took), span(asked))
    } else {
        format!("the full {}", span(asked))
    }
}

impl End {
    /// What Claude reads when the wait is over. `asked`: how long it allowed,
    /// `took`: how long the wait lasted.
    pub fn told(self, asked: Duration, took: Duration) -> String {
        match self {
            End::Ready { small: false } => format!("Waited {} of the {} you allowed: the screen changed and stands still again.", span(took), span(asked)),
            End::Ready { small: true } => {
                format!("Waited {} of the {} you allowed: a small part of the screen changed and it stands still again. That may be only a step on the way.", span(took), span(asked))
            }
            End::Unchanged => format!("Waited {}: nothing on the screen changed in that time.", full(asked, took)),
            End::Changing => format!("Waited the full {}: the screen was still changing at the end.", span(asked)),
            End::Unwatched => format!("Waited {}.", span(asked)),
            End::Found if took > asked => format!("Waited the full {} and read the screen once more at the end: the text you waited for is on the screen now.", span(asked)),
            End::Found => format!("Waited {} of the {} you allowed: the text you waited for is on the screen now.", span(took), span(asked)),
            End::Missing { changed: true } => format!("Waited {}: the text you waited for did not appear, though the screen changed.", full(asked, took)),
            End::Missing { changed: false } => format!("Waited {}: the text you waited for did not appear, and nothing on the screen changed.", full(asked, took)),
            End::Unread => format!("Waited the full {}: Windows did not finish reading the screen in that time, so it is not known whether the text came. Look at the screen.", span(asked)),
        }
    }

    /// The same in a few words, for the log: how it ended, never what was on the screen.
    pub fn logged(self) -> &'static str {
        match self {
            End::Ready { small: false } => "ended early, the screen changed and stood still",
            End::Ready { small: true } => "ended early, a small part of the screen changed and stood still",
            End::Unchanged => "ran out, the screen did not change",
            End::Changing => "ran out, the screen was still changing",
            End::Unwatched => "not watched",
            End::Found => "ended early, the text appeared",
            End::Missing { changed: true } => "ran out, the text did not appear while the screen changed",
            End::Missing { changed: false } => "ran out, the text did not appear and the screen did not change",
            End::Unread => "ran out, the screen could not be read in time",
        }
    }
}

/// What one more picture means for a wait.
#[derive(Debug, PartialEq)]
pub struct Seen {
    /// The screen changed and has stood still long enough: the wait is over.
    pub ready: bool,
    /// What changed is the action's own echo: this picture is what the next
    /// ones are compared with.
    pub fold: bool,
    /// The screen moved: this picture is the one the next ones are laid
    /// beside to see whether it moves on. Laid beside the picture of the last
    /// movement and not the last picture, so a change that creeps (a bar that
    /// grows a little each time, a text that comes in a letter at a time) adds
    /// up and counts as movement.
    pub moved: bool,
}

/// One wait, watched: what has been seen so far, in numbers.
pub struct Vigil {
    /// How long the screen has to stand still after a large change, and after a small one.
    rest: Duration,
    rest_small: Duration,
    /// Until this long after the wait began, a small change is the echo of
    /// what Claude just did.
    echo: Duration,
    noise: usize,
    large: usize,
    /// The screen differs from before the wait, now: a large change for the
    /// rest of the wait, a small one only while it is there.
    changed: bool,
    was_large: bool,
    /// When the screen last moved, counted from the start of the wait.
    moved: Option<Duration>,
}

impl Vigil {
    /// `far`: a Remote Desktop window is in front. `again`: how many waits
    /// came before this one without Claude doing anything in between; each
    /// doubles how long the screen has to stand still. `echo`: how much is
    /// left, at the start of this wait, of the moment after an action in
    /// which a small change is that action's own. `points`: how many tiles a
    /// picture has.
    pub fn new(far: bool, again: u32, echo: Duration, points: usize) -> Self {
        let times = 1u32 << again.min(4);
        let rest = if far { REST_FAR } else { REST_NEAR };
        Self { rest: (rest * times).min(MOST_REST), rest_small: ((rest + REST_MORE) * times).min(MOST_REST), echo, noise: NOISE, large: large(points), changed: false, was_large: false, moved: None }
    }

    /// One more picture, taken `at` this long after the wait began.
    /// `from_ground`: how many tiles differ from what the screen looked like
    /// before. `from_anchor`: how many differ from the picture of the last
    /// time the screen moved (`Seen::moved`), and nothing for the first
    /// picture of the wait.
    #[cfg(test)]
    pub fn see(&mut self, at: Duration, from_ground: usize, from_anchor: Option<usize>) -> Seen {
        self.see_new(at, from_ground, from_anchor, 0)
    }

    /// The same, with `new_tiles`: how many tiles differ from the picture
    /// before the wait for the first time in it (`Mask::see`). One such tile
    /// is enough for the screen to have moved, so a change that creeps
    /// slower than the noise keeps the wait going; it never ends one.
    pub fn see_new(&mut self, at: Duration, from_ground: usize, from_anchor: Option<usize>, new_tiles: usize) -> Seen {
        // Nothing is known about the time before the first picture: the
        // screen counts as having moved just now.
        let moved = from_anchor.is_none_or(|tiles| tiles >= self.noise) || new_tiles > 0;
        if moved {
            self.moved = Some(at);
        }
        let mut fold = false;
        let mut small = false;
        if from_ground >= self.large {
            self.was_large = true;
        } else if from_ground >= self.noise {
            if !self.changed && at < self.echo {
                fold = true;
            } else {
                small = true;
            }
        }
        // Since 0.5.0 a small change counts only while it is there: one that
        // went away again (a tooltip, a caret before it was left out) is not
        // what Claude waits for. A large change counts for the rest of the wait.
        self.changed = self.was_large || small;
        let rest = if self.was_large { self.rest } else { self.rest_small };
        let still = at.saturating_sub(self.moved.unwrap_or(at));
        Seen { ready: self.changed && still >= rest, fold, moved }
    }

    /// Has the screen changed since the wait began, as far as this wait knows?
    pub fn changed(&self) -> bool {
        self.changed
    }

    /// Is it of no use to wait on without a look (since 0.5.3)? `at`: how long
    /// the wait has lasted. `again`: how many waits came before this one
    /// without Claude doing anything in between. `text`: Claude waits for a
    /// text, and whether that text is on the screen already, not as a new one.
    ///
    /// The first wait after an action stops after a minute in which nothing
    /// happened, and a wait for a text soon after the screen came to rest
    /// without it: the text may have been read wrong, or was there before. So
    /// Claude looks once. When it then waits again, it knows what it waits for.
    pub fn idle(&self, at: Duration, again: u32, text: Option<bool>) -> bool {
        let still = at.saturating_sub(self.moved.unwrap_or_default());
        let settled = text.is_some_and(|there| self.changed || there);
        if settled {
            still >= if again == 0 { SETTLED } else { IDLE }
        } else {
            again == 0 && !self.changed && at >= IDLE
        }
    }

    /// How this wait ended. `early`: the last picture said the screen is ready.
    pub fn end(&self, early: bool) -> End {
        if early {
            End::Ready { small: !self.was_large }
        } else if self.changed {
            End::Changing
        } else {
            End::Unchanged
        }
    }
}

/// Where a look waits for the screen to answer what Claude did. It is let
/// through once the screen differs from before the action, by more than a
/// caret, and has stood still since; without that it waits as long as the
/// hold of before 0.5.0 (engine.rs). A small change in the first moment after
/// the action is the action's own echo (a button that lights up, the letters
/// that were typed) and does not let the look through by itself.
pub struct Calm {
    rest: Duration,
    echo: Duration,
    large: usize,
    moved: Option<Duration>,
}

impl Calm {
    /// `far`: a Remote Desktop window is in front. `echo`: how much is left
    /// of the moment after the action in which a small change is its own.
    /// `points`: how many tiles a picture has.
    pub fn new(far: bool, echo: Duration, points: usize) -> Self {
        Self { rest: if far { CALM_FAR } else { CALM_NEAR }, echo, large: large(points), moved: None }
    }

    /// One more picture, `at` this long after the look began to wait.
    /// `from_ground`: how many tiles differ from before the action.
    /// `from_anchor`: how many differ from the picture of the last movement,
    /// nothing for the first picture.
    pub fn see(&mut self, at: Duration, from_ground: usize, from_anchor: Option<usize>) -> Seen {
        let moved = from_anchor.is_none_or(|tiles| tiles >= CALM_NOISE);
        if moved {
            self.moved = Some(at);
        }
        let mut fold = false;
        // a change counts only while it is there
        let changed = if from_ground >= self.large {
            true
        } else if from_ground >= CALM_NOISE {
            fold = at < self.echo;
            !fold
        } else {
            false
        };
        let still = at.saturating_sub(self.moved.unwrap_or(at));
        Seen { ready: changed && still >= self.rest, fold, moved }
    }
}

/// The overlap of two parts of the desktop. None: they do not overlap.
fn overlap(one: Area, other: Area) -> Option<Area> {
    let area = (one.0.max(other.0), one.1.max(other.1), one.2.min(other.2), one.3.min(other.3));
    (area.2 > area.0 && area.3 > area.1).then_some(area)
}

/// The window in front, as far as it is on its screen; how many dots per
/// inch that screen shows things at, which is the size a word has in the
/// copy whatever the window itself was made for; and the window by its
/// number. The whole screen where there is no window in front, or none that
/// shows on it.
#[cfg(windows)]
fn front() -> Option<(Area, u32, isize)> {
    unsafe {
        let window = GetForegroundWindow();
        let mut monitor = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        // no window in front: the screen Windows counts as the first
        let on = MonitorFromWindow(window, MONITOR_DEFAULTTOPRIMARY);
        if !GetMonitorInfoW(on, &mut monitor).as_bool() {
            return None;
        }
        let screen = monitor.rcMonitor;
        let whole = (screen.left, screen.top, screen.right, screen.bottom);
        if whole.2 <= whole.0 || whole.3 <= whole.1 {
            return None;
        }
        let mut edges = RECT::default();
        let known = !window.is_invalid()
            && (DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, &mut edges as *mut RECT as *mut c_void, std::mem::size_of::<RECT>() as u32).is_ok() || GetWindowRect(window, &mut edges).is_ok());
        let area = if known { overlap((edges.left, edges.top, edges.right, edges.bottom), whole).unwrap_or(whole) } else { whole };
        let (mut dpi, mut down) = (0u32, 0u32);
        let dpi = if GetDpiForMonitor(on, MDT_EFFECTIVE_DPI, &mut dpi, &mut down).is_ok() && dpi > 0 { dpi } else { 96 };
        Some((area, dpi, window.0 as isize))
    }
}

/// A copy of this part of the desktop, made `wide` by `high` pixels, handed
/// to `take` as four bytes a pixel (blue, green, red and one that is not
/// used) while it is still in the memory Windows drew it into. None: Windows
/// did not give it.
#[cfg(windows)]
fn copy<T>(area: Area, wide: usize, high: usize, take: impl FnOnce(&[u8]) -> T) -> Option<(usize, usize, T)> {
    let (width, height) = (area.2 - area.0, area.3 - area.1);
    if width <= 0 || height <= 0 || wide == 0 || high == 0 || wide > 16_384 || high > 16_384 {
        return None;
    }
    unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() {
            return None;
        }
        let mut picture = None;
        let memory = CreateCompatibleDC(Some(screen));
        if !memory.is_invalid() {
            let shape = BITMAPINFO {
                // a height below zero: the first row in memory is the top row
                bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: wide as i32, biHeight: -(high as i32), biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            if let Ok(bitmap) = CreateDIBSection(Some(memory), &shape, DIB_RGB_COLORS, &mut bits, None, 0) {
                if !bits.is_null() {
                    let before = SelectObject(memory, bitmap.into());
                    let copied = if (wide, high) == (width as usize, height as usize) {
                        // Without CAPTUREBLT: with the desktop composed by Windows, windows
                        // drawn in layers are in the copy anyway, and that flag makes Windows
                        // hide and show the mouse pointer for every copy.
                        BitBlt(memory, 0, 0, wide as i32, high as i32, Some(screen), area.0, area.1, SRCCOPY).is_ok()
                    } else {
                        // larger or smaller, and smooth: text reads better that way
                        SetStretchBltMode(memory, HALFTONE);
                        let _ = SetBrushOrgEx(memory, 0, 0, None);
                        StretchBlt(memory, 0, 0, wide as i32, high as i32, Some(screen), area.0, area.1, width, height, SRCCOPY).as_bool()
                    };
                    let _ = GdiFlush();
                    if copied {
                        picture = Some((wide, high, take(std::slice::from_raw_parts(bits as *const u8, wide * high * 4))));
                    }
                    SelectObject(memory, before);
                }
                let _ = DeleteObject(bitmap.into());
            }
            let _ = DeleteDC(memory);
        }
        ReleaseDC(None, screen);
        picture
    }
}

/// The window in front, as far as it is on its screen; how large that screen
/// shows things (96: a point is a point); and the window by its number. The
/// whole main screen where there is no window in front.
#[cfg(target_os = "macos")]
fn front() -> Option<(Area, u32, isize)> {
    let Some((number, bounds)) = crate::guard::front_bounds() else {
        return Some((area_of(core_graphics::display::CGDisplay::main().bounds()), 96, 0));
    };
    on_screen(area_of(bounds)).map(|(area, _)| (area, 96, number))
}

/// Edges in points as whole numbers.
#[cfg(target_os = "macos")]
fn area_of(edges: core_graphics::geometry::CGRect) -> Area {
    let (left, top) = (edges.origin.x.round() as i32, edges.origin.y.round() as i32);
    (left, top, left + edges.size.width.round() as i32, top + edges.size.height.round() as i32)
}

/// The part of this area, in points, on the screen it covers most, and that screen.
#[cfg(target_os = "macos")]
fn on_screen(area: Area) -> Option<(Area, core_graphics::display::CGDisplay)> {
    use core_graphics::display::CGDisplay;
    CGDisplay::active_displays()
        .ok()?
        .into_iter()
        .map(CGDisplay::new)
        .filter_map(|display| overlap(area, area_of(display.bounds())).map(|part| (part, display)))
        .max_by_key(|(part, _)| i64::from(part.2 - part.0) * i64::from(part.3 - part.1))
}

/// A picture made `wide` by `high` pixels, as four bytes a pixel (blue,
/// green, red and one that is not used), from the top.
#[cfg(target_os = "macos")]
fn dots_of(image: &core_graphics::image::CGImage, wide: usize, high: usize) -> Option<Vec<u8>> {
    use core_graphics::base::{kCGBitmapByteOrder32Little, kCGImageAlphaNoneSkipFirst};
    use core_graphics::color_space::CGColorSpace;
    use core_graphics::context::{CGContext, CGInterpolationQuality};
    use core_graphics::geometry::{CGPoint, CGRect, CGSize};
    let mut drawn = CGContext::create_bitmap_context(None, wide, high, 8, wide * 4, &CGColorSpace::create_device_rgb(), kCGImageAlphaNoneSkipFirst | kCGBitmapByteOrder32Little);
    drawn.set_interpolation_quality(CGInterpolationQuality::CGInterpolationQualityLow);
    drawn.draw_image(CGRect::new(&CGPoint::new(0.0, 0.0), &CGSize::new(wide as f64, high as f64)), image);
    drawn.data().get(..wide * high * 4).map(<[u8]>::to_vec)
}

/// A copy of this part of the desktop, in points, made `wide` by `high`
/// pixels, handed to `take` as four bytes a pixel (blue, green, red and one
/// that is not used). None: ClaudeDo may not record the screen, or macOS did
/// not give it.
#[cfg(target_os = "macos")]
fn copy<T>(area: Area, wide: usize, high: usize, take: impl FnOnce(&[u8]) -> T) -> Option<(usize, usize, T)> {
    use core_graphics::access::ScreenCaptureAccess;
    use core_graphics::geometry::{CGPoint, CGRect, CGSize};

    if area.2 <= area.0 || area.3 <= area.1 || wide == 0 || high == 0 || wide > 16_384 || high > 16_384 {
        return None;
    }
    // only with the permission the user gave already; this never asks for it
    if !ScreenCaptureAccess.preflight() {
        return None;
    }
    let (part, display) = on_screen(area)?;
    let screen = display.bounds();
    // the part is given within its own screen
    let within = CGRect::new(
        &CGPoint::new(f64::from(part.0) - screen.origin.x, f64::from(part.1) - screen.origin.y),
        &CGSize::new(f64::from(part.2 - part.0), f64::from(part.3 - part.1)),
    );
    let image = display.image_for_rect(within)?;
    Some((wide, high, take(&dots_of(&image, wide, high)?)))
}

/// The part of this area that is on a screen, as on Windows. Claude gives it
/// in the pixels of its pictures; what comes back is in points.
#[cfg(target_os = "macos")]
pub fn on_a_screen(area: Area) -> Option<Area> {
    let scale = crate::guard::scale();
    let points = |pixels: i32| (f64::from(pixels) / scale).round() as i32;
    on_screen((points(area.0), points(area.1), points(area.2), points(area.3))).map(|(part, _)| part)
}

/// Four bytes a pixel made into one: how light it is.
fn grey_of(bgra: &[u8]) -> Vec<u8> {
    bgra.chunks_exact(4).map(|pixel| ((u32::from(pixel[2]) * 77 + u32::from(pixel[1]) * 150 + u32::from(pixel[0]) * 29) >> 8) as u8).collect()
}

/// The window in front, as it is now, in grey. None: Windows did not give it.
pub fn see() -> Option<Picture> {
    let (area, dpi, window) = front()?;
    let (wide, high, grey) = copy(area, (area.2 - area.0) as usize, (area.3 - area.1) as usize, grey_of)?;
    Some(Picture { area, window, wide, high, tile: tile_for(dpi), grey })
}

/// The part of the desktop the window in front shows, within its screen.
pub fn front_area() -> Option<Area> {
    front().map(|(area, ..)| area)
}

/// The part of this area that is on a screen: on the one it covers most, so
/// a part that runs over the edge between two screens is cut at that edge.
/// None: it is on no screen, also where it lies in a gap between screens of
/// different sizes.
#[cfg(windows)]
pub fn on_a_screen(area: Area) -> Option<Area> {
    unsafe {
        let edges = RECT { left: area.0, top: area.1, right: area.2, bottom: area.3 };
        let on = MonitorFromRect(&edges, MONITOR_DEFAULTTONULL);
        if on.0.is_null() {
            return None;
        }
        let mut monitor = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(on, &mut monitor).as_bool() {
            return None;
        }
        let screen = monitor.rcMonitor;
        overlap(area, (screen.left, screen.top, screen.right, screen.bottom))
    }
}

/// This part of the desktop as it is now, made `wide` by `high` pixels and
/// in colour: for the OCR of Windows (ocr.rs). Gives back its width, its
/// height and four bytes a pixel.
pub fn grab(area: Area, wide: usize, high: usize) -> Option<(usize, usize, Vec<u8>)> {
    copy(area, wide, high, <[u8]>::to_vec)
}

impl Picture {
    /// Its width and height in pixels.
    pub fn size(&self) -> (usize, usize) {
        (self.wide, self.high)
    }

    /// This picture as the OCR of Windows takes one (ocr.rs): four bytes a
    /// pixel, grey in all three colours and fully opaque, made `wide` by
    /// `high` pixels. Larger, every pixel is repeated; smaller, every pixel
    /// is the average of the ones it stands for. Gives back its width, its
    /// height and the bytes.
    pub fn for_reading(&self, wide: usize, high: usize) -> (usize, usize, Vec<u8>) {
        let (wide, high) = (wide.max(1), high.max(1));
        // the rows or columns of this picture one pixel of the copy stands for
        let span = |at: usize, of: usize, from: usize| -> (usize, usize) {
            let start = at * from / of;
            (start, ((at + 1) * from).div_ceil(of).clamp(start + 1, from.max(start + 1)))
        };
        let mut bgra = Vec::with_capacity(wide * high * 4);
        for y in 0..high {
            let (top, bottom) = span(y, high, self.high);
            for x in 0..wide {
                let (left, right) = span(x, wide, self.wide);
                let (mut sum, mut count) = (0u32, 0u32);
                for row in top..bottom.min(self.high) {
                    for column in left..right.min(self.wide) {
                        sum += u32::from(self.grey[row * self.wide + column]);
                        count += 1;
                    }
                }
                let grey = (sum / count.max(1)) as u8;
                bgra.extend_from_slice(&[grey, grey, grey, 255]);
            }
        }
        (wide, high, bgra)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: fn(u64) -> Duration = Duration::from_millis;
    /// A window of 1920 by 1200, in tiles of 16 pixels.
    const POINTS: usize = 120 * 75;

    /// A window of 1920 by 1200, all one grey.
    fn window() -> Picture {
        Picture::plain(1920, 1200, 40)
    }

    /// Draw a box of one-pixel lines, `wide` by `high`, from (left, top).
    fn draw_box(picture: &mut Picture, left: usize, top: usize, wide: usize, high: usize, grey: u8) {
        for x in left..left + wide {
            picture.grey[top * picture.wide + x] = grey;
            picture.grey[(top + high - 1) * picture.wide + x] = grey;
        }
        for y in top..top + high {
            picture.grey[y * picture.wide + left] = grey;
            picture.grey[y * picture.wide + left + wide - 1] = grey;
        }
    }

    /// A short word in thin strokes, the size of Done in a console: four
    /// letters of 7 by 12 pixels, 9 pixels apart.
    fn word(picture: &mut Picture, left: usize, top: usize) {
        for letter in 0..4 {
            draw_box(picture, left + letter * 9, top, 7, 12, 220);
        }
    }

    /// A caret of 2 by 18 pixels.
    fn caret(picture: &mut Picture, left: usize, top: usize, on: bool) {
        for y in top..top + 18 {
            for x in left..left + 2 {
                picture.grey[y * picture.wide + x] = if on { 230 } else { 40 };
            }
        }
    }

    #[test]
    fn a_picture_is_cut_into_tiles_that_grow_with_the_screen() {
        assert_eq!(window().tiles(), (120, 75));
        assert_eq!(window().points(), POINTS);
        // normal size, 125 %, 150 %, 200 %: a word covers as many tiles at every size
        assert_eq!((tile_for(96), tile_for(120), tile_for(144), tile_for(192)), (16, 20, 24, 32));
        assert_eq!(tile_for(0), SMALLEST_TILE);
        assert_eq!(tile_for(72), SMALLEST_TILE);
        // a window that does not divide evenly loses nothing at its edge
        assert_eq!(Picture::plain(1366, 768, 0).tiles(), (86, 48));
        assert_eq!(Picture::plain(1, 1, 0).points(), 1);
    }

    #[test]
    fn a_tile_changes_when_enough_of_its_pixels_really_differ() {
        let ground = window();
        assert_eq!(differ(&ground, &ground.clone()), 0);
        // one pixel off is noise, two in one tile are a change
        let mut one = window();
        one.grey[0] = 200;
        assert_eq!(differ(&ground, &one), 0);
        one.grey[1] = 200;
        assert_eq!(differ(&ground, &one), 1);
        // a grey that is a little off is the same pixel: a far screen being sharpened
        let mut soft = window();
        soft.grey.iter_mut().for_each(|pixel| *pixel = 40 + TOLERANCE);
        assert_eq!(differ(&ground, &soft), 0);
        soft.grey.iter_mut().for_each(|pixel| *pixel = 40 + TOLERANCE + 1);
        assert_eq!(differ(&ground, &soft), POINTS);
        // the tiles are told apart
        let tiles = changed(&ground, &one).unwrap();
        assert!(tiles[0] && tiles.iter().filter(|tile| **tile).count() == 1);
    }

    #[test]
    fn another_part_of_the_desktop_differs_in_every_tile() {
        let here = window();
        let mut there = window();
        there.area = (1920, 0, 3840, 1200);
        assert_eq!(changed(&here, &there), None);
        assert_eq!(differ(&here, &there), POINTS);
        // and so does a window of another size
        assert_eq!(differ(&here, &Picture::plain(800, 600, 40)), POINTS);
        assert_eq!(differ(&Picture::plain(800, 600, 40), &here), POINTS);
    }

    #[test]
    fn a_short_word_is_seen_wherever_it_lands() {
        // Done, a new prompt: before 0.5.0 such a word fell between the points of the small picture
        for left in 96..96 + 16 {
            for top in 48..48 + 16 {
                let mut now = window();
                word(&mut now, left, top);
                let tiles = differ(&window(), &now);
                assert!(tiles >= NOISE, "a word at {left}, {top} is {tiles} tiles");
                assert!(tiles < large(POINTS));
            }
        }
    }

    #[test]
    fn a_blinking_caret_is_left_out_once_it_blinked() {
        let ground = window();
        let mut mask = Mask::default();
        let mut on = window();
        // where it touches the most tiles: across a corner of four
        caret(&mut on, 111, 40, true);
        let first = changed(&ground, &on);
        mask.see(first.as_deref());
        // the first time it shows it counts
        assert!(mask.count(first.as_deref(), POINTS) > 0);
        // it goes out again: from now on it blinks
        let off = changed(&ground, &window());
        mask.see(off.as_deref());
        let again = changed(&ground, &on);
        mask.see(again.as_deref());
        // once back is not yet blinking: a status that went away once
        assert!(mask.count(again.as_deref(), POINTS) > 0);
        mask.see(off.as_deref());
        mask.see(again.as_deref());
        assert_eq!(mask.count(again.as_deref(), POINTS), 0);
        // a word somewhere else still counts in full
        let mut word_too = on.clone();
        word(&mut word_too, 600, 300);
        let both = changed(&ground, &word_too);
        assert_eq!(mask.count(both.as_deref(), POINTS), differ(&ground, &word_too) - differ(&ground, &on));
        // everything differs: everything counts
        assert_eq!(mask.count(None, POINTS), POINTS);
        // a new picture before the wait: what blinks, blinks on
        mask.reground();
        assert!(mask.was.iter().all(|was| !was));
        assert_eq!(mask.count(again.as_deref(), POINTS), 0);
    }

    #[test]
    fn a_layer_that_goes_away_again_does_not_blind_its_tiles() {
        // "Saving..." over the whole page, and then the page as it was
        let ground = window();
        let mut mask = Mask::default();
        let mut layer = window();
        for y in 200..600 {
            layer.grey[y * 1920 + 300..y * 1920 + 900].fill(120);
        }
        for _ in 0..3 {
            mask.see(changed(&ground, &layer).as_deref());
            mask.see(changed(&ground, &window()).as_deref());
        }
        // what comes in that place next still counts in full
        let mut saved = window();
        word(&mut saved, 500, 400);
        let tiles = changed(&ground, &saved);
        mask.see(tiles.as_deref());
        assert_eq!(mask.count(tiles.as_deref(), POINTS), differ(&ground, &saved));
        assert!(mask.blink.iter().all(|blink| !blink));
    }

    #[test]
    fn a_status_that_came_and_went_once_does_not_blind_its_place() {
        // "Saving..." for a moment, then "Saved" where it stood
        let ground = window();
        let mut mask = Mask::default();
        let mut saving = window();
        word(&mut saving, 400, 300);
        word(&mut saving, 440, 300);
        mask.see(changed(&ground, &saving).as_deref());
        mask.see(changed(&ground, &window()).as_deref());
        let mut saved = window();
        word(&mut saved, 404, 302);
        let tiles = changed(&ground, &saved);
        mask.see(tiles.as_deref());
        assert_eq!(mask.count(tiles.as_deref(), POINTS), differ(&ground, &saved));
        assert!(differ(&ground, &saved) >= NOISE);
    }

    /// A wait watched as `Listener::wait` watches it: pictures every 150 ms,
    /// counted with the mask. The time it was ready, if it was.
    fn watched(frames: &[Picture], far: bool) -> (Option<u64>, End) {
        let ground = window();
        let mut vigil = Vigil::new(far, 0, Duration::ZERO, POINTS);
        let mut mask = Mask::default();
        let mut anchor: Option<&Picture> = None;
        for (n, now) in frames.iter().enumerate() {
            let at = n as u64 * 150;
            let from_ground_tiles = changed(&ground, now);
            let new_tiles = mask.see(from_ground_tiles.as_deref());
            let from_ground = mask.count(from_ground_tiles.as_deref(), POINTS);
            let from_anchor = anchor.map(|before| mask.count(changed(before, now).as_deref(), POINTS));
            let seen = vigil.see_new(MS(at), from_ground, from_anchor, new_tiles);
            if seen.ready {
                return (Some(at), vigil.end(true));
            }
            if seen.moved {
                anchor = Some(now);
            }
        }
        (None, vigil.end(false))
    }

    #[test]
    fn a_bar_that_creeps_keeps_the_wait_going() {
        // a progress bar that grows half a tile each picture: two tiles a picture, under the noise
        let frames: Vec<Picture> = (0..80)
            .map(|n| {
                let mut frame = window();
                for y in 600..610 {
                    frame.grey[y * 1920 + 200..y * 1920 + 200 + 8 * n.min(50)].fill(200);
                }
                frame
            })
            .collect();
        let (ready, end) = watched(&frames, false);
        // it stops growing at 7.5 s: only after that can the wait be over
        let ready = ready.unwrap();
        assert!(ready >= 7500, "ready at {ready} while the bar still grew");
        assert_eq!(end, End::Ready { small: true });
    }

    #[test]
    fn a_bar_that_creeps_slowly_keeps_the_wait_going() {
        // a tile every 1.2 s, slower than three tiles in the time the screen
        // has to stand still: against the picture of the last movement alone
        // that looked still between two steps
        let frames: Vec<Picture> = (0..130)
            .map(|n| {
                let mut frame = window();
                let steps = (n / 8).min(10);
                for y in 600..610 {
                    frame.grey[y * 1920 + 200..y * 1920 + 216 + 16 * steps].fill(200);
                }
                frame
            })
            .collect();
        let (ready, end) = watched(&frames, false);
        // it stops growing at 12 s: only after that can the wait be over
        let ready = ready.unwrap();
        assert!(ready >= 12_000, "ready at {ready} while the bar still grew");
        assert_eq!(end, End::Ready { small: true });
    }

    #[test]
    fn another_window_in_the_same_place_is_all_changed() {
        let one = window();
        let mut other = window();
        other.window = 7;
        assert!(changed(&one, &other).is_none());
        assert_eq!(differ(&one, &other), POINTS);
    }

    #[test]
    fn a_blinking_caret_never_ends_a_wait() {
        // on for 4 pictures, off for 4: a caret that blinks about twice a second
        let frames: Vec<Picture> = (0..80)
            .map(|n| {
                let mut frame = window();
                caret(&mut frame, 111, 40, (n / 4) % 2 == 0);
                frame
            })
            .collect();
        assert_eq!(watched(&frames, false), (None, End::Unchanged));
    }

    #[test]
    fn a_word_that_appears_beside_a_blinking_caret_ends_the_wait() {
        let frames: Vec<Picture> = (0..80)
            .map(|n| {
                let mut frame = window();
                caret(&mut frame, 111, 40, (n / 4) % 2 == 0);
                if n >= 20 {
                    word(&mut frame, 400, 220);
                }
                frame
            })
            .collect();
        let (ready, end) = watched(&frames, false);
        assert_eq!(end, End::Ready { small: true });
        // the word came at 3 s, and a small change stands still 1.5 s
        let ready = ready.unwrap();
        assert!((4500..=5100).contains(&ready), "{ready}");
    }

    #[test]
    fn a_change_that_goes_away_again_does_not_end_a_wait() {
        // a tooltip shows for a second and goes
        let frames: Vec<Picture> = (0..40)
            .map(|n| {
                let mut frame = window();
                if (4..11).contains(&n) {
                    word(&mut frame, 700, 500);
                }
                frame
            })
            .collect();
        assert_eq!(watched(&frames, false), (None, End::Unchanged));
    }

    #[test]
    fn a_look_goes_once_the_screen_answered_and_stands_still() {
        let mut calm = Calm::new(false, Duration::ZERO, POINTS);
        // nothing yet
        assert!(!calm.see(MS(0), 0, None).ready);
        assert!(!calm.see(MS(40), 0, Some(0)).ready);
        // the screen answers
        assert!(calm.see(MS(80), 50, Some(50)).moved);
        assert!(!calm.see(MS(120), 60, Some(10)).ready);
        // and stands still
        assert!(!calm.see(MS(280), 60, Some(0)).ready);
        assert!(calm.see(MS(320), 60, Some(0)).ready);
        // on a far screen it stands still longer
        let mut far = Calm::new(true, Duration::ZERO, POINTS);
        assert!(!far.see(MS(0), 60, None).ready);
        assert!(!far.see(MS(300), 60, Some(0)).ready);
        assert!(far.see(MS(350), 60, Some(0)).ready);
    }

    #[test]
    fn a_caret_or_an_echo_does_not_let_a_look_through() {
        // a caret that jumps to the next line, across a corner of four tiles: no answer
        let mut caret = Calm::new(false, Duration::ZERO, POINTS);
        for n in 0..20 {
            assert!(!caret.see(MS(n * 40), 4, if n == 0 { None } else { Some(0) }).ready);
        }
        // the button that lights up right after the click is the click's own echo: folded in
        let mut echo = Calm::new(false, MS(300), POINTS);
        let first = echo.see(MS(0), 20, None);
        assert!(first.fold && !first.ready);
        assert!(!echo.see(MS(250), 20, Some(0)).ready);
        // a window that opens is an answer, however soon it comes
        let mut menu = Calm::new(false, MS(300), POINTS);
        assert!(!menu.see(MS(0), 500, None).fold);
        assert!(menu.see(MS(200), 500, Some(0)).ready);
        // an answer that went away again lets nothing through
        let mut gone = Calm::new(false, Duration::ZERO, POINTS);
        assert!(!gone.see(MS(0), 0, None).ready);
        assert!(!gone.see(MS(40), 20, Some(20)).ready);
        assert!(!gone.see(MS(80), 0, Some(20)).ready);
        assert!(!gone.see(MS(400), 0, Some(0)).ready);
    }

    #[test]
    fn a_picture_is_read_at_a_size_the_ocr_takes() {
        let mut wide = Picture::plain(4000, 100, 10);
        wide.grey[0] = 250;
        wide.grey[1] = 250;
        wide.grey[4000] = 250;
        wide.grey[4001] = 250;
        let (w, h, bgra) = wide.for_reading(2000, 50);
        assert_eq!((w, h, bgra.len()), (2000, 50, 2000 * 50 * 4));
        // a square of four becomes one, its average, grey in all colours and opaque
        assert_eq!(&bgra[..8], &[250, 250, 250, 255, 10, 10, 10, 255]);
        // what fits is read as it is
        let (w, h, _) = window().for_reading(1920, 1200);
        assert_eq!((w, h), (1920, 1200));
        // twice as large: every pixel four times, so small text reads as it does for read_text
        let mut small = Picture::plain(3, 2, 10);
        small.grey[0] = 250;
        let (w, h, bgra) = small.for_reading(6, 4);
        assert_eq!((w, h), (6, 4));
        let at = |x: usize, y: usize| bgra[(y * 6 + x) * 4];
        assert_eq!((at(0, 0), at(1, 0), at(0, 1), at(1, 1), at(2, 0), at(5, 3)), (250, 250, 250, 250, 10, 10));
        // a little smaller than it is: by the part it needs and no more (3440 wide fits in 2600)
        let ultra = Picture::plain(3440, 1440, 90);
        let (w, h, bgra) = ultra.for_reading(2600, 1088);
        assert_eq!((w, h), (2600, 1088));
        assert!(bgra.chunks_exact(4).all(|pixel| pixel == [90, 90, 90, 255]));
    }

    #[test]
    fn parts_of_the_desktop_overlap_or_not() {
        assert_eq!(overlap((0, 0, 1920, 1200), (100, 100, 900, 700)), Some((100, 100, 900, 700)));
        // a window that sticks out over the edge of its screen is cut at that edge
        assert_eq!(overlap((-8, -8, 1928, 1208), (0, 0, 1920, 1200)), Some((0, 0, 1920, 1200)));
        // a window far off, as a minimised one is
        assert_eq!(overlap((-32000, -32000, -31840, -31972), (0, 0, 1920, 1200)), None);
        assert_eq!(overlap((0, 0, 10, 10), (10, 0, 20, 10)), None);
    }

    #[test]
    fn small_and_large_go_by_the_size_of_the_window() {
        // a caret or a digit of a clock is under the noise on every window: tiles grow with the size Windows shows things at
        assert!(NOISE == 3 && CALM_NOISE > 4 && BLINK_MOST > 2 * 4);
        // 1920 by 1200: a hundredth of the window is 90 tiles
        assert_eq!(large(POINTS), 90);
        // a small window keeps a floor under it
        assert_eq!(large(25 * 19), 40);
        // a 4K screen at normal size
        assert_eq!(large(240 * 135), 324);
    }

    #[test]
    fn grey_is_how_light_a_pixel_is() {
        assert_eq!(grey_of(&[0, 0, 0, 0, 255, 255, 255, 0]), vec![0, 255]);
        // green weighs most, blue least
        assert!(grey_of(&[0, 255, 0, 0])[0] > grey_of(&[0, 0, 255, 0])[0]);
        assert!(grey_of(&[0, 0, 255, 0])[0] > grey_of(&[255, 0, 0, 0])[0]);
        // the byte that is not a colour never counts
        assert_eq!(grey_of(&[10, 10, 10, 255]), grey_of(&[10, 10, 10, 0]));
    }

    #[test]
    fn a_wait_ends_when_the_screen_changed_and_stands_still() {
        // near, the first wait after an action, the echo long over
        let mut vigil = Vigil::new(false, 0, Duration::ZERO, POINTS);
        // nothing has happened yet
        assert_eq!(vigil.see(MS(0), 0, None), Seen { ready: false, fold: false, moved: true });
        assert_eq!(vigil.see(MS(140), 0, Some(0)), Seen { ready: false, fold: false, moved: false });
        // a window opens: a large change, and the screen is moving
        assert!(!vigil.see(MS(280), 5000, Some(5000)).ready);
        assert!(!vigil.see(MS(420), 9000, Some(4000)).ready);
        // it stands still, but not long enough yet
        assert!(!vigil.see(MS(560), 9000, Some(0)).ready);
        assert!(!vigil.see(MS(1400), 9000, Some(0)).ready);
        // a second after the last move it is ready
        assert!(vigil.see(MS(1420), 9000, Some(0)).ready);
        assert_eq!(vigil.end(true), End::Ready { small: false });
    }

    #[test]
    fn a_screen_that_never_changes_takes_the_whole_wait() {
        let mut vigil = Vigil::new(true, 0, Duration::ZERO, POINTS);
        for n in 0..60 {
            // a caret that blinks is no change and no movement
            assert!(!vigil.see(MS(n * 140), 2, Some(2)).ready);
        }
        assert_eq!(vigil.end(false), End::Unchanged);
    }

    #[test]
    fn a_screen_that_keeps_moving_takes_the_whole_wait() {
        // a bar that fills, a wheel that turns: changed long ago, never still
        let mut vigil = Vigil::new(false, 0, Duration::ZERO, POINTS);
        for n in 0..60 {
            assert!(!vigil.see(MS(n * 140), 2000 + n as usize, Some(30)).ready);
        }
        assert_eq!(vigil.end(false), End::Changing);
    }

    #[test]
    fn a_small_change_has_to_stand_still_longer() {
        // one line of text came: small
        let mut near = Vigil::new(false, 0, Duration::ZERO, POINTS);
        assert!(!near.see(MS(0), 0, None).ready);
        assert!(!near.see(MS(140), 60, Some(60)).ready);
        assert!(!near.see(MS(140 + 1400), 60, Some(0)).ready);
        assert!(near.see(MS(140 + 1500), 60, Some(0)).ready);
        assert_eq!(near.end(true), End::Ready { small: true });
        // and on a far screen everything takes longer
        let mut far = Vigil::new(true, 0, Duration::ZERO, POINTS);
        assert!(!far.see(MS(0), 0, None).ready);
        assert!(!far.see(MS(140), 60, Some(60)).ready);
        assert!(!far.see(MS(140 + 1900), 60, Some(0)).ready);
        assert!(far.see(MS(140 + 2000), 60, Some(0)).ready);
        let mut far = Vigil::new(true, 0, Duration::ZERO, POINTS);
        assert!(!far.see(MS(0), 5000, None).ready);
        assert!(!far.see(MS(1400), 5000, Some(0)).ready);
        assert!(far.see(MS(1500), 5000, Some(0)).ready);
    }

    #[test]
    fn what_an_action_shows_of_itself_is_not_what_claude_waits_for() {
        // 400 ms of the echo are left when the wait begins
        let mut vigil = Vigil::new(true, 0, MS(400), POINTS);
        // the last letters that were typed arrive on the far screen: folded in
        assert_eq!(vigil.see(MS(0), 30, None), Seen { ready: false, fold: true, moved: true });
        // from here on the pictures are compared with that one, and nothing more happens for a while
        assert_eq!(vigil.see(MS(140), 0, Some(0)), Seen { ready: false, fold: false, moved: false });
        assert!(!vigil.see(MS(2500), 0, Some(0)).ready);
        assert_eq!(vigil.end(false), End::Unchanged);
        // then the answer comes, after the echo: that counts
        assert!(!vigil.see(MS(2640), 80, Some(80)).ready);
        assert!(!vigil.see(MS(2640 + 1900), 80, Some(0)).ready);
        assert!(vigil.see(MS(2640 + 2000), 80, Some(0)).ready);

        // a large change is never an echo, however soon it comes
        let mut vigil = Vigil::new(false, 0, MS(300), POINTS);
        assert_eq!(vigil.see(MS(0), 4000, None), Seen { ready: false, fold: false, moved: true });
        assert!(vigil.see(MS(1000), 4000, Some(0)).ready);
        // and once the screen has changed, nothing is folded in any more
        let mut vigil = Vigil::new(false, 0, MS(300), POINTS);
        assert!(!vigil.see(MS(0), 4000, None).fold);
        assert!(!vigil.see(MS(140), 30, Some(30)).fold);
    }

    #[test]
    fn waiting_again_asks_for_a_longer_rest() {
        // Claude looked, it was not there yet, and it waits once more
        let ready_at = |far: bool, again: u32, points: usize| {
            let mut vigil = Vigil::new(far, again, Duration::ZERO, POINTS);
            let mut at = 0;
            loop {
                if vigil.see(MS(at), points, if at == 0 { None } else { Some(0) }).ready {
                    return at;
                }
                at += 100;
            }
        };
        assert_eq!((ready_at(false, 0, 5000), ready_at(false, 1, 5000), ready_at(false, 2, 5000)), (1000, 2000, 4000));
        assert_eq!((ready_at(true, 0, 5000), ready_at(true, 1, 5000)), (1500, 3000));
        assert_eq!((ready_at(false, 0, 60), ready_at(false, 1, 60)), (1500, 3000));
        assert_eq!((ready_at(true, 0, 60), ready_at(true, 1, 60)), (2000, 4000));
        // never longer than four seconds, however often
        for again in [2, 3, 9, 40] {
            assert_eq!(ready_at(true, again, 5000), 4000, "{again}");
            assert_eq!(ready_at(false, again + 1, 60), 4000, "{again}");
        }
    }

    #[test]
    fn the_first_picture_cannot_vouch_for_the_time_before_it() {
        // the screen changed while Claude was thinking: at the start of the wait it is different already
        let mut vigil = Vigil::new(false, 0, Duration::ZERO, POINTS);
        assert!(!vigil.see(MS(0), 9000, None).ready);
        assert!(!vigil.see(MS(900), 9000, Some(0)).ready);
        assert!(vigil.see(MS(1000), 9000, Some(0)).ready);
    }

    #[test]
    fn a_wait_that_leads_nowhere_ends_for_a_look() {
        let s = Duration::from_secs;
        let vigil = |changed: bool, moved: u64| Vigil { changed, moved: Some(s(moved)), ..Vigil::new(false, 0, Duration::ZERO, 1000) };
        // nothing happens after an action: a minute, and after a look as long as Claude asks
        assert!(!vigil(false, 0).idle(s(59), 0, None) && vigil(false, 0).idle(s(60), 0, None));
        assert!(!vigil(false, 0).idle(s(239), 1, None) && !vigil(false, 0).idle(s(239), 1, Some(false)));
        // the screen came to rest without the text
        assert!(!vigil(true, 10).idle(s(24), 0, Some(false)) && vigil(true, 10).idle(s(25), 0, Some(false)));
        assert!(!vigil(true, 10).idle(s(69), 1, Some(false)) && vigil(true, 10).idle(s(70), 1, Some(false)));
        // the text was there already
        assert!(vigil(false, 0).idle(s(15), 0, Some(true)) && !vigil(false, 0).idle(s(15), 0, Some(false)));
        // a screen that keeps moving is left its time
        assert!(!vigil(true, 200).idle(s(201), 0, Some(false)));
        assert_eq!(End::Unchanged.told(s(240), s(60)), "Waited 60 s of the 240 s you allowed, and stopped there for you to look: nothing on the screen changed in that time.");
    }

    #[test]
    fn claude_is_told_how_a_wait_ended() {
        let five = Duration::from_secs(5);
        assert_eq!(End::Ready { small: false }.told(five, MS(1740)), "Waited 1.7 s of the 5 s you allowed: the screen changed and stands still again.");
        assert!(End::Ready { small: true }.told(five, MS(2000)).starts_with("Waited 2 s of the 5 s you allowed: a small part of the screen changed"));
        assert!(End::Ready { small: true }.told(five, MS(2000)).contains("only a step on the way"));
        assert_eq!(End::Unchanged.told(five, five), "Waited the full 5 s: nothing on the screen changed in that time.");
        assert_eq!(End::Changing.told(MS(2500), MS(2500)), "Waited the full 2.5 s: the screen was still changing at the end.");
        assert_eq!(End::Unwatched.told(five, five), "Waited 5 s.");
        assert_eq!(End::Found.told(five, MS(1200)), "Waited 1.2 s of the 5 s you allowed: the text you waited for is on the screen now.");
        assert!(End::Missing { changed: true }.told(five, five).contains("did not appear, though the screen changed"));
        assert!(End::Missing { changed: false }.told(five, five).contains("nothing on the screen changed"));
        // the log gets how it ended and nothing of the screen
        for end in [End::Ready { small: false }, End::Ready { small: true }, End::Unchanged, End::Changing, End::Unwatched, End::Found, End::Missing { changed: true }, End::Missing { changed: false }] {
            assert!(!end.logged().is_empty());
        }
        assert_eq!((span(MS(40)), span(MS(960)), span(Duration::from_secs(60))), ("0 s".to_string(), "1 s".to_string(), "60 s".to_string()));
    }

    #[test]
    fn the_rest_a_wait_asks_for_is_short_and_never_shorter_than_a_look_gets() {
        // a look after a click gets 600 ms on this PC and a second on a far screen (engine.rs)
        assert!(REST_NEAR >= MS(600) && REST_FAR >= MS(1000) && REST_FAR > REST_NEAR);
        // what the user asked for: a second or two is fine, more is not
        assert!(REST_FAR + REST_MORE <= Duration::from_secs(2));
        assert!(MOST_REST <= Duration::from_secs(4));
        assert!(echo(true) > echo(false) && echo(true) < REST_NEAR);
        // several pictures fit in the shortest rest
        assert!(EVERY * 3 < REST_NEAR);
        // a look that waits for the screen to answer never waits longer than the hold of before (engine.rs)
        assert!(CALM_NEAR < MS(600) && CALM_FAR < MS(1000) && CALM_FAR > CALM_NEAR);
        assert!(CALM_EVERY * 3 < CALM_NEAR);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_copy_on_a_mac_starts_at_the_top_and_blue_comes_first() {
        use core_graphics::base::{kCGBitmapByteOrder32Little, kCGImageAlphaNoneSkipFirst, kCGRenderingIntentDefault};
        use core_graphics::color_space::CGColorSpace;
        use core_graphics::data_provider::CGDataProvider;
        use core_graphics::image::CGImage;
        // four by four: the upper half red, the lower half blue
        let dots: Vec<u8> = (0..16).flat_map(|at| if at < 8 { [0u8, 0, 255, 255] } else { [255u8, 0, 0, 255] }).collect();
        let picture = CGImage::new(4, 4, 8, 32, 16, &CGColorSpace::create_device_rgb(), kCGBitmapByteOrder32Little | kCGImageAlphaNoneSkipFirst, &CGDataProvider::from_buffer(std::sync::Arc::new(dots)), false, kCGRenderingIntentDefault);
        let copy = dots_of(&picture, 2, 2).unwrap();
        assert_eq!(copy.len(), 16);
        assert!(copy[0] < 40 && copy[2] > 200, "{copy:?}");
        assert!(copy[8] > 200 && copy[10] < 40, "{copy:?}");
    }
}
