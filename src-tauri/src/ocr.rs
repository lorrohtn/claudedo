//! Reading the text on the screen, with the OCR that comes with Windows
//! (Windows.Media.Ocr, the same that the Snipping Tool reads text with).
//! Since 0.5.0.
//!
//! Two things use it, and only when Claude asks for them:
//!   - read_text: Claude gets the text in the window in front, read on this
//!     PC. Reading the output of a command or a message that way is quicker
//!     than a picture, and the text goes to Claude as a picture of it would.
//!   - a wait for a text (wait with until_text): the wait ends the moment
//!     that text is on the screen once more than it was before Claude's
//!     last action, such as Done, a new prompt or Ready (`rose`). Nothing of
//!     what was read goes to Claude then: only whether the text came.
//!
//! What is read: for read_text the window in front, as far as it is on its
//! screen (watch.rs, `grab`); for a wait the grey pictures watch.rs takes
//! anyway. Both are made twice as large first where that fits, so small
//! text reads too. read_text reads whatever is open there, as a picture of
//! the screen shows it (since 0.5.2; up to 0.5.1 nothing was read while
//! 1Password or its Windows Hello prompt was in front). The same goes for
//! the pictures a wait takes for itself (engine.rs, `shoot`). The pictures
//! and the text stay in memory. The text is never written to a file and never
//! put in the log: the log gets how many lines were read and how long it
//! took. Nothing in here goes over the network: the OCR of Windows runs on
//! this PC, with the languages the user has installed for it.
//!
//! The reading is done on one thread of its own, with one OCR engine, for as
//! long as ClaudeDo runs. A reading that takes longer than its time is
//! called off, and the Esc stop is heard while it runs.
//!
//! Finding a text in what was read (`count`, `rose`) touches nothing of
//! Windows and is tested. Reading (`read`) is run by no test.
//!
//! On macOS the text recognition of macOS itself does the reading, on the
//! Mac as well (the Vision framework, `vision` below). It cannot be called
//! off halfway: a reading that runs out of its time is left behind.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

#[cfg(windows)]
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
#[cfg(windows)]
use windows::Media::Ocr::OcrEngine;
#[cfg(windows)]
use windows::Storage::Streams::DataWriter;
#[cfg(windows)]
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

use crate::{log, watch};

/// The longest a reading may take before ClaudeDo calls it off.
pub const LONGEST: Duration = Duration::from_secs(10);

/// How long a reading that ran out of time may take to stop, before its
/// thread is taken to hang.
const LET_GO: Duration = Duration::from_millis(200);

/// How many pixels a picture may have, at most, before it is read at its own
/// size instead of twice as large: about a whole screen of 1920 by 1200.
const MOST_PIXELS_TO_GROW: usize = 2_400_000;

/// What Claude reads when Windows cannot read text on this PC.
#[cfg(windows)]
pub const NO_OCR: &str = "Windows could not start its text recognition on this PC: no language for it is installed, or it is not available. Look with a Screenshot instead.";
#[cfg(not(windows))]
#[allow(dead_code)]
pub const NO_OCR: &str = "macOS could not start its text recognition on this Mac. Look with a Screenshot instead.";

/// What Claude reads when Windows could not read a picture it was given.
#[cfg(windows)]
const NOT_READ: &str = "Windows could not read the text on the screen. Look with a Screenshot instead.";
#[cfg(not(windows))]
const NOT_READ: &str = "macOS could not read the text on the screen. Look with a Screenshot instead.";

/// What Claude reads when Windows gave no picture to read.
#[cfg(windows)]
const NO_PICTURE: &str = "Windows gave no picture of the screen, so nothing was read.";
#[cfg(not(windows))]
const NO_PICTURE: &str = "macOS gave no picture of the screen, so nothing was read. ClaudeDo may not have the permission for Screen Recording yet: look with a Screenshot instead.";

/// What Claude reads when a reading took longer than it had.
#[cfg(windows)]
const TOO_LONG: &str = "Windows took too long to read the text on the screen. Look with a Screenshot instead.";
#[cfg(not(windows))]
const TOO_LONG: &str = "macOS took too long to read the text on the screen. Look with a Screenshot instead.";

/// The status of an operation of Windows that still runs, and of one that is done.
#[cfg(windows)]
const STARTED: i32 = 0;

#[cfg(windows)]
const COMPLETED: i32 = 1;

/// What is to be read.
pub enum Source {
    /// The window in front as it is now.
    Front,
    /// This part of the desktop as it is now: left, top, right and bottom.
    Area(watch::Area),
    /// A picture watch.rs took.
    Picture(watch::Picture),
}

/// One reading for the thread that reads.
struct Job {
    source: Source,
    /// Set when the one who asked no longer waits for it.
    give_up: Arc<AtomicBool>,
    /// Always answered, also when it was given up before its turn (once the
    /// OCR engine is made, where the thread is making it): no answer within
    /// `LET_GO` of giving up means the thread hangs.
    reply: mpsc::Sender<Result<Vec<String>, &'static str>>,
}

/// Since when the thread that reads is making its OCR engine, while it is:
/// a reading that is not answered in its time does not mean then that the
/// thread hangs (for `LONGEST` at most).
type Making = Arc<Mutex<Option<Instant>>>;

fn making(since: &Making) -> std::sync::MutexGuard<'_, Option<Instant>> {
    since.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The thread that reads.
struct Reader {
    jobs: mpsc::Sender<Job>,
    making: Making,
}

/// The thread that reads, once it runs.
static READER: Mutex<Option<Reader>> = Mutex::new(None);

fn reader() -> std::sync::MutexGuard<'static, Option<Reader>> {
    READER.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The size a picture is read at: twice as large, unless it would then be
/// larger than the OCR takes or than is worth the time. A window larger
/// than the OCR takes is made smaller, as much as it needs.
fn size_for(wide: usize, high: usize, most_side: usize) -> (usize, usize) {
    let side = wide.max(high).max(1);
    let factor = if wide * high <= MOST_PIXELS_TO_GROW && side * 2 <= most_side { 2.0 } else { (most_side as f64 / side as f64).min(1.0) };
    (((wide as f64 * factor) as usize).max(1), ((high as f64 * factor) as usize).max(1))
}

/// Every pixel made fully opaque: a copy of the screen leaves the fourth byte
/// at nothing, and the OCR could take such a picture for an empty one.
fn opaque(bgra: &mut [u8]) {
    bgra.chunks_exact_mut(4).for_each(|pixel| pixel[3] = 255);
}

/// The text in a picture of four bytes a pixel (blue, green, red, unused),
/// line by line. Called off when `give_up` is set while Windows reads.
#[cfg(windows)]
fn recognize(engine: &OcrEngine, wide: usize, high: usize, bgra: &[u8], give_up: &AtomicBool) -> Result<Vec<String>, &'static str> {
    let bitmap = (|| {
        let writer = DataWriter::new()?;
        writer.WriteBytes(bgra)?;
        let buffer = writer.DetachBuffer()?;
        SoftwareBitmap::CreateCopyFromBuffer(&buffer, BitmapPixelFormat::Bgra8, wide as i32, high as i32)
    })()
    .map_err(|_| NOT_READ)?;
    let operation = engine.RecognizeAsync(&bitmap).map_err(|_| NOT_READ)?;
    loop {
        match operation.Status().map_err(|_| NOT_READ)?.0 {
            STARTED if give_up.load(Ordering::SeqCst) => {
                let _ = operation.Cancel();
                return Err(TOO_LONG);
            }
            STARTED => std::thread::sleep(Duration::from_millis(5)),
            COMPLETED => break,
            // called off or failed
            _ => return Err(NOT_READ),
        }
    }
    let lines = operation.GetResults().and_then(|result| result.Lines()).map_err(|_| NOT_READ)?;
    let mut text = Vec::new();
    for at in 0..lines.Size().map_err(|_| NOT_READ)? {
        let line = lines.GetAt(at).and_then(|line| line.Text()).map_err(|_| NOT_READ)?.to_string_lossy();
        if !line.trim().is_empty() {
            text.push(line);
        }
    }
    Ok(text)
}

/// The largest side of a picture that is given to macOS to read.
#[cfg(target_os = "macos")]
const MOST_SIDE: usize = 8192;

/// The text recognition of macOS: it is always there, and needs no making.
#[cfg(target_os = "macos")]
struct OcrEngine;

/// The text in a picture of four bytes a pixel (blue, green, red, unused), line by line.
#[cfg(target_os = "macos")]
fn recognize(_engine: &OcrEngine, wide: usize, high: usize, bgra: &[u8], give_up: &AtomicBool) -> Result<Vec<String>, &'static str> {
    let lines = vision::lines(wide, high, bgra).ok_or(NOT_READ);
    if give_up.load(Ordering::SeqCst) {
        return Err(TOO_LONG);
    }
    lines
}

