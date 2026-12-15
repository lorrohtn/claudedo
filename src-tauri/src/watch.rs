//! ClaudeDo's own eye on the screen, for one question only: has the screen
//! changed, and does it stand still again?
//!
//! Since 0.4.2. Claude waits for what takes long: a logon, a program that
//! starts, a page that loads. It has to say how long, it cannot know, and so
//! it says too much. While such a wait is on, ClaudeDo watches the screen
//! itself and ends the wait as soon as the screen has changed and stands
//! still again (engine.rs, `Listener::wait`). The asked time stays the
//! longest: a wait never takes longer than it did before.
//!
//! What is looked at: the one screen that holds the window in front, made
//! smaller by Windows to one eighth of its width and of its height. On a
//! screen of 1920 by 1200 that is 240 by 150 points. A window, a dialog or a
//! page that changes shows in it; text of an ordinary size cannot be read
//! from it. Such a picture is held in memory only: the newest one is kept to
//! lay the next one beside it, and with the end of the task it is gone. It is
//! never written to a file, never put in the log, never handed to Claude's
//! side and never sent anywhere. What goes on from here is a number: how many
//! points differ.
//!
//! What this file asks of Windows: which window is in front and which screen
//! it is on (as guard.rs does), and a copy of that screen, made smaller: the
//! screen's own device context, stretched into a small bitmap in memory. The
//! windows ClaudeDo draws over the screens while Claude works are left out of
//! every picture of the screen (veil.rs), so the line, the note and Claude's
//! pointer are not in it. The mouse pointer of Windows is never in such a
//! copy either.
//!
//! When it runs: only during a task, and only from the moment Claude has
//! looked at the screen or done something on it. One picture before each
//! thing Claude does and after each look, and about seven a second for as
//! long as a wait is on. With the switch in the settings off, nothing in
//! here runs at all and a wait takes as long as Claude asked for.
//!
//! The deciding (`Vigil`) and the comparing (`differ`) touch nothing of
//! Windows, so they are tested. Taking a picture (`see`) is run by no test.
//!
//! On macOS the window server is asked for a copy of the screen that holds
//! the window in front (guard.rs, `front_bounds`), and Core Graphics draws it
//! into a small picture in memory, an eighth of the screen's size in points
//! each way. That is only done where the user has already allowed ClaudeDo
//! to record the screen: ClaudeDo never asks for that permission from here.
//! Without it there is no picture, and a wait takes as long as Claude asked.

#[cfg(windows)]
use std::ffi::c_void;
use std::time::Duration;

#[cfg(windows)]
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetDC, GetMonitorInfoW, MonitorFromWindow, ReleaseDC, SelectObject, SetStretchBltMode, StretchBlt, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, COLORONCOLOR, DIB_RGB_COLORS, MONITORINFO, MONITOR_DEFAULTTOPRIMARY, SRCCOPY,
};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

/// How much smaller the picture is than the screen, each way.
const SHRINK: i32 = 8;
/// How far one colour of one point may be off before the point counts as
/// another: a far screen that is still being sharpened shifts its colours a
/// little without anything having happened.
const TOLERANCE: u8 = 16;
/// How often the screen is looked at while a wait is on.
pub const EVERY: Duration = Duration::from_millis(140);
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

/// One reduced picture of one screen. It lives in memory only.
#[derive(Clone)]
pub struct Picture {
    /// The edges of the screen it was taken of, on the desktop.
    screen: (i32, i32, i32, i32),
    wide: usize,
    high: usize,
    /// Four bytes a point: blue, green, red, and one that is not used.
    dots: Vec<u8>,
}

impl Picture {
    /// How many points it has.
    pub fn points(&self) -> usize {
        self.wide * self.high
    }

    #[cfg(test)]
    fn plain(wide: usize, high: usize, grey: u8) -> Self {
        Self { screen: (0, 0, wide as i32 * SHRINK, high as i32 * SHRINK), wide, high, dots: vec![grey; wide * high * 4] }
    }
}