/// The text recognition of macOS (the Vision framework, the same that Live
/// Text uses). It runs on this Mac and nothing goes over the network.
#[cfg(target_os = "macos")]
mod vision {
    use std::ffi::c_void;

    use core_graphics::base::{kCGBitmapByteOrder32Little, kCGImageAlphaNoneSkipFirst, kCGRenderingIntentDefault};
    use core_graphics::color_space::CGColorSpace;
    use core_graphics::data_provider::CGDataProvider;
    use core_graphics::geometry::CGRect;
    use core_graphics::image::CGImage;
    use foreign_types_shared::ForeignType;
    use objc2::encode::{Encode, Encoding, RefEncode};
    use objc2::rc::{autoreleasepool, Allocated, Retained};
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use objc2_foundation::{NSArray, NSDictionary, NSString};

    #[link(name = "Vision", kind = "framework")]
    extern "C" {}

    /// A CGImage, as Objective-C names its type.
    #[repr(C)]
    struct Image(c_void);
    unsafe impl RefEncode for Image {
        const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("CGImage", &[]));
    }

    /// The edges of a line: parts of the picture, counted from below.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Edges(f64, f64, f64, f64);
    unsafe impl Encode for Edges {
        const ENCODING: Encoding = Encoding::Struct("CGRect", &[Encoding::Struct("CGPoint", &[Encoding::Double, Encoding::Double]), Encoding::Struct("CGSize", &[Encoding::Double, Encoding::Double])]);
    }
    const _: () = assert!(std::mem::size_of::<Edges>() == std::mem::size_of::<CGRect>());

    /// The text in a picture of four bytes a pixel, line by line from the
    /// top. None: macOS could not read it.
    pub fn lines(wide: usize, high: usize, bgra: &[u8]) -> Option<Vec<String>> {
        if wide == 0 || high == 0 || bgra.len() < wide * high * 4 {
            return None;
        }
        let provider = CGDataProvider::from_buffer(std::sync::Arc::new(bgra.to_vec()));
        let image = CGImage::new(wide, high, 8, 32, wide * 4, &CGColorSpace::create_device_rgb(), kCGBitmapByteOrder32Little | kCGImageAlphaNoneSkipFirst, &provider, false, kCGRenderingIntentDefault);
        autoreleasepool(|_| unsafe {
            let request: Retained<AnyObject> = msg_send![class!(VNRecognizeTextRequest), new];
            // 0: accurate. A command or a path is no sentence: nothing is "corrected"
            let _: () = msg_send![&*request, setRecognitionLevel: 0isize];
            let _: () = msg_send![&*request, setUsesLanguageCorrection: false];
            let options: Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::new();
            let made: Allocated<AnyObject> = msg_send![class!(VNImageRequestHandler), alloc];
            let handler: Retained<AnyObject> = msg_send![made, initWithCGImage: image.as_ptr() as *const Image, options: &*options];
            let requests = NSArray::from_slice(&[&*request]);
            let done: bool = msg_send![&*handler, performRequests: &*requests, error: std::ptr::null_mut::<*mut AnyObject>()];
            if !done {
                return None;
            }
            let results: Option<Retained<NSArray<AnyObject>>> = msg_send![&*request, results];
            let mut read: Vec<(Edges, String)> = Vec::new();
            for seen in results.iter().flat_map(|results| results.iter()) {
                let best: Retained<NSArray<AnyObject>> = msg_send![&*seen, topCandidates: 1usize];
                let Some(best) = best.iter().next() else { continue };
                let text: Retained<NSString> = msg_send![&*best, string];
                let edges: Edges = msg_send![&*seen, boundingBox];
                read.push((edges, text.to_string()));
            }
            // from the top; what stands at the same height from the left
            let middle = |edges: &Edges| 1.0 - (edges.1 + edges.3 / 2.0);
            read.sort_by(|(one, _), (other, _)| middle(one).total_cmp(&middle(other)));
            let mut at = 0;
            while at < read.len() {
                let (top, tall) = (middle(&read[at].0), read[at].0 .3);
                let end = at + read[at..].iter().take_while(|(edges, _)| middle(edges) - top < tall / 2.0).count().max(1);
                read[at..end].sort_by(|(one, _), (other, _)| one.0.total_cmp(&other.0));
                at = end;
            }
            Some(read.into_iter().map(|(_, text)| text).filter(|text| !text.trim().is_empty()).collect())
        })
    }
}

/// The thread that reads: it waits for jobs for as long as ClaudeDo runs.
fn serve(jobs: mpsc::Receiver<Job>, since: Making) {
    #[cfg(windows)]
    unsafe {
        // a thread of its own, set up for the classes of Windows it uses
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }
    // none of the languages of the user can be read: no engine
    let make = || {
        making(&since).get_or_insert_with(Instant::now);
        #[cfg(windows)]
        let engine = OcrEngine::TryCreateFromUserProfileLanguages().ok().and_then(|engine| OcrEngine::MaxImageDimension().ok().map(|side| (engine, side as usize)));
        #[cfg(target_os = "macos")]
        let engine = Some((OcrEngine, MOST_SIDE));
        *making(&since) = None;
        engine
    };
    // made at once, and tried again for a reading while there is none
    let mut engine: Option<(OcrEngine, usize)> = make();
    for job in jobs {
        if job.give_up.load(Ordering::SeqCst) {
            let _ = job.reply.send(Err(TOO_LONG));
            continue;
        }
        if engine.is_none() {
            engine = make();
            if job.give_up.load(Ordering::SeqCst) {
                let _ = job.reply.send(Err(TOO_LONG));
                continue;
            }
        }
        let outcome = match &engine {
            None => Err(NO_OCR),
            Some((engine, most_side)) => {
                // a copy of a part of the desktop as it is now, twice as large where that fits
                let fresh = |area: Option<watch::Area>| {
                    area.and_then(|area| {
                        let (wide, high) = size_for((area.2 - area.0).max(0) as usize, (area.3 - area.1).max(0) as usize, *most_side);
                        watch::grab(area, wide, high)
                    })
                    .map(|(wide, high, mut bgra)| {
                        opaque(&mut bgra);
                        (wide, high, bgra)
                    })
                    .ok_or(NO_PICTURE)
                };
                let picture = match job.source {
                    Source::Front => fresh(watch::front_area()),
                    Source::Area(area) => fresh(Some(area)),
                    Source::Picture(picture) => {
                        let (wide, high) = picture.size();
                        let (wide, high) = size_for(wide, high, *most_side);
                        Ok(picture.for_reading(wide, high))
                    }
                };
                picture.and_then(|(wide, high, bgra)| recognize(engine, wide, high, &bgra, &job.give_up))
            }
        };
        let _ = job.reply.send(outcome);
    }
}

/// The system that reads, for the log.
const SYSTEM: &str = if cfg!(windows) { "windows" } else { "macos" };

/// Read the text in `source`, line by line, within `within` (and never longer
/// than ten seconds), and for as long as `alive` says yes. An error is a
/// sentence for Claude. `logged`: put how many lines were read in the log.
pub fn read(source: Source, within: Duration, alive: &dyn Fn() -> bool, logged: bool) -> Result<Vec<String>, String> {
    let began = Instant::now();
    let within = within.min(LONGEST);
    let give_up = Arc::new(AtomicBool::new(false));
    let (reply, answer) = mpsc::channel();
    let sent = {
        let mut slot = reader();
        if slot.is_none() {
            let (jobs, taken) = mpsc::channel::<Job>();
            // making its engine from the start
            let since: Making = Arc::new(Mutex::new(Some(Instant::now())));
            let theirs = since.clone();
            if std::thread::Builder::new().name("claudedo-ocr".into()).spawn(move || serve(taken, theirs)).is_ok() {
                *slot = Some(Reader { jobs, making: since });
            }
        }
        slot.as_ref().is_some_and(|reader| reader.jobs.send(Job { source, give_up: give_up.clone(), reply }).is_ok())
    };
    if !sent {
        *reader() = None;
        return Err(NOT_READ.to_string());
    }
    // never waited for past `within`
    let outcome = loop {
        match answer.recv_timeout(Duration::from_millis(50).min(within.saturating_sub(began.elapsed()))) {
            Ok(outcome) => break outcome.map_err(str::to_string),
            Err(mpsc::RecvTimeoutError::Timeout) if !alive() => {
                give_up.store(true, Ordering::SeqCst);
                return Err("Stopped.".to_string());
            }
            Err(mpsc::RecvTimeoutError::Timeout) if began.elapsed() < within => {}
            Err(mpsc::RecvTimeoutError::Timeout) => {
                give_up.store(true, Ordering::SeqCst);
                // A reading that is told to stop does so within a few
                // milliseconds, and one that had not had its turn yet is
                // answered at once. No answer (a reading hangs, this one or
                // one before it): the next reading gets a thread of its own,
                // unless the thread is still making its OCR engine.
                if answer.recv_timeout(LET_GO).is_err() {
                    let mut slot = reader();
                    if !slot.as_ref().is_some_and(|reader| making(&reader.making).is_some_and(|since| since.elapsed() < LONGEST)) {
                        *slot = None;
                        log::line(&format!("read: {SYSTEM} took longer than {} s to read the screen", seconds(began.elapsed())));
                    }
                }
                return Err(TOO_LONG.to_string());
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                *reader() = None;
                break Err(NOT_READ.to_string());
            }
        }
    };
    if logged {
        match &outcome {
            // numbers only, never the text
            Ok(lines) => log::line(&format!("read: {SYSTEM} read {} lines in {} ms", lines.len(), began.elapsed().as_millis())),
            Err(_) => log::line(&format!("read: {SYSTEM} could not read the screen ({} ms)", began.elapsed().as_millis())),
        }
    }
    outcome
}

/// Seconds with one decimal, for the log.
fn seconds(time: Duration) -> String {
    format!("{:.1}", time.as_secs_f64())
}

/// One character of a text as it is compared.
#[derive(Clone, Copy)]
struct Mark {
    /// Small, and the characters the OCR mixes up most made one: o and 0;
    /// l, i, | and 1.
    c: char,
    /// It was a letter or a digit as it was written: a | read for an l is
    /// still a mark between words.
    word: bool,
    /// White space came right before it.
    gap: bool,
}

/// A text as it is compared: one mark a character, white space only as the
/// `gap` of the character after it.
fn marks(text: &str) -> Vec<Mark> {
    let mut out = Vec::new();
    let mut gap = false;
    for original in text.chars() {
        if original.is_whitespace() {
            gap = true;
            continue;
        }
        let word = original.is_alphanumeric();
        for c in original.to_lowercase() {
            let c = match c {
                // the dot of a capital İ, which comes out as a mark of its own
                '\u{0307}' => continue,
                'o' => '0',
                'l' | 'i' | 'ı' | '|' => '1',
                other => other,
            };
            out.push(Mark { c, word, gap });
            gap = false;
        }
    }
    out
}

/// A character of a script that is written without spaces between words
/// (Chinese, Japanese, Thai): a word there has no edge to look for.
fn spaceless(c: char) -> bool {
    matches!(c, '\u{0E00}'..='\u{0E7F}' | '\u{3040}'..='\u{30FF}' | '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{FF66}'..='\u{FF9F}')
}

/// How often `wanted` stands in `hay` as a whole word or words, and not as a
/// part of a longer word: Connected is not in Disconnected, Ready is not in
/// Already. Spaces are left out of the comparison, since the OCR can put one
/// where there is none or leave one out ("Comp leted", "D one"), but they do
/// count as the edge of a word: where the OCR puts one exactly at the start
/// of the word ("Dis connected"), it is taken for a word of its own.
fn occurrences(hay: &[Mark], wanted: &[Mark]) -> usize {
    let (Some(first), Some(last)) = (wanted.first(), wanted.last()) else { return 0 };
    let starts_word = first.word && !spaceless(first.c);
    let ends_word = last.word && !spaceless(last.c);
    let mut count = 0;
    let mut at = 0;
    while at + wanted.len() <= hay.len() {
        let end = at + wanted.len();
        let same = hay[at..end].iter().zip(wanted).all(|(one, other)| one.c == other.c);
        let clear_before = !starts_word || at == 0 || hay[at].gap || !hay[at - 1].word || spaceless(hay[at - 1].c);
        let clear_after = !ends_word || end == hay.len() || hay[end].gap || !hay[end].word || spaceless(hay[end].c);
        if same && clear_before && clear_after {
            count += 1;
            at = end;
        } else {
            at += 1;
        }
    }
    count
}

/// Lines read by the OCR as one text: every line starts after a gap.
fn hay_of(lines: &[String]) -> Vec<Mark> {
    let mut hay = Vec::new();
    for line in lines {
        let mut line = marks(line);
        if let Some(first) = line.first_mut() {
            first.gap = true;
        }
        hay.extend(line);
    }
    hay
}

/// How often the text Claude waits for is in what was read, as a whole word
/// or words, also where it runs from one line onto the next. Capitals make
/// no difference, nor do the characters the OCR mixes up most.
pub fn count(lines: &[String], wanted: &str) -> usize {
    occurrences(&hay_of(lines), &marks(wanted))
}

/// A line as it is compared to find the same line in two readings.
fn line_key(line: &str) -> String {
    marks(line).iter().map(|mark| mark.c).collect()
}

/// A line of a few characters (a brace, a prompt sign) says nothing about
/// where it is.
fn usable(key: &str) -> bool {
    key.chars().count() >= 4
}

/// The same line read a little otherwise (rn for m, a caret after a
/// prompt): two keys of lines of a few characters that differ in at most one
/// character in eight. Shorter lines only when they are the same.
fn alike(one: &str, other: &str) -> bool {
    if one == other {
        return true;
    }
    if !usable(one) || !usable(other) {
        return false;
    }
    let a: Vec<char> = one.chars().collect();
    let b: Vec<char> = other.chars().collect();
    let most = a.len().max(b.len()) / 8;
    if most == 0 || a.len().abs_diff(b.len()) > most {
        return false;
    }
    // how many characters to change, put in or leave out, counted only near
    // the diagonal: further off it is more than `most` anyway
    let far = most + 1;
    let mut row: Vec<usize> = (0..=b.len()).map(|at| at.min(far)).collect();
    for i in 1..=a.len() {
        let mut next = vec![far; b.len() + 1];
        next[0] = i.min(far);
        for j in i.saturating_sub(most).max(1)..=(i + most).min(b.len()) {
            let swap = row[j - 1] + usize::from(a[i - 1] != b[j - 1]);
            next[j] = swap.min(row[j] + 1).min(next[j - 1] + 1).min(far);
        }
        if next.iter().all(|&steps| steps >= far) {
            return false;
        }
        row = next;
    }
    row[b.len()] <= most
}

/// How often the text is in these lines of `read`, counted per run of lines
/// that follow each other: a text that runs on over two lines is found, and
/// two lines that do not follow each other are not taken for one. The line
/// right above a run counts with it, less what it holds on its own: a label
/// the OCR gave a line of its own ("Status:") goes with the value under it.
fn count_in(read: &[String], places: &[usize], wanted: &str) -> usize {
    let mut total = 0;
    let mut start = 0;
    while start < places.len() {
        let mut end = start + 1;
        while end < places.len() && places[end] == places[end - 1] + 1 {
            end += 1;
        }
        let (first, last) = (places[start], places[end - 1]);
        total += match first.checked_sub(1) {
            Some(above) => count(&read[above..=last], wanted).saturating_sub(count(&read[above..first], wanted)),
            None => count(&read[first..=last], wanted),
        };
        start = end;
    }
    total
}

/// A line of `now` that starts with a line of `before` and goes on from it
/// by two characters or more (by their keys): the line a command was typed
/// into, with the prompt still at its start, also a short one such as >>>,
/// or a title the command was put after. One character more is a caret, not
/// a command.
fn goes_on(other: &str, key: &str) -> bool {
    !key.is_empty() && other.strip_prefix(key).is_some_and(|rest| rest.chars().count() >= 2)
}

/// A line of `before` that a line of `now` goes on from (`goes_on`).
fn typed(key: &str, keys_now: &[String]) -> bool {
    keys_now.iter().any(|other| goes_on(other, key))
}

/// A line as read with digits and two letters at most: a clock (also with
/// AM or PM, or the marks other languages put there), a date or a counter
/// such as 19 of 20. Not a line with more letters, such as a word of three
/// letters or more before its numbers (Duration 00:12:05, Time 00:12:05,
/// Step 2 of 3); a word of one or two letters (Up 00:12:05) is let through.
fn numeric(line: &str) -> bool {
    line.chars().any(|c| c.is_ascii_digit()) && line.chars().filter(|c| c.is_alphabetic()).count() <= 2
}

/// Two lines that are `numeric` as read (`line_one` and `line_other`), with
/// keys (`one` and `other`) of the same length that differ in digits only:
/// a clock, a date or a counter that went on.
fn ticked(one: &str, other: &str, line_one: &str, line_other: &str) -> bool {
    numeric(line_one) && numeric(line_other) && one.chars().count() == other.chars().count() && one.chars().zip(other.chars()).all(|(a, b)| a == b || (a.is_ascii_digit() && b.is_ascii_digit()))
}

/// How often the text was in the lines of `before` that a command was typed
/// into (`typed`): such a line is not one that came back.
fn typed_into(before: &[String], keys_before: &[String], keys_now: &[String], wanted: &str) -> usize {
    keys_before.iter().enumerate().filter(|(_, key)| typed(key, keys_now)).map(|(at, _)| count(&before[at..=at], wanted)).sum()
}