/// How many points of two pictures differ. Pictures of two different screens
/// differ in every point: the window in front went to another screen.
pub fn differ(one: &Picture, other: &Picture) -> usize {
    if one.screen != other.screen || one.wide != other.wide || one.high != other.high || one.dots.len() != other.dots.len() {
        return one.points().max(other.points()).max(1);
    }
    one.dots.chunks_exact(4).zip(other.dots.chunks_exact(4)).filter(|(a, b)| (0..3).any(|colour| a[colour].abs_diff(b[colour]) > TOLERANCE)).count()
}

/// From how many points on a change counts at all. Less than this is a caret
/// that blinks or a clock that ticks.
fn noise(points: usize) -> usize {
    (points / 5000).max(4)
}

/// From how many points on a change is a large one: a hundredth of the screen.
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

impl End {
    /// What Claude reads when the wait is over. `asked`: how long it allowed,
    /// `took`: how long the wait lasted.
    pub fn told(self, asked: Duration, took: Duration) -> String {
        match self {
            End::Ready { small: false } => format!("Waited {} of the {} you allowed: the screen changed and stands still again.", span(took), span(asked)),
            End::Ready { small: true } => {
                format!("Waited {} of the {} you allowed: a small part of the screen changed and it stands still again. That may be only a step on the way.", span(took), span(asked))
            }
            End::Unchanged => format!("Waited the full {}: nothing on the screen changed in that time.", span(asked)),
            End::Changing => format!("Waited the full {}: the screen was still changing at the end.", span(asked)),
            End::Unwatched => format!("Waited {}.", span(asked)),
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
    /// which a small change is that action's own. `points`: how many points a
    /// picture has.
    pub fn new(far: bool, again: u32, echo: Duration, points: usize) -> Self {
        let times = 1u32 << again.min(4);
        let rest = if far { REST_FAR } else { REST_NEAR };
        Self { rest: (rest * times).min(MOST_REST), rest_small: ((rest + REST_MORE) * times).min(MOST_REST), echo, noise: noise(points), large: large(points), changed: false, was_large: false, moved: None }
    }

    /// One more picture, taken `at` this long after the wait began.
    /// `from_ground`: how many points differ from what the screen looked like
    /// before. `from_last`: how many differ from the picture before this one,
    /// and nothing for the first picture of the wait.
    pub fn see(&mut self, at: Duration, from_ground: usize, from_last: Option<usize>) -> Seen {
        // Nothing is known about the time before the first picture: the
        // screen counts as having moved just now.
        if from_last.is_none_or(|points| points >= self.noise) {
            self.moved = Some(at);
        }
        let mut fold = false;
        if from_ground >= self.large {
            self.changed = true;
            self.was_large = true;
        } else if from_ground >= self.noise {
            if !self.changed && at < self.echo {
                fold = true;
            } else {
                self.changed = true;
            }
        }
        let rest = if self.was_large { self.rest } else { self.rest_small };
        let still = at.saturating_sub(self.moved.unwrap_or(at));
        Seen { ready: self.changed && still >= rest, fold }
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

/// How many points a side of this many pixels becomes.
fn reduced(pixels: i32) -> usize {
    ((pixels + SHRINK - 1) / SHRINK).max(1) as usize
}

/// The screen that holds the window in front, as it is now, made small.
/// None: Windows did not give it.
#[cfg(windows)]
pub fn see() -> Option<Picture> {
    unsafe {
        let mut monitor = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        // no window in front: the screen Windows counts as the first
        if !GetMonitorInfoW(MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY), &mut monitor).as_bool() {
            return None;
        }
        let edges = monitor.rcMonitor;
        let (width, height) = (edges.right - edges.left, edges.bottom - edges.top);
        if width <= 0 || height <= 0 {
            return None;
        }
        let (wide, high) = (reduced(width), reduced(height));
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
                    SetStretchBltMode(memory, COLORONCOLOR);
                    let copied = StretchBlt(memory, 0, 0, wide as i32, high as i32, Some(screen), edges.left, edges.top, width, height, SRCCOPY | CAPTUREBLT).as_bool();
                    let _ = GdiFlush();
                    if copied {
                        let dots = std::slice::from_raw_parts(bits as *const u8, wide * high * 4).to_vec();
                        picture = Some(Picture { screen: (edges.left, edges.top, edges.right, edges.bottom), wide, high, dots });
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

/// The screen that holds the window in front, as it is now, made small.
/// None: ClaudeDo may not record the screen, or macOS did not give it.
#[cfg(target_os = "macos")]
pub fn see() -> Option<Picture> {
    use core_graphics::access::ScreenCaptureAccess;
    use core_graphics::base::{kCGBitmapByteOrder32Little, kCGImageAlphaNoneSkipFirst};
    use core_graphics::color_space::CGColorSpace;
    use core_graphics::context::{CGContext, CGInterpolationQuality};
    use core_graphics::display::{CGDirectDisplayID, CGDisplay, CGGetDisplaysWithRect};
    use core_graphics::geometry::{CGPoint, CGRect, CGSize};

    // only with the permission the user gave already; this never asks for it
    if !ScreenCaptureAccess.preflight() {
        return None;
    }
    // no window in front: the main screen
    let display = crate::guard::front_bounds()
        .and_then(|front| {
            let (mut id, mut count): (CGDirectDisplayID, u32) = (0, 0);
            let found = unsafe { CGGetDisplaysWithRect(front, 1, &mut id, &mut count) } == 0 && count > 0;
            found.then(|| CGDisplay::new(id))
        })
        .unwrap_or_else(CGDisplay::main);
    let edges = display.bounds();
    let (left, top) = (edges.origin.x.round() as i32, edges.origin.y.round() as i32);
    let (width, height) = (edges.size.width.round() as i32, edges.size.height.round() as i32);
    if width <= 0 || height <= 0 {
        return None;
    }
    let (wide, high) = (reduced(width), reduced(height));
    let image = display.image()?;
    // four bytes a point, in memory blue, green, red and one that is not used, as on Windows
    let mut small = CGContext::create_bitmap_context(None, wide, high, 8, wide * 4, &CGColorSpace::create_device_rgb(), kCGImageAlphaNoneSkipFirst | kCGBitmapByteOrder32Little);
    small.set_interpolation_quality(CGInterpolationQuality::CGInterpolationQualityNone);
    small.draw_image(CGRect::new(&CGPoint::new(0.0, 0.0), &CGSize::new(wide as f64, high as f64)), &image);
    let dots = small.data().get(..wide * high * 4)?.to_vec();
    Some(Picture { screen: (left, top, left + width, top + height), wide, high, dots })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: fn(u64) -> Duration = Duration::from_millis;
    /// A screen of 1920 by 1200, made small.
    const POINTS: usize = 240 * 150;

    /// A picture with `count` points of another colour, from the first point on.
    fn with(count: usize, grey: u8) -> Picture {
        let mut picture = Picture::plain(240, 150, 40);
        for dot in picture.dots.chunks_exact_mut(4).take(count) {
            dot[0] = grey;
            dot[1] = grey;
            dot[2] = grey;
        }
        picture
    }

    #[test]
    fn a_picture_is_an_eighth_of_the_screen_each_way() {
        assert_eq!((reduced(1920), reduced(1200)), (240, 150));
        assert_eq!((reduced(2560), reduced(1440)), (320, 180));
        // a screen that does not divide evenly loses nothing at its edge
        assert_eq!((reduced(1366), reduced(768)), (171, 96));
        assert_eq!(reduced(1), 1);
        assert_eq!(Picture::plain(240, 150, 0).points(), POINTS);
    }

    #[test]
    fn points_are_counted_when_they_really_differ() {
        let ground = with(0, 0);
        assert_eq!(differ(&ground, &ground.clone()), 0);
        assert_eq!(differ(&ground, &with(500, 200)), 500);
        // a colour that is a little off is the same point: a far screen being sharpened
        assert_eq!(differ(&ground, &with(500, 40 + TOLERANCE)), 0);
        assert_eq!(differ(&ground, &with(500, 40 + TOLERANCE + 1)), 500);
        // one colour of the three is enough
        let mut one = with(0, 0);
        one.dots[2] = 255;
        assert_eq!(differ(&ground, &one), 1);
        // the byte that is not a colour never counts
        let mut unused = with(0, 0);
        unused.dots[3] = 255;
        assert_eq!(differ(&ground, &unused), 0);
    }

    #[test]
    fn another_screen_differs_in_every_point() {
        let here = Picture::plain(240, 150, 40);
        let mut there = Picture::plain(240, 150, 40);
        there.screen = (1920, 0, 3840, 1200);
        assert_eq!(differ(&here, &there), POINTS);
        // and so does a screen of another size
        assert_eq!(differ(&here, &Picture::plain(320, 180, 40)), 320 * 180);
        assert_eq!(differ(&Picture::plain(320, 180, 40), &here), 320 * 180);
    }

    #[test]
    fn small_and_large_go_by_the_size_of_the_screen() {
        // 1920 by 1200: a caret or a clock is under 7 points, a hundredth of the screen is 360
        assert_eq!((noise(POINTS), large(POINTS)), (7, 360));
        // a small screen keeps a floor under both
        assert_eq!((noise(171 * 96), large(171 * 96)), (4, 164));
        assert_eq!((noise(100), large(100)), (4, 40));
        // a large one
        assert_eq!((noise(480 * 270), large(480 * 270)), (25, 1296));
    }

    #[test]
    fn a_wait_ends_when_the_screen_changed_and_stands_still() {
        // near, the first wait after an action, the echo long over
        let mut vigil = Vigil::new(false, 0, Duration::ZERO, POINTS);
        // nothing has happened yet
        assert_eq!(vigil.see(MS(0), 0, None), Seen { ready: false, fold: false });
        assert_eq!(vigil.see(MS(140), 0, Some(0)), Seen { ready: false, fold: false });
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
            assert!(!vigil.see(MS(n * 140), 3, Some(3)).ready);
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
        assert_eq!(vigil.see(MS(0), 30, None), Seen { ready: false, fold: true });
        // from here on the pictures are compared with that one, and nothing more happens for a while
        assert_eq!(vigil.see(MS(140), 0, Some(0)), Seen { ready: false, fold: false });
        assert!(!vigil.see(MS(2500), 0, Some(0)).ready);
        assert_eq!(vigil.end(false), End::Unchanged);
        // then the answer comes, after the echo: that counts
        assert!(!vigil.see(MS(2640), 80, Some(80)).ready);
        assert!(!vigil.see(MS(2640 + 1900), 80, Some(0)).ready);
        assert!(vigil.see(MS(2640 + 2000), 80, Some(0)).ready);

        // a large change is never an echo, however soon it comes
        let mut vigil = Vigil::new(false, 0, MS(300), POINTS);
        assert_eq!(vigil.see(MS(0), 4000, None), Seen { ready: false, fold: false });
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
    fn claude_is_told_how_a_wait_ended() {
        let five = Duration::from_secs(5);
        assert_eq!(End::Ready { small: false }.told(five, MS(1740)), "Waited 1.7 s of the 5 s you allowed: the screen changed and stands still again.");
        assert!(End::Ready { small: true }.told(five, MS(2000)).starts_with("Waited 2 s of the 5 s you allowed: a small part of the screen changed"));
        assert!(End::Ready { small: true }.told(five, MS(2000)).contains("only a step on the way"));
        assert_eq!(End::Unchanged.told(five, five), "Waited the full 5 s: nothing on the screen changed in that time.");
        assert_eq!(End::Changing.told(MS(2500), MS(2500)), "Waited the full 2.5 s: the screen was still changing at the end.");
        assert_eq!(End::Unwatched.told(five, five), "Waited 5 s.");
        // the log gets how it ended and nothing of the screen
        for end in [End::Ready { small: false }, End::Ready { small: true }, End::Unchanged, End::Changing, End::Unwatched] {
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
    }
}