/// Lay the lines of `before` along those of `now` as a console scrolls (by
/// their keys): from some line on, the lines of `before` are the first
/// lines of `now`, the same, except that the last of them may have changed.
/// The fewest lines gone off the top that make this fit, with at least one
/// line of a few characters the same. `loose`: where lines went off the top,
/// one of the others may be read a little otherwise (`alike`) if two lines
/// of a few characters are the same; where nothing went off the top, a line
/// that differs a little has changed. Gives back, by place, the line of
/// `before` that changed and the lines of `now` that are new, that changed
/// line included.
fn scrolled(before: &[String], now: &[String], loose: bool) -> Option<(Vec<usize>, Vec<usize>)> {
    'off: for off in 0..before.len() {
        let shared = before.len() - off;
        if shared > now.len() {
            continue;
        }
        let last = shared - 1;
        let mut same = 0;
        let mut otherwise = 0;
        for at in 0..last {
            if before[off + at] == now[at] {
                same += usize::from(usable(&now[at]));
            } else if loose && off > 0 && otherwise == 0 && alike(&before[off + at], &now[at]) {
                otherwise += 1;
            } else {
                continue 'off;
            }
        }
        let changed = before[off + last] != now[last];
        same += usize::from(!changed && usable(&now[last]));
        let needed = if otherwise == 0 { 1 } else { 2 };
        if same < needed {
            continue;
        }
        return Some(if changed { (vec![off + last], (last..now.len()).collect()) } else { (Vec::new(), (shared..now.len()).collect()) });
    }
    None
}

/// `scrolled`, with the first lines of both held in place where they are the
/// same (`top` of them at most): a title bar, tabs or a menu that do not
/// scroll with the rest. The fewest that make it fit; first with all the
/// lines laid beside each other the same, then loose.
fn laid(before: &[String], now: &[String], top: usize) -> Option<(Vec<usize>, Vec<usize>)> {
    for loose in [false, true] {
        for head in 0..=top {
            if let Some((gone, new)) = scrolled(&before[head..], &now[head..], loose) {
                return Some((gone.into_iter().map(|at| at + head).collect(), new.into_iter().map(|at| at + head).collect()));
            }
        }
    }
    None
}

/// Has the text Claude waits for come since `before` was read? Only what is
/// new in `now` counts, against what it took the place of. A window is taken
/// to be a few lines at the top that stay (a title bar, tabs, a menu), lines
/// in the middle that scroll on or are replaced, and a few lines at the
/// bottom that stay (a bar, buttons):
///
/// - Where `now` shares no line of a few characters with `before`, it is
///   another screen, and all of it is new.
/// - Otherwise `before` is laid along `now` as a console scrolls (`laid`),
///   with the lines at the top that are the same in both held in place. The
///   text has come when it is in the new lines more often than it was in the
///   one line that changed, or than it is in what that line became: a prompt
///   that gained a command is not a prompt that came back, and the prompt at
///   the bottom that comes back is.
/// - Where that does not fit, the lines that are the same at the bottom of
///   both are put apart (a clock in a bar may have ticked on), but not the
///   line of `before` a command was typed into, nor a line at the very
///   bottom the text came into. When nothing
///   of what was between them and the top
///   is left (the console scrolled further than it shows, or was cleared, or
///   the page was replaced), all of that is new, and so is the first of the
///   lines at the bottom: that is where the prompt comes back. Not when
///   several lines stayed at the bottom while nothing above them went: then
///   lines came above them (a list with the newest entry at the top).
/// - Otherwise it is laid once more without the lines at the bottom, and
///   where that does not fit either, the lines of `now` that are not in
///   `before` count against the lines of `before` that are not in `now`, one
///   for one by their text.
///
/// Throughout, the line of `before` a command was typed into does not count
/// as one that came back (`typed_into`), and a label the OCR gave a line of
/// its own counts with the line under it (`count_in`). The same screen read
/// twice has nothing new: a console that shows exactly what it showed before
/// cannot tell that the same text came once more. And one line that stays
/// at the bottom while lines come above it is taken for a prompt that came
/// back, also where it is a bar.
pub fn rose(before: &[String], now: &[String], wanted: &str) -> bool {
    if marks(wanted).is_empty() {
        return false;
    }
    let keys_before: Vec<String> = before.iter().map(|line| line_key(line)).collect();
    let keys_now: Vec<String> = now.iter().map(|line| line_key(line)).collect();
    if !keys_now.iter().any(|key| usable(key) && keys_before.contains(key)) {
        return count(now, wanted) > typed_into(before, &keys_before, &keys_now, wanted);
    }
    // The line that changed counts against what is new for as much as it
    // held the text, but not for more than what it became holds: where it
    // became output and the prompt came back further down, that prompt counts.
    let came = |(gone, new): (Vec<usize>, Vec<usize>)| {
        let was = match (gone.first(), new.first()) {
            (Some(&then), Some(&first)) => count_in(before, &[then], wanted).min(count_in(now, &[first], wanted)),
            _ => 0,
        };
        count_in(now, &new, wanted) > was
    };
    let top = keys_before.iter().zip(&keys_now).take_while(|(one, other)| one == other).count();
    if let Some(places) = laid(&keys_before, &keys_now, top) {
        return came(places);
    }
    // The lines at the bottom that stay. The one at the very bottom may be
    // read a little otherwise (a caret after a prompt), unless the text came
    // into it (a counter that went up); above it, a line that differs a
    // little has changed, but a clock between lines of a bar that stay may
    // have ticked on. A line of `before` that a command was typed into does
    // not stay: the same line now is the prompt that came back.
    //
    // The line of `before` at `at` that a command was typed into: a line of
    // `now` above `below` goes on from it, with the same line above it as
    // above `at` (a short line of a taskbar that an output line happens to
    // start with has another line above it, and stays with the taskbar).
    let typed_at = |at: usize, below: usize| {
        let above = at.checked_sub(1).map(|up| &keys_before[up]);
        (top..below).any(|place| goes_on(&keys_now[place], &keys_before[at]) && place.checked_sub(1).map(|up| &keys_now[up]) == above)
    };
    let (mut high_before, mut high_now) = (before.len(), now.len());
    while high_before > top && high_now > top {
        let (one, other) = (&keys_before[high_before - 1], &keys_now[high_now - 1]);
        if typed_at(high_before - 1, high_now - 1) {
            break;
        }
        // the text did not come into it, also with a label above it
        let kept = || count_in(now, &[high_now - 1], wanted) <= count_in(before, &[high_before - 1], wanted);
        // a clock in a bar, in both: every line under it is `numeric` (the
        // date under the time) or of two characters at most, and above it,
        // past a line that ticked on with it (the time above a date that
        // went on to the next day), are two short lines of the bar (ENG and
        // US); not a timer in a window with a line of four characters or
        // more right above it (a status line, a label, a number that stays,
        // a button), or a line under it of more than two characters that is
        // not `numeric`
        let under = |read: &[String], keys: &[String], at: usize| (at + 1..read.len()).all(|below| numeric(&read[below]) || keys[below].chars().count() <= 2);
        let short = |at: usize, place: usize, up: usize| up <= at.min(place) && !usable(&keys_before[at - up]) && !usable(&keys_now[place - up]);
        let in_bar = |at: usize, place: usize| {
            under(before, &keys_before, at)
                && under(now, &keys_now, place)
                && (1..=at.min(place))
                    .find(|up| !(keys_before[at - up] != keys_now[place - up] && ticked(&keys_before[at - up], &keys_now[place - up], &before[at - up], &now[place - up])))
                    .is_some_and(|up| short(at, place, up) && short(at, place, up + 1))
        };
        let clock = || ticked(one, other, &before[high_before - 1], &now[high_now - 1]) && in_bar(high_before - 1, high_now - 1);
        let stays = if high_now == now.len() {
            (alike(one, other) || clock()) && kept()
        } else {
            one == other || (clock() && high_before >= top + 2 && high_now >= top + 2 && keys_before[high_before - 2] == keys_now[high_now - 2] && !typed_at(high_before - 2, high_now - 2) && kept())
        };
        if !stays {
            break;
        }
        high_before -= 1;
        high_now -= 1;
    }
    if high_now == top {
        // nothing came between the top and the bottom
        return false;
    }
    let stays = before.len() - high_before;
    let (middle_before, middle_now) = (&keys_before[top..high_before], &keys_now[top..high_now]);
    if !middle_before.iter().any(|key| usable(key) && middle_now.iter().any(|other| alike(key, other))) {
        let end = if stays > 0 && (high_before > top || stays == 1) { high_now + 1 } else { high_now };
        let places: Vec<usize> = (top..end).collect();
        return count_in(now, &places, wanted) > typed_into(&before[top..], &keys_before[top..], &keys_now[top..end], wanted);
    }
    if stays > 0 {
        if let Some(places) = laid(&keys_before[..high_before], &keys_now[..high_now], top) {
            return came(places);
        }
    }
    // line for line by their text
    let mut left: Vec<Option<&String>> = middle_before.iter().map(Some).collect();
    let mut new = Vec::new();
    for (at, key) in middle_now.iter().enumerate() {
        match left.iter().position(|slot| *slot == Some(key)) {
            Some(place) => left[place] = None,
            None => new.push(top + at),
        }
    }
    let gone: Vec<usize> = left.iter().enumerate().filter(|(_, slot)| slot.is_some()).map(|(at, _)| top + at).collect();
    count_in(now, &new, wanted) > count_in(before, &gone, wanted)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &[&str]) -> Vec<String> {
        text.iter().map(|line| line.to_string()).collect()
    }

    #[test]
    fn a_text_is_found_however_the_ocr_wrote_it() {
        let read = lines(&["Installing updates...", "Done.", "PS C:\\Users\\name>"]);
        assert_eq!(count(&read, "Done"), 1);
        assert_eq!(count(&read, "done"), 1);
        assert_eq!(count(&read, "PS C:\\Users\\name>"), 1);
        assert_eq!(count(&read, "PS C: \\ Users"), 1);
        // what the OCR mixes up
        assert_eq!(count(&lines(&["D0ne"]), "Done"), 1);
        assert_eq!(count(&lines(&["Insta11ed"]), "Installed"), 1);
        assert_eq!(count(&lines(&["|nstalled"]), "Installed"), 1);
        assert_eq!(count(&lines(&["Comp leted"]), "Completed"), 1);
        // a text that runs over two lines
        assert_eq!(count(&lines(&["The operation completed", "successfully."]), "completed successfully"), 1);
    }

    #[test]
    fn a_word_the_ocr_split_is_found_among_other_words() {
        assert_eq!(count(&lines(&["Installation Comp leted successfully"]), "Completed"), 1);
        assert_eq!(count(&lines(&["Not Done", "D one"]), "Done"), 2);
        // and a space the OCR left out
        assert_eq!(count(&lines(&["The operation completedsuccessfully."]), "completed successfully"), 1);
        // but a word glued to another is still not it
        assert_eq!(count(&lines(&["Installation Uncompleted"]), "Completed"), 0);
    }

    #[test]
    fn a_text_is_found_in_scripts_without_spaces_and_beside_a_bar() {
        assert_eq!(count(&lines(&["インストール完了"]), "完了"), 1);
        assert_eq!(count(&lines(&["イ ン ス ト ー ル 完 了"]), "完了"), 1);
        assert_eq!(count(&lines(&["Ready|Ln 5, Col 1"]), "Ready"), 1);
    }

    #[test]
    fn a_word_inside_another_word_is_not_it() {
        assert_eq!(count(&lines(&["Disconnected"]), "Connected"), 0);
        assert_eq!(count(&lines(&["Already up to date"]), "Ready"), 0);
        assert_eq!(count(&lines(&["Incomplete"]), "Complete"), 0);
        assert_eq!(count(&lines(&["Uninstalled"]), "Installed"), 0);
        assert_eq!(count(&lines(&["Unsuccessful"]), "Success"), 0);
        assert_eq!(count(&lines(&["abandoned"]), "Done"), 0);
        // a space the OCR put exactly at the start of the word makes it a word
        assert_eq!(count(&lines(&["Dis connected"]), "Connected"), 1);
        // capitals of Turkish too
        assert_eq!(count(&lines(&["İşlem tamamlandı"]), "işlem tamamlandi"), 1);
        assert_eq!(count(&lines(&["Işlem"]), "İşlem"), 1);
        // but a word with marks around it is
        assert_eq!(count(&lines(&["[Done]"]), "Done"), 1);
        assert_eq!(count(&lines(&["Status: Connected."]), "Connected"), 1);
    }

    #[test]
    fn a_text_is_counted_as_often_as_it_is_there() {
        // the prompt with the command after it, and the prompt that came back
        let read = lines(&["PS C:\\Users\\name> .\\install.ps1", "Installing...", "PS C:\\Users\\name>"]);
        assert_eq!(count(&read, "PS C:\\Users\\name>"), 2);
        assert_eq!(count(&lines(&["Done", "Done", "done."]), "Done"), 3);
    }

    #[test]
    fn a_prompt_that_comes_back_is_found_while_the_console_scrolls() {
        let prompt = "PS C:\\Users\\name>";
        // a console full of history, with the command just typed
        let before = lines(&["PS C:\\Users\\name> dir", "Mode LastWriteTime Name", "d---- 12-12-2026 logs", "PS C:\\Users\\name> Get-Date", "Thursday 17 December 2026", "PS C:\\Users\\name> winget upgrade --all"]);
        // while it runs: two old lines went off the top, no new prompt yet
        let running = lines(&["d---- 12-12-2026 logs", "PS C:\\Users\\name> Get-Date", "Thursday 17 December 2026", "PS C:\\Users\\name> winget upgrade --all", "Found 3 upgrades", "Installing 1 of 3"]);
        assert!(!rose(&before, &running, prompt));
        // done: more old prompts went off the top than came back, and still it is found
        let done = lines(&["Thursday 17 December 2026", "PS C:\\Users\\name> winget upgrade --all", "Found 3 upgrades", "Installing 1 of 3", "Installing 2 of 3", "Installing 3 of 3", "PS C:\\Users\\name>"]);
        assert_eq!((count(&before, prompt), count(&done, prompt)), (3, 2));
        assert!(rose(&before, &done, prompt));
    }

    #[test]
    fn a_text_that_was_there_already_has_not_come() {
        let before = lines(&["Setup - Contoso Agent", "Status: Ready", "Version 4.2"]);
        let same = lines(&["Setup - Contoso Agent", "Status: Ready", "Version 4.2", "Checking for updates"]);
        assert!(!rose(&before, &same, "Ready"));
        // a whole new window: what is in it is new
        assert!(rose(&before, &lines(&["Installation complete", "Click Finish to close"]), "complete"));
        // nothing before (no picture from before): there once is enough
        assert!(rose(&[], &lines(&["Done."]), "Done"));
        assert!(!rose(&[], &lines(&["Working..."]), "Done"));
        // a text in a line that stays is not new, one in a line below it is
        let before = lines(&["Copying files", "Done with step 1", "Copying more"]);
        let now = lines(&["Copying files", "Done with step 1", "Copying more", "Done"]);
        assert!(rose(&before, &now, "Done"));
        assert!(!rose(&before, &before, "Done"));
    }

    #[test]
    fn a_text_is_found_above_the_prompt_that_came_back() {
        let prompt = "PS C:\\Users\\name>";
        // right before the command was typed: the prompt alone at the bottom
        let before = lines(&["PS C:\\Users\\name> Get-Date", "Thursday 17 December 2026", "PS C:\\Users\\name>"]);
        // the command runs
        let running = lines(&["PS C:\\Users\\name> Get-Date", "Thursday 17 December 2026", "PS C:\\Users\\name> .\\install.ps1", "Installing..."]);
        assert!(!rose(&before, &running, "Done"));
        assert!(!rose(&before, &running, prompt));
        // it is done, and the prompt is back
        let done = lines(&["PS C:\\Users\\name> Get-Date", "Thursday 17 December 2026", "PS C:\\Users\\name> .\\install.ps1", "Installing...", "Done", "PS C:\\Users\\name>"]);
        assert!(rose(&before, &done, "Done"));
        assert!(rose(&before, &done, prompt));
        // the prompt read with the caret after it, once
        let blinked = lines(&["PS C:\\Users\\name> Get-Date", "Thursday 17 December 2026", "PS C:\\Users\\name>_"]);
        assert!(!rose(&blinked, &running, prompt));
        assert!(rose(&blinked, &done, "Done"));
    }

    #[test]
    fn a_text_is_found_above_a_bar_that_stays() {
        let before = lines(&["EXPLORER", "TERMINAL", "PS C:\\repo> npm run build", "main Ln 1, Col 1 Spaces: 4 UTF-8 CRLF"]);
        let now = lines(&["EXPLORER", "TERMINAL", "PS C:\\repo> npm run build", "Compiled successfully", "main Ln 1, Col 1 Spaces: 4 UTF-8 CRLF"]);
        assert!(rose(&before, &now, "Compiled successfully"));
        // one line that stays at the bottom while lines come above it looks
        // just like a prompt that came back, and counts as new
        assert!(rose(&before, &now, "UTF-8"));
        // two lines that stay at the bottom do not
        let two = lines(&["EXPLORER", "TERMINAL", "PS C:\\repo> npm run build", "main Ln 1, Col 1", "Spaces: 4 UTF-8 CRLF"]);
        let below = lines(&["EXPLORER", "TERMINAL", "PS C:\\repo> npm run build", "Compiled successfully", "main Ln 1, Col 1", "Spaces: 4 UTF-8 CRLF"]);
        assert!(rose(&two, &below, "Compiled successfully"));
        assert!(!rose(&two, &below, "UTF-8"));
        // and when the bar changed too
        let moved = lines(&["EXPLORER", "TERMINAL", "PS C:\\repo> npm run build", "Compiled successfully", "main Ln 9, Col 3 Spaces: 4 UTF-8 CRLF"]);
        assert!(rose(&before, &moved, "Compiled successfully"));
        assert!(!rose(&before, &moved, "Failed"));
        // a list with the newest entry at the top
        let log = lines(&["Level Date Source", "Information 09:12 Service started", "Information 09:10 Service stopping"]);
        let newer = lines(&["Level Date Source", "Error 09:15 Update failed", "Information 09:12 Service started", "Information 09:10 Service stopping"]);
        assert!(rose(&log, &newer, "failed"));
        assert!(!rose(&log, &newer, "started"));
    }

    #[test]
    fn a_prompt_that_comes_back_is_found_where_the_output_repeats() {
        let prompt = "PS C:\\Users\\name>";
        let before = lines(&["PS C:\\Users\\name> .\\deploy.ps1", "Connecting to server...", "Error: timeout", "PS C:\\Users\\name> .\\deploy.ps1", "Connecting to server...", "Error: timeout", "PS C:\\Users\\name>"]);
        // tried once more: it runs, one line went off the top
        let running = lines(&["Connecting to server...", "Error: timeout", "PS C:\\Users\\name> .\\deploy.ps1", "Connecting to server...", "Error: timeout", "PS C:\\Users\\name> .\\deploy.ps1", "Connecting to server..."]);
        assert!(!rose(&before, &running, prompt));
        // it ended otherwise this time, three lines went off the top, and the prompt is back
        let done = lines(&["PS C:\\Users\\name> .\\deploy.ps1", "Connecting to server...", "Error: timeout", "PS C:\\Users\\name> .\\deploy.ps1", "Connecting to server...", "Deployed", "PS C:\\Users\\name>"]);
        assert!(rose(&before, &done, prompt));
        assert!(rose(&before, &done, "Deployed"));
        assert!(!rose(&before, &done, "Error: timeout"));
    }

    #[test]
    fn a_line_that_changed_in_place_counts_against_what_it_was() {
        let before = lines(&["Setup - Contoso Agent", "Progress: 90%", "Cancel"]);
        let done = lines(&["Setup - Contoso Agent", "Progress: Done", "Cancel"]);
        assert!(rose(&before, &done, "Done"));
        let still = lines(&["Setup - Contoso Agent", "Progress: 95%", "Cancel"]);
        assert!(!rose(&before, &still, "Done"));
        // a word read a little otherwise the second time is not new
        let first = lines(&["Setup - Contoso Agent", "Status: Ready, more to come", "Cancel"]);
        let read_again = lines(&["Setup - Contoso Agent", "Status: Ready, rnore to come", "Cancel"]);
        assert!(!rose(&first, &read_again, "Ready"));
    }

    /// The lines with a title line above them, as in every picture of a
    /// whole window.
    fn titled(title: &str, text: &[&str]) -> Vec<String> {
        let mut all = vec![title.to_string()];
        all.extend(lines(text));
        all
    }

    #[test]
    fn a_title_that_stays_at_the_top_is_held_in_place() {
        let prompt = "PS C:\\Users\\name>";
        let with = |text: &[&str]| titled("Administrator: Windows PowerShell", text);
        // the console scrolls under its title
        let before = with(&["PS C:\\Users\\name> dir", "Mode LastWriteTime Name", "d---- 12-12-2026 logs", "PS C:\\Users\\name> Get-Date", "Thursday 17 December 2026", "PS C:\\Users\\name> winget upgrade --all"]);
        let running = with(&["d---- 12-12-2026 logs", "PS C:\\Users\\name> Get-Date", "Thursday 17 December 2026", "PS C:\\Users\\name> winget upgrade --all", "Found 3 upgrades", "Installing 1 of 3"]);
        assert!(!rose(&before, &running, prompt));
        let done = with(&["Thursday 17 December 2026", "PS C:\\Users\\name> winget upgrade --all", "Found 3 upgrades", "Installing 1 of 3", "Installing 2 of 3", "Installing 3 of 3", "PS C:\\Users\\name>"]);
        assert!(rose(&before, &done, prompt));
        // where the output repeats
        let before = with(&["PS C:\\Users\\name> .\\deploy.ps1", "Connecting to server...", "Error: timeout", "PS C:\\Users\\name> .\\deploy.ps1", "Connecting to server...", "Error: timeout", "PS C:\\Users\\name>"]);
        let running = with(&["Connecting to server...", "Error: timeout", "PS C:\\Users\\name> .\\deploy.ps1", "Connecting to server...", "Error: timeout", "PS C:\\Users\\name> .\\deploy.ps1", "Connecting to server..."]);
        assert!(!rose(&before, &running, prompt));
        let done = with(&["PS C:\\Users\\name> .\\deploy.ps1", "Connecting to server...", "Error: timeout", "PS C:\\Users\\name> .\\deploy.ps1", "Connecting to server...", "Deployed", "PS C:\\Users\\name>"]);
        assert!(rose(&before, &done, prompt));
        assert!(rose(&before, &done, "Deployed"));
        assert!(!rose(&before, &done, "Error: timeout"));
        // and above the prompt that came back
        let before = with(&["PS C:\\Users\\name> Get-Date", "Thursday 17 December 2026", "PS C:\\Users\\name>"]);
        let running = with(&["PS C:\\Users\\name> Get-Date", "Thursday 17 December 2026", "PS C:\\Users\\name> .\\install.ps1", "Installing..."]);
        assert!(!rose(&before, &running, prompt));
        let done = with(&["PS C:\\Users\\name> Get-Date", "Thursday 17 December 2026", "PS C:\\Users\\name> .\\install.ps1", "Installing...", "Done", "PS C:\\Users\\name>"]);
        assert!(rose(&before, &done, prompt));
        assert!(rose(&before, &done, "Done"));
    }

    #[test]
    fn a_prompt_that_comes_back_is_found_after_more_output_than_the_window_shows() {
        let prompt = "PS C:\\Users\\name>";
        let before = lines(&["PS C:\\Users\\name> Get-Date", "Thursday 17 December 2026", "PS C:\\Users\\name>"]);
        // the line the command was typed into went off the top
        let running = lines(&["Installing 1 of 3", "Installing 2 of 3", "Installing 3 of 3"]);
        assert!(!rose(&before, &running, prompt));
        let done = lines(&["Installing 1 of 3", "Installing 2 of 3", "Installing 3 of 3", "Done", "PS C:\\Users\\name>"]);
        assert!(rose(&before, &done, prompt));
        assert!(rose(&before, &done, "Done"));
        // read with the caret after it
        assert!(rose(&before, &lines(&["Installing 3 of 3", "Done", "PS C:\\Users\\name>_"]), prompt));
        // under a title, also after "cls; .\install.ps1", and in a console
        // that showed little more than its prompt
        let with = |text: &[&str]| titled("Windows PowerShell", text);
        let before = with(&["PS C:\\Users\\name> Get-Date", "Thursday 17 December 2026", "PS C:\\Users\\name>"]);
        assert!(!rose(&before, &with(&["Installing 1 of 3", "Installing 2 of 3"]), prompt));
        assert!(rose(&before, &with(&["Installing 3 of 3", "Done", "PS C:\\Users\\name>"]), prompt));
        assert!(rose(&before, &with(&["Installing 3 of 3", "Done", "PS C:\\Users\\name>_"]), prompt));
        assert!(rose(&with(&["Thursday 17 December 2026", "PS C:\\Users\\name>"]), &with(&["Installing 3 of 3", "Done", "PS C:\\Users\\name>"]), prompt));
        assert!(rose(&with(&["PS C:\\Users\\name>"]), &with(&["Installing 3 of 3", "Done", "PS C:\\Users\\name>"]), prompt));
        assert!(!rose(&with(&["PS C:\\Users\\name>"]), &with(&["Installing 2 of 3", "Installing 3 of 3"]), prompt));
        assert!(rose(&lines(&["PS C:\\Users\\name>"]), &lines(&["Installing 3 of 3", "Done", "PS C:\\Users\\name>"]), prompt));
    }

    #[test]
    fn the_line_a_command_was_typed_into_is_not_a_prompt_that_came_back() {
        let prompt = "C:\\Users\\name>";
        // cmd puts the command in its title while it runs; after cls nothing else is shared
        let before = lines(&["Administrator: Command Prompt", "C:\\Users\\name>"]);
        let running = lines(&["Administrator: Command Prompt - winget upgrade --all", "C:\\Users\\name>winget upgrade --all", "Name Id Version Available"]);
        assert!(!rose(&before, &running, prompt));
        let done = lines(&["Administrator: Command Prompt", "C:\\Users\\name>winget upgrade --all", "Name Id Version Available", "Successfully installed", "C:\\Users\\name>"]);
        assert!(rose(&before, &done, prompt));
        // a console that showed only its prompt
        let prompt = "PS C:\\Users\\name>";
        let before = lines(&["PS C:\\Users\\name>"]);
        assert!(!rose(&before, &lines(&["PS C:\\Users\\name> .\\install.ps1", "Installing..."]), prompt));
        assert!(rose(&before, &lines(&["PS C:\\Users\\name> .\\install.ps1", "Installing...", "Done", "PS C:\\Users\\name>"]), prompt));
    }

    #[test]
    fn a_label_on_a_line_of_its_own_counts_with_the_value_under_it() {
        let before = lines(&["VPN Client", "Status:", "Connecting...", "OK Cancel"]);
        let now = lines(&["VPN Client", "Status:", "Connected", "OK Cancel"]);
        assert!(rose(&before, &now, "Status: Connected"));
        assert!(!rose(&before, &before, "Status: Connected"));
        assert!(!rose(&before, &now, "Status: Connecting"));
    }

    #[test]
    fn a_line_read_a_little_otherwise_does_not_stop_a_console_from_scrolling() {
        let prompt = "PS C:\\Users\\name>";
        let with = |text: &[&str]| titled("Windows PowerShell", text);
        let before = with(&["PS C:\\Users\\name> dir", "Mode LastWriteTime Name", "d---- 12-12-2026 logs", "PS C:\\Users\\name> Get-Date", "Thursday 17 December 2026", "PS C:\\Users\\name> winget upgrade --all"]);
        // "rn" for "m" in a line that only scrolled up
        let running = with(&["PS C:\\Users\\name> Get-Date", "Thursday 17 Decernber 2026", "PS C:\\Users\\name> winget upgrade --all", "Found 3 upgrades", "Installing 1 of 3"]);
        assert!(!rose(&before, &running, prompt));
        let done = with(&["PS C:\\Users\\name> Get-Date", "Thursday 17 Decernber 2026", "PS C:\\Users\\name> winget upgrade --all", "Found 3 upgrades", "Installing 1 of 3", "Installing 2 of 3", "PS C:\\Users\\name>"]);
        assert!(rose(&before, &done, prompt));
        // but where nothing scrolled, a line that differs a little has changed
        let before = lines(&["Setup - Contoso Agent", "Step 2 of 3", "Cancel"]);
        let now = lines(&["Setup - Contoso Agent", "Step 3 of 3", "Cancel"]);
        assert!(rose(&before, &now, "Step 3 of 3"));
        // and lines read alike are alike, others not
        assert!(alike("status:ready,m0retoc0me", "status:ready,rn0retoc0me"));
        assert!(alike("ps c:\\users\\name>", "ps c:\\users\\name>_"));
        assert!(!alike("ps c:\\users\\name>", "ps c:\\users\\name>d1r"));
        assert!(!alike("d0ne", "d0ne."));
        assert!(!alike("", "abcd"));
    }

    #[test]
    fn a_prompt_is_found_above_a_bar_that_stays() {
        // VS Code: the bare prompt above the status bar, the command typed after it
        let bar = "main Ln 1, Col 1 Spaces: 4 UTF-8 CRLF";
        let prompt = "PS C:\\repo>";
        let before = lines(&["EXPLORER", "TERMINAL", "PS C:\\repo>", bar]);
        let running = lines(&["EXPLORER", "TERMINAL", "PS C:\\repo> npm run build", bar]);
        assert!(!rose(&before, &running, prompt));
        let done = lines(&["EXPLORER", "TERMINAL", "PS C:\\repo> npm run build", "Compiled successfully", "PS C:\\repo>", bar]);
        assert!(rose(&before, &done, prompt));
        // a prompt of a few characters, as in Python
        let before = lines(&["EXPLORER", "TERMINAL", ">>>", bar]);
        let running = lines(&["EXPLORER", "TERMINAL", ">>> import time; time.sleep(30)", bar]);
        assert!(!rose(&before, &running, ">>>"));
        let done = lines(&["EXPLORER", "TERMINAL", ">>> import time; time.sleep(30)", ">>>", bar]);
        assert!(rose(&before, &done, ">>>"));
        // IDLE, with a bar that changes as the caret moves
        let before = lines(&["IDLE Shell 3.12.1", "File Edit Shell Debug Options Window Help", "Python 3.12.1 on win32", ">>>", "Ln: 3 Col: 4"]);
        let running = lines(&["IDLE Shell 3.12.1", "File Edit Shell Debug Options Window Help", "Python 3.12.1 on win32", ">>> import time; time.sleep(30)", "Ln: 4 Col: 0"]);
        assert!(!rose(&before, &running, ">>>"));
        // and a console that showed nothing but >>>
        assert!(!rose(&lines(&[">>>"]), &lines(&[">>> import time; time.sleep(30)"]), ">>>"));
    }

    #[test]
    fn a_counter_at_the_bottom_that_reached_the_text_is_found() {
        let before = lines(&["Administrator: Windows PowerShell", "PS C:\\Users\\name> .\\sync.ps1", "Elapsed: 00:01:12", "Synced 9 of 10 folders"]);
        let now = lines(&["Administrator: Windows PowerShell", "PS C:\\Users\\name> .\\sync.ps1", "Elapsed: 00:01:19", "Synced 10 of 10 folders"]);
        assert!(rose(&before, &now, "10 of 10"));
        let still = lines(&["Administrator: Windows PowerShell", "PS C:\\Users\\name> .\\sync.ps1", "Elapsed: 00:01:15", "Synced 9 of 10 folders"]);
        assert!(!rose(&before, &still, "10 of 10"));
        let before = lines(&["Contoso Agent Setup", "Downloading prerequisites...", "Step 2 of 3"]);
        let now = lines(&["Contoso Agent Setup", "Step 3 of 3"]);
        assert!(rose(&before, &now, "Step 3 of 3"));
    }

    #[test]
    fn a_prompt_is_found_in_a_remote_desktop_window_above_its_taskbar() {
        let prompt = "PS C:\\proj>";
        let with = |clock: &str, text: &[&str]| {
            let mut all = vec!["Administrator: Windows PowerShell".to_string()];
            all.extend(lines(text));
            all.extend(lines(&["Search", "ENG", "US", clock, "17-12-2026"]));
            all
        };
        let before = with("14:32", &["PS C:\\proj> python --version", "Python 3.12.1", "PS C:\\proj> pip install -r requirements.txt"]);
        // also when the clock ticked on in the meantime
        for clock in ["14:32", "14:33"] {
            // an output line that starts with a line of the taskbar ("US")
            let done = with(clock, &["Using cached requests-2.31.0-py3-none-any.whl", "Using cached urllib3-2.1.0-py3-none-any.whl", "Installing collected packages: urllib3, requests", "Successfully installed requests-2.31.0 urllib3-2.1.0", "PS C:\\proj>"]);
            assert!(rose(&before, &done, prompt));
            let running = with(clock, &["Using cached requests-2.31.0-py3-none-any.whl", "Using cached urllib3-2.1.0-py3-none-any.whl", "Installing collected packages: urllib3, requests"]);
            assert!(!rose(&before, &running, prompt));
            // fewer lines went off the top
            let done = with(clock, &["PS C:\\proj> pip install -r requirements.txt", "Using cached requests-2.31.0-py3-none-any.whl", "Successfully installed requests-2.31.0", "PS C:\\proj>"]);
            assert!(rose(&before, &done, prompt));
            // output lines that start with the time of the clock
            let done = with(clock, &["14:32:05 Installing", "14:32:09 Installed", "PS C:\\proj>"]);
            assert!(rose(&before, &done, prompt));
            // and with the first line of the taskbar ("Search")
            let done = with(clock, &["Searching for updates...", "Found 2 updates", "Installing 2 updates", "PS C:\\proj>"]);
            assert!(rose(&before, &done, prompt));
            let running = with(clock, &["Searching for updates...", "Found 2 updates", "Installing 2 updates"]);
            assert!(!rose(&before, &running, prompt));
        }
        // a prompt that was empty before
        let before = with("14:32", &["PS C:\\proj> python --version", "Python 3.12.1", "PS C:\\proj>"]);
        let done = with("14:33", &["PS C:\\proj> .\\update.ps1", "Found 2 updates", "PS C:\\proj>"]);
        assert!(rose(&before, &done, prompt));
        let running = with("14:33", &["PS C:\\proj> .\\update.ps1", "Found 2 updates"]);
        assert!(!rose(&before, &running, prompt));
        // and over midnight, with the date under the time gone on as well
        let at = |clock: &str, date: &str, text: &[&str]| {
            let mut all = vec!["Administrator: Windows PowerShell".to_string()];
            all.extend(lines(text));
            all.extend(lines(&["Search", "ENG", "US", clock, date]));
            all
        };
        let before = at("23:59", "17-12-2026", &["PS C:\\proj> python --version", "Python 3.12.1", "PS C:\\proj> pip install -r requirements.txt"]);
        let done = at("00:00", "18-12-2026", &["Using cached requests-2.31.0-py3-none-any.whl", "Successfully installed requests-2.31.0", "PS C:\\proj>"]);
        assert!(rose(&before, &done, prompt));
        let running = at("00:00", "18-12-2026", &["Using cached requests-2.31.0-py3-none-any.whl", "Installing collected packages: requests"]);
        assert!(!rose(&before, &running, prompt));
    }

    #[test]
    fn a_value_under_its_label_that_reached_the_text_is_found() {
        let before = lines(&["Contoso Sync", "Syncing Documents", "Synced:", "19 of 20"]);
        let now = lines(&["Contoso Sync", "Syncing Pictures", "Synced:", "20 of 20"]);
        assert!(rose(&before, &now, "Synced: 20 of 20"));
        // with a button under it
        let (before, now) = ([before, lines(&["Cancel"])].concat(), [now, lines(&["Cancel"])].concat());
        assert!(rose(&before, &now, "Synced: 20 of 20"));
    }

    #[test]
    fn a_counter_with_a_word_before_it_is_no_clock() {
        let before = lines(&["Contoso VPN", "Locations", "Netherlands, Amsterdam", "Germany, Frankfurt", "Status: Connected", "Duration 00:12:05", "Disconnect"]);
        let now = lines(&["Contoso VPN", "Settings", "Launch at startup", "Kill switch", "Status: Connected", "Duration 00:12:41", "Disconnect"]);
        assert!(!rose(&before, &now, "Connected"));
        let clock = |one: &str, other: &str| ticked(&line_key(one), &line_key(other), one, other);
        assert!(clock("14:32", "14:33"));
        assert!(clock("17-12-2026", "18-12-2026"));
        assert!(clock("2:33:05 PM", "2:34:11 PM"));
        assert!(!clock("Duration 00:12:05", "Duration 00:12:41"));
        assert!(!clock("Step 2 of 3", "Step 3 of 3"));
        assert!(!clock("9:59", "10:00"));
        assert!(!clock("Duur 00:12:05", "Duur 00:12:41"));
        assert!(!clock("Time 00:12:05", "Time 00:12:41"));
        assert!(!clock("ETA 00:01:23", "ETA 00:01:09"));
        assert!(clock("19 of 20", "20 of 20"));
    }

    #[test]
    fn a_timer_in_a_window_is_no_clock_in_a_bar() {
        let before = ["Contoso VPN", "Locaties", "Nederland, Amsterdam", "Duitsland, Frankfurt", "Status: Verbonden"];
        let now = ["Contoso VPN", "Instellingen", "Starten bij aanmelden", "Kill switch", "Status: Verbonden"];
        let tails: [(&[&str], &[&str]); 10] = [
            (&["Duur 00:12:05", "Verbreken"], &["Duur 00:12:41", "Verbreken"]),
            (&["Tijd 00:12:05", "Verbreken"], &["Tijd 00:12:41", "Verbreken"]),
            // a label on a line of its own
            (&["Duur", "00:12:05", "Verbreken"], &["Duur", "00:12:41", "Verbreken"]),
            // no label
            (&["00:12:05", "Verbreken"], &["00:12:41", "Verbreken"]),
            (&["00:12:05"], &["00:12:41"]),
            // under a line of digits
            (&["IP: 10.8.0.12", "00:12:05", "Verbreken"], &["IP: 10.8.0.12", "00:12:41", "Verbreken"]),
            (&["+31 20 123 4567", "00:12:05"], &["+31 20 123 4567", "00:12:41"]),
            // with short lines around it
            (&["NL", "00:12:05", "Aan"], &["NL", "00:12:41", "Aan"]),
            (&["NL", "185.107.56.12", "00:12:05"], &["NL", "185.107.56.12", "00:12:41"]),
            (&["ETA", "00:01:23", "OK"], &["ETA", "00:01:09", "OK"]),
        ];
        for (then, after) in tails {
            let before = [lines(&before), lines(then)].concat();
            let now = [lines(&now), lines(after)].concat();
            assert!(!rose(&before, &now, "Verbonden"));
        }
    }

    #[test]
    fn what_is_not_there_is_not_found() {
        let read = lines(&["Installing updates...", "Please wait"]);
        assert_eq!(count(&read, "Done"), 0);
        assert_eq!(count(&read, "Failed"), 0);
        // nothing is never a text to wait for
        assert_eq!(count(&read, ""), 0);
        assert_eq!(count(&read, "   "), 0);
        assert_eq!(count(&[], "Done"), 0);
        assert!(!rose(&read, &read, ""));
    }

    #[test]
    fn small_pictures_are_read_twice_as_large() {
        // the OCR of Windows takes at most 2600 pixels a side
        assert_eq!(size_for(800, 600, 2600), (1600, 1200));
        assert_eq!(size_for(1300, 700, 2600), (2600, 1400));
        // what is too large twice over is read as it is
        assert_eq!(size_for(1920, 1200, 2600), (1920, 1200));
        assert_eq!(size_for(2560, 1440, 10_000), (2560, 1440));
        // and what is too large for the OCR is made smaller, keeping its shape
        let (wide, high) = size_for(3840, 2160, 2600);
        assert!(wide <= 2600 && (1460..=1463).contains(&high), "{wide} by {high}");
        assert!(size_for(3840, 2160, 2600).0 >= 2599);
        // never nothing
        assert_eq!(size_for(0, 0, 2600), (1, 1));
    }

    #[test]
    fn a_picture_for_the_ocr_is_opaque() {
        let mut bgra = vec![10, 20, 30, 0, 40, 50, 60, 0];
        opaque(&mut bgra);
        assert_eq!(bgra, vec![10, 20, 30, 255, 40, 50, 60, 255]);
    }

    /// A picture with words in it, made here: read for real, by macOS.
    #[cfg(target_os = "macos")]
    #[test]
    fn macos_reads_the_lines_of_a_picture_from_the_top() {
        use core_graphics::base::{kCGBitmapByteOrder32Little, kCGImageAlphaNoneSkipFirst};
        use core_graphics::color_space::CGColorSpace;
        use core_graphics::context::CGContext;
        use core_graphics::geometry::{CGPoint, CGRect, CGSize};
        // letters of five by seven dots, each dot a block of eight pixels
        const LETTERS: [(char, [u8; 7]); 8] = [
            ('D', [30, 17, 17, 17, 17, 17, 30]),
            ('O', [14, 17, 17, 17, 17, 17, 14]),
            ('N', [17, 25, 21, 19, 17, 17, 17]),
            ('E', [31, 16, 16, 30, 16, 16, 31]),
            ('R', [30, 17, 17, 30, 20, 18, 17]),
            ('A', [14, 17, 17, 31, 17, 17, 17]),
            ('Y', [17, 17, 10, 4, 4, 4, 4]),
            ('T', [31, 4, 4, 4, 4, 4, 4]),
        ];
        let (wide, high) = (480usize, 260usize);
        let mut drawn = CGContext::create_bitmap_context(None, wide, high, 8, wide * 4, &CGColorSpace::create_device_rgb(), kCGImageAlphaNoneSkipFirst | kCGBitmapByteOrder32Little);
        let block = |x: usize, y: usize, side: usize, down: usize| drawn.fill_rect(CGRect::new(&CGPoint::new(x as f64, (high - y - down) as f64), &CGSize::new(side as f64, down as f64)));
        for (line, word) in ["READY", "DONE"].iter().enumerate() {
            for (at, c) in word.chars().enumerate() {
                let dots = LETTERS.iter().find(|(letter, _)| *letter == c).unwrap().1;
                for (row, bits) in dots.iter().enumerate() {
                    for column in 0..5 {
                        if bits >> (4 - column) & 1 == 1 {
                            block(40 + at * 56 + column * 8, 40 + line * 100 + row * 8, 8, 8);
                        }
                    }
                }
            }
        }
        // black on white
        let picture: Vec<u8> = drawn.data().chunks(4).flat_map(|dot| if dot[3] != 0 { [0u8, 0, 0, 255] } else { [255u8; 4] }).collect();
        let began = Instant::now();
        let lines = vision::lines(wide, high, &picture).unwrap();
        println!("{lines:?} in {:?}", began.elapsed());
        assert_eq!(lines.iter().map(|line| line.to_uppercase()).collect::<Vec<_>>(), ["READY", "DONE"]);
        assert_eq!(vision::lines(0, 0, &[]), None);
    }
}
