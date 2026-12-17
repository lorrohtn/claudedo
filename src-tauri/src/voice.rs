//! Talking instead of typing: the microphone button next to Send (0.4.3).
//!
//! What this does on the PC, and nothing more:
//!   - While the user records, and only then, ClaudeDo has the microphone
//!     open that Windows has set as the default, through Windows' own sound
//!     service (WASAPI, with the `cpal` crate). A recording starts with a
//!     click on the button or with the microphone key (End, since 0.4.9). It
//!     ends with the next click or press, with Esc, when the window is put
//!     away, when a task is sent, and by itself after two minutes.
//!   - Since 0.4.9 what is said is written down while it is said
//!     (`write_along`): a quick draft that the window shows in grey and that
//!     is made again as more comes in, and after every pause the part before
//!     it, with care. Once the microphone is closed only what was said after
//!     the last pause is left to write down, which takes a second or two;
//!     putting the window away does not stop that, Esc does.
//!   - What is heard stays in the memory of this program. It is never
//!     written to a file, never sent anywhere and never put in the log, and
//!     ClaudeDo overwrites its own copies of it when it is done with them.
//!     (whisper.cpp gives its working memory back without overwriting it;
//!     the speech model is let go of after every recording.)
//!   - It is turned into text on this PC, by whisper.cpp, which is built
//!     into claudedo.exe (build.rs, voice_shim.cpp), with the speech model
//!     in voice\ggml-small.bin next to the program. That file is only read.
//!     Nothing here makes a connection to the network.
//!   - The text goes into the box the user types in. The user reads it, and
//!     sends it or not; only with the switch for sending after talking on
//!     (0.4.10) does the window send it by itself, when the talking was
//!     ended with the microphone button or key.
//!   - Of all this the log gets numbers: how long, how many words, which
//!     language. Never a word of what was said.

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use serde::Serialize;

use crate::log;

/// What whisper wants to hear: one channel, this many samples a second.
const RATE: u32 = 16_000;
/// The longest one recording may be, in seconds.
pub const MOST_SECONDS: u32 = 120;
/// The speech model as it is installed: this file in the folder `voice` next
/// to the program, and this many bytes. A file of another size is not the
/// one ClaudeDo came with and is not read.
const MODEL: &str = "ggml-small.bin";
const MODEL_BYTES: u64 = 487_601_967;
/// One piece of sound over which loudness is measured: 20 ms at `RATE`.
const PIECE: usize = 320;
/// Quieter than this is no speech: a microphone that is muted or switched
/// off gives less, and so does a quiet room.
const SILENT: f32 = 0.0015;
/// How much is kept before the first and after the last thing that was said.
const AROUND: usize = 15;
/// The least that counts as something said, in pieces: a click or a tap on
/// the desk is shorter.
const LEAST_SAID: usize = 8;
/// What whisper gets is at least this long, in samples. Shorter sound is
/// followed by silence.
const LEAST: usize = 20_000;
/// Quiet between two parts of what is said, in pieces: 0.6 s. After such a
/// pause, what came before is written down for good while the user talks on.
const PAUSE: usize = 30;
/// The least that is written down for good on its own, in pieces: 1.5 s of
/// talk. A shorter remark waits for what follows, which helps whisper.
const LEAST_PART: usize = 75;
/// After this much quiet, in pieces (1.5 s), a short remark goes on its own after all.
const LONG_PAUSE: usize = 75;
/// The most that waits to be written down, in pieces: 24 s.
const LONGEST_PART: usize = 1_200;
/// What goes along to whisper as what was said just before, in characters at the most.
const PROMPT_CHARS: usize = 200;

#[cfg(windows)]
const NOTHING_HEARD: &str = "Nothing was heard. Check that the microphone is not muted, and that Windows lets desktop apps use it (Settings, Privacy & security, Microphone).";
#[cfg(not(windows))]
const NOTHING_HEARD: &str = "Nothing was heard. Check that the microphone is not muted, and that macOS lets ClaudeDo use it (System Settings, Privacy & Security, Microphone).";
/// macOS: the user said no to the microphone, or ClaudeDo never got it. A
/// microphone macOS keeps from ClaudeDo opens all the same, and gives only
/// silence: so it is asked first, and once more when nothing was heard.
#[cfg(target_os = "macos")]
const NOT_ALLOWED: &str = "macOS does not let ClaudeDo use the microphone. Allow ClaudeDo in System Settings, Privacy & Security, Microphone, and try again.";
/// macOS: it asked the user about the microphone while ClaudeDo listened,
/// and the user allowed it. What came in before that was silence.
#[cfg(target_os = "macos")]
const JUST_ALLOWED: &str = "ClaudeDo may use the microphone now. Click the microphone again and talk.";
const NO_MICROPHONE: &str = "No microphone was found.";
const NO_MODEL: &str = "The speech model is missing or not complete. Install ClaudeDo again.";
const NO_PROCESSOR: &str = "The processor of this PC is too old to write down what you say.";

// ---------------------------------------------------------------- whisper

/// Asked by whisper before every stretch of work: has the user stopped it?
type Asked = unsafe extern "C" fn(who: *mut c_void) -> c_int;

// voice_shim.cpp
extern "C" {
    fn cd_voice_open(path: *const c_char) -> *mut c_void;
    fn cd_voice_close(model: *mut c_void);
    #[allow(clippy::too_many_arguments)]
    fn cd_voice_write(
        model: *mut c_void,
        samples: *const f32,
        count: c_int,
        language: *const c_char,
        threads: c_int,
        prompt: *const c_char,
        quick: c_int,
        ask: Option<Asked>,
        who: *mut c_void,
        text: *mut *mut c_char,
        heard: *mut c_char,
        heard_size: c_int,
    ) -> c_int;
    fn cd_voice_free(text: *mut c_char);
}

unsafe extern "C" fn stopped(who: *mut c_void) -> c_int {
    // `who` is the flag `Model::write` was given, and that outlives the call
    let halt = unsafe { &*(who as *const AtomicBool) };
    c_int::from(halt.load(Ordering::Relaxed))
}

/// The speech model, read into memory. Given back when it goes out of use.
struct Model(*mut c_void);

// whisper keeps nothing that belongs to one thread: the model is read on one
// thread and used on another, never on two at a time
unsafe impl Send for Model {}

struct Written {
    text: String,
    /// The code of the language the text is in, such as "nl".
    language: String,
}

enum Failed {
    /// The user stopped it.
    Stopped,
    Broken(c_int),
}

/// How whisper goes about it: the `mode` of voice_shim.cpp.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Care {
    /// With all care, listened to over thirty seconds of sound.
    Full = 0,
    /// A first draft while the user still talks: fast, and less sure.
    Draft = 1,
    /// With all care, listened to over its own length only: for a short part
    /// several times as fast as `Full`.
    Part = 2,
}

/// The care a part of this many samples gets: `Part` when it is well under
/// thirty seconds, where that saves the most.
fn care_for(samples: usize) -> Care {
    if samples < 12 * RATE as usize {
        Care::Part
    } else {
        Care::Full
    }
}

impl Model {
    fn open(path: &Path) -> Option<Model> {
        let path = CString::new(path.to_str()?).ok()?;
        let model = unsafe { cd_voice_open(path.as_ptr()) };
        (!model.is_null()).then_some(Model(model))
    }

    /// Turn sound into text: one channel at `RATE`. `prompt`: what was said
    /// just before, so the text runs on from it. `care`: how.
    fn write(&self, samples: &[f32], language: &str, threads: usize, halt: &AtomicBool, prompt: &str, care: Care) -> Result<Written, Failed> {
        let language = CString::new(language).unwrap_or_default();
        let prompt = CString::new(prompt).unwrap_or_default();
        let count = c_int::try_from(samples.len()).map_err(|_| Failed::Broken(1))?;
        let threads = c_int::try_from(threads).unwrap_or(4);
        let mut text: *mut c_char = std::ptr::null_mut();
        let mut heard = [0 as c_char; 16];
        let who = halt as *const AtomicBool as *mut c_void;
        let code = unsafe {
            cd_voice_write(
                self.0,
                samples.as_ptr(),
                count,
                language.as_ptr(),
                threads,
                prompt.as_ptr(),
                care as c_int,
                Some(stopped),
                who,
                &mut text,
                heard.as_mut_ptr(),
                heard.len() as c_int,
            )
        };
        match code {
            0 if !text.is_null() => {
                let written = unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned();
                unsafe { cd_voice_free(text) };
                let language = unsafe { CStr::from_ptr(heard.as_ptr()) }.to_string_lossy().into_owned();
                Ok(Written { text: written, language })
            }
            5 => Err(Failed::Stopped),
            other => Err(Failed::Broken(other)),
        }
    }
}

impl Drop for Model {
    fn drop(&mut self) {
        unsafe { cd_voice_close(self.0) };
    }
}

/// The recogniser is built for processors that know these instructions
/// (build.rs). On one that does not, ClaudeDo says so and does not listen:
/// it would fall over as soon as it started to write.
fn processor_fits() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") && is_x86_feature_detected!("f16c") && is_x86_feature_detected!("bmi2")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        true
    }
}

/// How many threads whisper works with. Measured on the laptop this was made
/// on (four fast cores and four slow ones), eleven seconds of speech: 5.6 s
/// with two threads, 2.8 s with four, 2.6 s with eight. So four, which leaves
/// the rest of the PC to everything else.
#[cfg(not(target_os = "macos"))]
fn threads() -> usize {
    thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 4)
}

/// macOS: one thread for each fast core (performance cores, as macOS calls
/// them), and no more than eight. whisper's threads wait for each other, so
/// one on a slow core holds all of them up. Measured on an M3 Pro (six fast
/// cores and six slow ones), eleven seconds of speech: 2.9 s with four
/// threads, 2.0 s with six, 1.9 s with eight, 3.2 s with twelve. An M1 to M4
/// has four fast cores and keeps four threads.
#[cfg(target_os = "macos")]
fn threads() -> usize {
    let mut fast: libc::c_int = 0;
    let mut size = std::mem::size_of::<libc::c_int>();
    let asked = unsafe { libc::sysctlbyname(c"hw.perflevel0.physicalcpu".as_ptr(), (&mut fast as *mut libc::c_int).cast(), &mut size, std::ptr::null_mut(), 0) };
    match usize::try_from(fast) {
        Ok(fast) if asked == 0 && fast > 0 => fast.min(8),
        _ => thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 4),
    }
}

/// The speech model among the program's own folders (engine.rs,
/// `own_folders`): the file ClaudeDo came with, whole. None: it is not there.
pub fn model(folders: &[PathBuf]) -> Option<PathBuf> {
    folders.iter().map(|dir| dir.join("voice").join(MODEL)).find(|file| file.metadata().is_ok_and(|about| about.is_file() && about.len() == MODEL_BYTES))
}

/// The language the user talks in, as whisper is told: "auto", or a code of
/// two or three letters such as "nl". Anything else counts as "auto".
pub fn language(asked: Option<&str>) -> String {
    let asked = asked.unwrap_or("").trim().to_ascii_lowercase();
    let a_code = (2..=3).contains(&asked.len()) && asked.bytes().all(|b| b.is_ascii_lowercase());
    if a_code {
        asked
    } else {
        "auto".into()
    }
}

// ---------------------------------------------------------------- sound

/// Sound that is overwritten before its memory is given back.
struct Sound(Vec<f32>);

impl Drop for Sound {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}

fn wipe(samples: &mut [f32]) {
    for sample in samples.iter_mut() {
        // written in a way the compiler may not leave out
        unsafe { std::ptr::write_volatile(sample, 0.0) };
    }
}

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

/// sin(pi x) / (pi x)
fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-9 {
        1.0
    } else {
        (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x)
    }
}

/// A Blackman window over -1..1, and nothing outside it.
fn window(t: f64) -> f64 {
    if t.abs() >= 1.0 {
        0.0
    } else {
        0.42 + 0.5 * (std::f64::consts::PI * t).cos() + 0.08 * (2.0 * std::f64::consts::PI * t).cos()
    }
}

/// How many zero crossings of the filter lie on each side of its middle.
const LOBES: f64 = 24.0;
/// The most places between two samples the filter is worked out for.
const MOST_PHASES: u64 = 1024;

/// The same sound at another number of samples a second. What the new rate
/// cannot hold (everything above half of it) is filtered out first, so it
/// does not come back as a false tone.
fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || from == 0 || to == 0 || input.is_empty() {
        return input.to_vec();
    }
    let (from, to) = (u64::from(from), u64::from(to));
    let shared = gcd(from, to);
    // sample n of the result lies at n * step / places samples of the input
    let (step, places) = (from / shared, to / shared);
    let phases = places.min(MOST_PHASES);
    // what may pass, in waves per sample of the input: all below half the
    // lower rate, with a little room to fall off in
    let pass = 0.5 * (to as f64 / from as f64).min(1.0) * 0.93;
    let reach = LOBES / (2.0 * pass);
    let half = reach.ceil() as usize;
    let width = 2 * half + 2;
    // row `phase`, place j: how much the input sample at (whole - half + j)
    // counts for a result that lies phase / phases past `whole`
    let mut table = vec![0f32; phases as usize * width];
    let mut row = vec![0f64; width];
    for phase in 0..phases as usize {
        let past = phase as f64 / phases as f64;
        let mut sum = 0.0;
        for (j, weight) in row.iter_mut().enumerate() {
            let x = past + half as f64 - j as f64;
            *weight = 2.0 * pass * sinc(2.0 * pass * x) * window(x / reach);
            sum += *weight;
        }
        // a steady level comes out as the same steady level
        for (j, weight) in row.iter().enumerate() {
            table[phase * width + j] = (*weight / sum) as f32;
        }
    }
    let length = (input.len() as u64 * to / from) as usize;
    let mut output = Vec::with_capacity(length);
    for n in 0..length as u64 {
        let at = n * step;
        let mut whole = (at / places) as i64;
        let rest = at % places;
        let mut phase = if phases == places { rest } else { (rest * phases + places / 2) / places };
        if phase == phases {
            phase = 0;
            whole += 1;
        }
        let row = &table[phase as usize * width..][..width];
        let first = whole - half as i64;
        // the part of the row that lies inside the input
        let begin = (-first).clamp(0, width as i64) as usize;
        let end = (input.len() as i64 - first).clamp(0, width as i64) as usize;
        let mut sum = 0f32;
        for j in begin..end {
            sum += row[j] * input[(first + j as i64) as usize];
        }
        output.push(sum);
    }
    output
}

/// How loud each piece of 20 ms is: the root of the mean square.
fn loudness(samples: &[f32]) -> Vec<f32> {
    samples.chunks(PIECE).map(|piece| (piece.iter().map(|v| f64::from(*v) * f64::from(*v)).sum::<f64>() / piece.len() as f64).sqrt() as f32).collect()
}

/// The part of the sound in which something is said, with a little before
/// and after it. None: nothing was said.
fn spoken(samples: &[f32]) -> Option<Range<usize>> {
    let loud = loudness(samples);
    // the loudest tenth of a second: one click does not make it
    let loudest = loud.windows(5).map(|five| (five.iter().map(|v| v * v).sum::<f32>() / 5.0).sqrt()).fold(0f32, f32::max);
    if loudest < SILENT {
        return None;
    }
    let floor = (loudest * 0.06).max(SILENT * 0.5);
    if loud.iter().filter(|v| **v >= floor).count() < LEAST_SAID {
        return None;
    }
    let first = loud.iter().position(|v| *v >= floor)?;
    let last = loud.iter().rposition(|v| *v >= floor)?;
    let begin = first.saturating_sub(AROUND) * PIECE;
    let end = ((last + 1 + AROUND) * PIECE).min(samples.len());
    Some(begin..end)
}

/// Take a steady offset out of the sound: some microphones give one, and it
/// would count as loudness.
fn level_out(samples: &mut [f32]) {
    if samples.is_empty() {
        return;
    }
    let mean = (samples.iter().map(|v| f64::from(*v)).sum::<f64>() / samples.len() as f64) as f32;
    for sample in samples.iter_mut() {
        *sample -= mean;
    }
}

/// Bring quiet sound up to a level whisper hears well, and sound that is too
/// loud back within bounds. Never more than thirty times louder: a hiss is
/// not made into a voice.
fn bring_up(samples: &mut [f32]) {
    let peak = samples.iter().fold(0f32, |most, v| most.max(v.abs()));
    if peak <= 0.0 || !peak.is_finite() {
        return;
    }
    let gain = (0.7 / peak).min(30.0);
    if (gain - 1.0).abs() < 0.05 {
        return;
    }
    for sample in samples.iter_mut() {
        *sample *= gain;
    }
}

/// What whisper wrote, as it goes into the box: one line, nothing around it,
/// without the mark whisper leaves where nobody spoke, and without words it
/// says over and over (`unrepeated`).
fn tidy(text: &str) -> String {
    unrepeated(&text.replace("[BLANK_AUDIO]", " ").split_whitespace().collect::<Vec<_>>())
}

/// A word as two words are compared: small letters, no punctuation around it.
fn bare(word: &str) -> String {
    word.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()
}

/// Where the sound ends, whisper sometimes says the same words again and
/// again. Two to twelve words that follow themselves at once are kept once,
/// and so is one word that comes four times or more in a row. A word said
/// twice ("no, no") stays.
fn unrepeated(words: &[&str]) -> String {
    let mut words: Vec<&str> = words.to_vec();
    let mut at = 0;
    while at < words.len() {
        let same = |a: usize, b: usize, n: usize, words: &[&str]| (0..n).all(|k| bare(words[a + k]) == bare(words[b + k]));
        // one word four times or more
        let run = words[at..].iter().take_while(|word| bare(word) == bare(words[at])).count();
        if run >= 4 {
            words.drain(at + 1..at + run);
            continue;
        }
        let mut cut = false;
        for n in 2..=12 {
            if at + 2 * n > words.len() {
                break;
            }
            if same(at, at + n, n, &words) {
                words.drain(at + n..at + 2 * n);
                cut = true;
                break;
            }
        }
        if !cut {
            at += 1;
        }
    }
    words.join(" ")
}

/// A part of what was said, ready for whisper: brought up, and followed by
/// silence when it is shorter than `LEAST`.
fn prepared(part: &[f32]) -> Sound {
    let mut said = Sound(Vec::with_capacity(part.len().max(LEAST)));
    said.0.extend_from_slice(part);
    bring_up(&mut said.0);
    if said.0.len() < LEAST {
        said.0.resize(LEAST, 0.0);
    }
    said
}

/// Put the text of one more part behind what was written down before.
fn join(text: &mut String, more: &str) {
    if more.is_empty() {
        return;
    }
    if !text.is_empty() {
        text.push(' ');
    }
    text.push_str(more);
}

/// The end of what was written down so far, for whisper to run on from:
/// at most `PROMPT_CHARS` characters, beginning with a whole word.
fn prompt_of(text: &str) -> String {
    let count = text.chars().count();
    if count <= PROMPT_CHARS {
        return text.to_string();
    }
    let end: String = text.chars().skip(count - PROMPT_CHARS).collect();
    match end.split_once(' ') {
        Some((_, rest)) => rest.to_string(),
        None => end,
    }
}

/// Where the sound that waits to be written down may be cut for good: in a
/// pause, after the user said enough. The middle of the last such pause, as
/// a place in `samples`. None: no such place yet, it is all one part still.
///
/// A pause is `PAUSE` of quiet after at least `LEAST_PART` of talk. Quiet up
/// to the end counts as a pause too: the user stopped talking for now; after
/// `LONG_PAUSE` of it, what came before goes however short it was. Who talks
/// on without a pause is cut at `LONGEST_PART`, in the quietest tenth of a
/// second that is to be found.
fn part_end(samples: &[f32]) -> Option<usize> {
    let loud = loudness(samples);
    let loudest = loud.windows(5).map(|five| (five.iter().map(|v| v * v).sum::<f32>() / 5.0).sqrt()).fold(0f32, f32::max);
    if loudest < SILENT {
        return None;
    }
    let floor = (loudest * 0.1).max(SILENT);
    let first = loud.iter().position(|v| *v >= floor)?;
    let mut cut = None;
    let mut quiet_since: Option<usize> = None;
    for (at, v) in loud.iter().enumerate().skip(first) {
        if *v < floor {
            quiet_since.get_or_insert(at);
        } else if let Some(since) = quiet_since.take() {
            if at - since >= PAUSE && since - first >= LEAST_PART {
                cut = Some((since + at) / 2);
            }
        }
    }
    if let Some(since) = quiet_since {
        let (quiet, said) = (loud.len() - since, since - first);
        if (quiet >= PAUSE && said >= LEAST_PART) || (quiet >= LONG_PAUSE && said >= LEAST_SAID) {
            cut = Some(since + PAUSE / 2);
        }
    }
    if cut.is_none() && loud.len() >= LONGEST_PART {
        // the quietest tenth of a second, after the first ten seconds of talk and before the last half second
        let from = (first + 500).min(loud.len());
        let to = loud.len().saturating_sub(25);
        cut = (from..to.saturating_sub(5))
            .min_by(|a, b| loud[*a..*a + 5].iter().sum::<f32>().total_cmp(&loud[*b..*b + 5].iter().sum::<f32>()))
            .map(|at| at + 2)
            .or(Some(LONGEST_PART));
    }
    cut.map(|piece| (piece * PIECE).min(samples.len()))
}

/// How loud a piece of sound is on the meter in the window: 0 at 60 dB under
/// full and quieter, 1 at 12 dB under full and louder.
fn meter(loud: f32) -> f32 {
    if loud.is_nan() || loud <= 0.0 {
        return 0.0;
    }
    ((20.0 * loud.log10() + 60.0) / 48.0).clamp(0.0, 1.0)
}

fn counted(n: usize, one: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {one}s")
    }
}

// ---------------------------------------------------------------- the microphone

/// What the microphone's own thread and the rest of the program share.
struct Heard {
    /// One channel, at the rate of the microphone. Room for the longest
    /// recording is taken before the first sample comes in, so the sound
    /// never moves in memory and is all in one place to overwrite.
    samples: Mutex<Vec<f32>>,
    /// How many samples came in, kept or not.
    frames: AtomicUsize,
    /// How loud the last piece was, as the bits of an f32.
    loud: AtomicU32,
    /// The recording is as long as it may get.
    full: AtomicBool,
    /// What the sound service said when it stopped by itself.
    broken: Mutex<Option<String>>,
}

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// Where the sound service hands its sound in.
struct Sink {
    heard: Arc<Heard>,
    channels: usize,
    /// The most samples that are kept.
    most: usize,
}

impl Sink {
    /// One piece of sound as the microphone gives it: every channel in turn.
    /// Kept as one channel, the mean of them all.
    fn take<T>(&self, data: &[T])
    where
        T: Copy,
        f32: FromSample<T>,
    {
        let channels = self.channels.max(1);
        let mut squares = 0f64;
        let mut count = 0usize;
        let mut samples = held(&self.heard.samples);
        for frame in data.chunks_exact(channels) {
            let one = frame.iter().map(|v| f32::from_sample_(*v)).sum::<f32>() / channels as f32;
            squares += f64::from(one) * f64::from(one);
            count += 1;
            if samples.len() < self.most {
                samples.push(one);
            } else {
                self.heard.full.store(true, Ordering::Relaxed);
            }
        }
        drop(samples);
        if count > 0 {
            self.heard.frames.fetch_add(count, Ordering::Relaxed);
            self.heard.loud.store(((squares / count as f64).sqrt() as f32).to_bits(), Ordering::Relaxed);
        }
    }
}

fn listen_as<T>(device: &cpal::Device, config: &cpal::StreamConfig, sink: Sink) -> Result<cpal::Stream, String>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let heard = sink.heard.clone();
    device
        .build_input_stream(
            config,
            move |data: &[T], _: &cpal::InputCallbackInfo| sink.take(data),
            move |error| *held(&heard.broken) = Some(error.to_string()),
            None,
        )
        .map_err(|e| not_opened(&e.to_string()))
}

/// Why the microphone did not open, and the most likely thing to look at: on
/// a PC where Windows keeps the microphone from desktop apps, opening it is
/// what fails.
#[cfg(windows)]
fn not_opened(why: &str) -> String {
    format!("The microphone could not be opened ({}). Check that Windows lets desktop apps use it (Settings, Privacy & security, Microphone).", why.trim().trim_end_matches('.'))
}

#[cfg(not(windows))]
fn not_opened(why: &str) -> String {
    format!("The microphone could not be opened ({}). Check that macOS lets ClaudeDo use it (System Settings, Privacy & Security, Microphone).", why.trim().trim_end_matches('.'))
}

/// macOS: whether ClaudeDo may use the microphone, as macOS has it written
/// down (AVCaptureDevice). Only read: this never makes macOS ask the user.
#[cfg(target_os = "macos")]
mod permission {
    use std::ffi::{c_char, c_void};

    #[link(name = "AVFoundation", kind = "framework")]
    extern "C" {
        static AVMediaTypeAudio: *const c_void;
    }

    #[link(name = "objc", kind = "dylib")]
    extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *const c_void;
        fn objc_msgSend();
        fn objc_autoreleasePoolPush() -> *mut c_void;
        fn objc_autoreleasePoolPop(pool: *mut c_void);
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    pub enum Microphone {
        /// The user allowed it.
        Allowed,
        /// The user said no, or the Mac is managed so that it may not.
        Refused,
        /// Not asked yet: opening the microphone makes macOS ask.
        NotAsked,
    }

    pub fn microphone() -> Microphone {
        // AVAuthorizationStatus: 0 not determined, 1 restricted, 2 denied, 3 authorized
        let status = unsafe {
            let pool = objc_autoreleasePoolPush();
            let class = objc_getClass(c"AVCaptureDevice".as_ptr());
            let status = if class.is_null() {
                0
            } else {
                let send: unsafe extern "C" fn(*mut c_void, *const c_void, *const c_void) -> isize = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
                send(class, sel_registerName(c"authorizationStatusForMediaType:".as_ptr()), AVMediaTypeAudio)
            };
            objc_autoreleasePoolPop(pool);
            status
        };
        match status {
            3 => Microphone::Allowed,
            1 | 2 => Microphone::Refused,
            _ => Microphone::NotAsked,
        }
    }
}

/// What the user is told when the recording held nothing but silence.
/// `asked`: macOS had not asked the user about the microphone yet when it
/// was opened.
#[cfg(not(target_os = "macos"))]
fn nothing_heard(_asked: bool) -> String {
    NOTHING_HEARD.into()
}

#[cfg(target_os = "macos")]
fn nothing_heard(asked: bool) -> String {
    match permission::microphone() {
        permission::Microphone::Allowed if asked => JUST_ALLOWED.into(),
        permission::Microphone::Allowed => NOTHING_HEARD.into(),
        _ => NOT_ALLOWED.into(),
    }
}

/// Open the default microphone and let its sound come in. The stream has to
/// stay on the thread that made it.
fn open(heard: &Arc<Heard>) -> Result<(cpal::Stream, u32, u16), String> {
    let device = cpal::default_host().default_input_device().ok_or(NO_MICROPHONE)?;
    let supported = device.default_input_config().map_err(|e| format!("The microphone could not be asked how it gives its sound: {e}"))?;
    let format = supported.sample_format();
    let config = supported.config();
    let (rate, channels) = (config.sample_rate.0, config.channels);
    if !(8_000..=384_000).contains(&rate) || channels == 0 {
        return Err(format!("The microphone gives its sound at {rate} Hz on {channels} channels, which ClaudeDo cannot read."));
    }
    let most = rate as usize * MOST_SECONDS as usize;
    held(&heard.samples).reserve_exact(most);
    let sink = Sink { heard: heard.clone(), channels: usize::from(channels), most };
    let stream = match format {
        SampleFormat::F32 => listen_as::<f32>(&device, &config, sink),
        SampleFormat::I16 => listen_as::<i16>(&device, &config, sink),
        SampleFormat::U16 => listen_as::<u16>(&device, &config, sink),
        SampleFormat::I32 => listen_as::<i32>(&device, &config, sink),
        SampleFormat::I24 => listen_as::<cpal::I24>(&device, &config, sink),
        SampleFormat::I8 => listen_as::<i8>(&device, &config, sink),
        SampleFormat::U8 => listen_as::<u8>(&device, &config, sink),
        SampleFormat::F64 => listen_as::<f64>(&device, &config, sink),
        #[allow(unreachable_patterns)]
        other => Err(format!("The microphone gives its sound as {other}, which ClaudeDo cannot read.")),
    }?;
    stream.play().map_err(|e| not_opened(&e.to_string()))?;
    Ok((stream, rate, channels))
}

/// The microphone, open and listening, on a thread of its own.
struct Recorder {
    heard: Arc<Heard>,
    rate: u32,
    channels: u16,
    /// macOS had not asked the user about the microphone yet: opening it
    /// made macOS ask (`nothing_heard`). Never so on Windows.
    asked: bool,
    stop: Option<mpsc::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Recorder {
    /// Open the microphone. Comes back when sound comes in, or with why not.
    fn start() -> Result<Recorder, String> {
        // macOS gives silence from a microphone the user said no to, as if
        // it were open: ClaudeDo asks first, and does not open it then
        #[cfg(target_os = "macos")]
        let asked = match permission::microphone() {
            permission::Microphone::Refused => return Err(NOT_ALLOWED.into()),
            permission::Microphone::NotAsked => true,
            permission::Microphone::Allowed => false,
        };
        #[cfg(not(target_os = "macos"))]
        let asked = false;
        let heard = Arc::new(Heard {
            samples: Mutex::new(Vec::new()),
            frames: AtomicUsize::new(0),
            loud: AtomicU32::new(0),
            full: AtomicBool::new(false),
            broken: Mutex::new(None),
        });
        let (ready, is_ready) = mpsc::channel();
        let (stop, stop_asked) = mpsc::channel::<()>();
        let theirs = heard.clone();
        let thread = thread::Builder::new()
            .name("claudedo-voice".into())
            .spawn(move || match open(&theirs) {
                Ok((stream, rate, channels)) => {
                    let _ = ready.send(Ok((rate, channels)));
                    // Until the user is done. Whatever happens to the rest of
                    // the program, the microphone is never open longer than
                    // one recording may take.
                    let _ = stop_asked.recv_timeout(Duration::from_secs(u64::from(MOST_SECONDS) + 2));
                    drop(stream);
                }
                Err(why) => {
                    let _ = ready.send(Err(why));
                }
            })
            .map_err(|e| format!("ClaudeDo could not start to listen: {e}"))?;
        match is_ready.recv_timeout(Duration::from_secs(8)) {
            Ok(Ok((rate, channels))) => Ok(Recorder { heard, rate, channels, asked, stop: Some(stop), thread: Some(thread) }),
            Ok(Err(why)) => {
                let _ = thread.join();
                Err(why)
            }
            // Nobody is left to tell the thread to stop: should it get the
            // microphone open after all, it finds that out and closes it.
            Err(_) => Err("The microphone did not answer.".into()),
        }
    }

    fn level(&self) -> Level {
        Level {
            level: meter(f32::from_bits(self.heard.loud.load(Ordering::Relaxed))),
            seconds: self.heard.frames.load(Ordering::Relaxed) as f32 / self.rate as f32,
            full: self.heard.full.load(Ordering::Relaxed),
            text: String::new(),
            draft: String::new(),
        }
    }

    /// Close the microphone. Comes back when it is closed.
    fn close(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }

    /// Close the microphone and give what it heard, with its rate.
    fn finish(mut self) -> (Sound, u32, Option<String>) {
        self.close();
        let sound = Sound(std::mem::take(&mut *held(&self.heard.samples)));
        let broken = held(&self.heard.broken).take();
        (sound, self.rate, broken)
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.close();
        wipe(&mut held(&self.heard.samples));
    }
}

// ---------------------------------------------------------------- writing along (0.4.9)

/// What has been written down while the user talks, for the window to show
/// in grey. Words only, never sound; they go nowhere but the window.
#[derive(Default)]
struct Shown {
    /// For good: the parts that ended in a pause.
    text: String,
    /// A first draft of what was said since, made again as more comes in.
    draft: String,
}

/// What the writer along the way gives back when the recording is over.
struct Along {
    /// The speech model, for what is left. None: it could not be read.
    model: Option<Model>,
    /// How far the recording was written down for good, in samples of the microphone.
    done: usize,
    /// What was written down for good.
    text: String,
    /// The language of the last part, as whisper heard it.
    language: String,
    /// How many parts were written down for good, and how many drafts were made.
    parts: usize,
    drafts: usize,
}

/// Writes down what the user says while they say it, on a thread of its own
/// that reads the speech model first. It takes what came in since the last
/// part it wrote down for good. When that ends in a pause, it writes it down
/// for good, with the care of the final text. Until then it makes a quick
/// draft of it, again and again as more comes in. So when the user is done,
/// only what they said since their last pause is left to write down.
fn write_along(heard: Arc<Heard>, rate: u32, path: PathBuf, language: String, ending: Arc<AtomicBool>, shown: Arc<Mutex<Shown>>) -> Along {
    let mut along = Along { model: None, done: 0, text: String::new(), language: String::new(), parts: 0, drafts: 0 };
    let Some(model) = Model::open(&path) else { return along };
    let threads = threads();
    // a new draft once a third of a second more has come in, at the most
    let step = (rate / 3) as usize;
    let to_microphone = |at: usize| (at as u64 * u64::from(rate) / u64::from(RATE)) as usize;
    let mut seen = 0usize;
    while !ending.load(Ordering::Relaxed) {
        // taken in one go: the recording may be closed and taken away at any moment
        let waiting = {
            let samples = held(&heard.samples);
            let have = samples.len();
            (have >= along.done + PIECE && have >= seen + step).then(|| (Sound(samples[along.done..have].to_vec()), have))
        };
        let Some((waiting, have)) = waiting else {
            thread::sleep(Duration::from_millis(80));
            continue;
        };
        seen = have;
        let mut ready = Sound(resample(&waiting.0, rate, RATE));
        drop(waiting);
        level_out(&mut ready.0);
        if let Some(end) = part_end(&ready.0) {
            if let Some(part) = spoken(&ready.0[..end]) {
                let said = prepared(&ready.0[..end][part]);
                match model.write(&said.0, &language, threads, &ending, &prompt_of(&along.text), care_for(said.0.len())) {
                    Ok(written) => {
                        join(&mut along.text, &tidy(&written.text));
                        along.language = written.language;
                        along.parts += 1;
                    }
                    // stopped, or it did not work: what is left is written down at the end
                    Err(_) => break,
                }
            }
            along.done = (along.done + to_microphone(end)).min(have);
            // what came after the pause gets its draft at once
            seen = 0;
            let mut now = held(&shown);
            now.text.clone_from(&along.text);
            now.draft.clear();
            continue;
        }
        match spoken(&ready.0) {
            None => {
                // nothing said yet: a long silence is not looked at again and again
                if ready.0.len() > 2 * RATE as usize {
                    along.done = (along.done + to_microphone(ready.0.len() - RATE as usize / 2)).min(have);
                }
                held(&shown).draft.clear();
            }
            Some(part) => {
                let said = prepared(&ready.0[part]);
                match model.write(&said.0, &language, threads, &ending, &prompt_of(&along.text), Care::Draft) {
                    Ok(written) => {
                        held(&shown).draft = tidy(&written.text);
                        along.drafts += 1;
                    }
                    Err(_) => break,
                }
            }
        }
    }
    along.model = Some(model);
    along
}

/// The writer along the way, for one recording.
struct Live {
    worker: Option<JoinHandle<Along>>,
    /// Set: the recording is over, stop what is being written.
    ending: Arc<AtomicBool>,
    shown: Arc<Mutex<Shown>>,
}

impl Live {
    fn start(heard: Arc<Heard>, rate: u32, path: PathBuf, language: String) -> Live {
        let ending = Arc::new(AtomicBool::new(false));
        let shown = Arc::new(Mutex::new(Shown::default()));
        let (theirs, seen) = (ending.clone(), shown.clone());
        let worker = thread::Builder::new()
            .name("claudedo-voice-writer".into())
            .spawn(move || write_along(heard, rate, path, language, theirs, seen))
            .ok();
        Live { worker, ending, shown }
    }

    /// The recording is over: what the writer wrote down for good, and the
    /// model. Waits until it has stopped. None: there was no writer.
    fn end(mut self) -> Option<Along> {
        self.ending.store(true, Ordering::Relaxed);
        self.worker.take()?.join().ok()
    }
}

impl Drop for Live {
    /// Stopped with nothing kept: the writer stops by itself, and nobody waits for it.
    fn drop(&mut self) {
        self.ending.store(true, Ordering::Relaxed);
    }
}

// ---------------------------------------------------------------- one recording at a time

/// What the window shows while ClaudeDo listens.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Level {
    /// How loud the microphone hears right now, from 0 to 1.
    pub level: f32,
    /// How long ClaudeDo has listened.
    pub seconds: f32,
    /// The recording is as long as it may get.
    pub full: bool,
    /// What was written down for good so far, and a draft of what was said
    /// since (0.4.9). The window shows both in grey until the user is done.
    pub text: String,
    pub draft: String,
}

/// A recording under way.
struct Take {
    recorder: Recorder,
    /// Reads the speech model while the user talks, and writes along.
    live: Live,
    language: String,
}

enum Stage {
    Idle,
    /// The microphone is being opened, for the start with this number.
    Opening(u64),
    Listening(Take),
    /// What was said is being written down. The flag stops it.
    Writing(Arc<AtomicBool>),
}

pub struct Voice {
    stage: Mutex<Stage>,
    /// Every start gets a number of its own, so a start that was stopped
    /// while the microphone opened knows it is not the one being waited for.
    starts: AtomicU64,
}

impl Voice {
    pub fn new() -> Self {
        Self { stage: Mutex::new(Stage::Idle), starts: AtomicU64::new(0) }
    }

    /// Open the microphone and listen until `stop` or `cancel`. False: it was
    /// stopped again before the microphone was open, which is no failure.
    pub fn start(&self, model: Option<PathBuf>, language: &str) -> Result<bool, String> {
        let mine = self.starts.fetch_add(1, Ordering::Relaxed) + 1;
        {
            let mut stage = held(&self.stage);
            match *stage {
                Stage::Idle => {}
                Stage::Opening(_) | Stage::Listening(_) => return Err("ClaudeDo is listening already.".into()),
                Stage::Writing(_) => return Err("ClaudeDo is still writing down what you said.".into()),
            }
            if model.is_none() {
                log::line("voice: the speech model is not there, or not whole");
                return Err(NO_MODEL.into());
            }
            if !processor_fits() {
                log::line("voice: this processor lacks AVX2, FMA, F16C or BMI2, which the recogniser is built for");
                return Err(NO_PROCESSOR.into());
            }
            *stage = Stage::Opening(mine);
        }
        // Opened without holding on to the stage: whoever wants to stop it
        // does not have to wait for a microphone that is slow to answer.
        let opened = Recorder::start();
        let mut stage = held(&self.stage);
        let still_wanted = matches!(*stage, Stage::Opening(theirs) if theirs == mine);
        match (opened, model) {
            (Ok(recorder), Some(model)) if still_wanted => {
                log::line(&format!("voice: listening, the microphone gives {} Hz on {}, language {language}", recorder.rate, counted(usize::from(recorder.channels), "channel")));
                let live = Live::start(recorder.heard.clone(), recorder.rate, model, language.to_string());
                *stage = Stage::Listening(Take { recorder, live, language: language.to_string() });
                Ok(true)
            }
            (Err(why), _) => {
                if still_wanted {
                    *stage = Stage::Idle;
                }
                log::line(&format!("voice: no microphone: {why}"));
                Err(why)
            }
            // stopped while the microphone opened: it is closed again at once
            (Ok(recorder), _) => {
                drop(stage);
                drop(recorder);
                Ok(false)
            }
        }
    }

    /// How it stands while ClaudeDo listens. None: it is not listening.
    pub fn level(&self) -> Option<Level> {
        match &*held(&self.stage) {
            Stage::Listening(take) => {
                let mut level = take.recorder.level();
                let shown = held(&take.live.shown);
                level.text.clone_from(&shown.text);
                level.draft.clone_from(&shown.draft);
                Some(level)
            }
            _ => None,
        }
    }

    /// Close the microphone and write down what was said. None: the user
    /// stopped it before it was written down.
    pub fn stop(&self) -> Result<Option<String>, String> {
        let (take, halt) = {
            let mut stage = held(&self.stage);
            match std::mem::replace(&mut *stage, Stage::Idle) {
                Stage::Listening(take) => {
                    let halt = Arc::new(AtomicBool::new(false));
                    *stage = Stage::Writing(halt.clone());
                    (take, halt)
                }
                other => {
                    *stage = other;
                    return Err("ClaudeDo was not listening.".into());
                }
            }
        };
        let written = write_down(take, &halt);
        *held(&self.stage) = Stage::Idle;
        written
    }

    /// Close the microphone and keep nothing of what it heard. True: it was
    /// open, or being opened. A recording that is closed already and is
    /// being written down is left alone.
    pub fn close(&self, why: &str) -> bool {
        let mut stage = held(&self.stage);
        match std::mem::replace(&mut *stage, Stage::Idle) {
            // `start` finds out that it is no longer wanted, and closes the
            // microphone as soon as it has it
            Stage::Opening(_) => {
                log::line(&format!("voice: stopped before the microphone was open, {why}"));
                true
            }
            Stage::Listening(take) => {
                drop(stage);
                // closes the microphone and overwrites what it heard
                drop(take);
                log::line(&format!("voice: stopped listening, {why}. Nothing was kept"));
                true
            }
            other => {
                *stage = other;
                false
            }
        }
    }

    /// Stop listening, or stop writing down, and keep nothing. True: there
    /// was something to stop.
    pub fn cancel(&self, why: &str) -> bool {
        if self.close(why) {
            return true;
        }
        match &*held(&self.stage) {
            // `write_down` puts it in the log when it has stopped
            Stage::Writing(halt) => {
                halt.store(true, Ordering::Relaxed);
                true
            }
            _ => false,
        }
    }
}

/// From a recording to its text. The microphone is closed first. Since 0.4.9
/// most of it was written down while the user talked (`write_along`): here
/// only what they said after their last pause is left.
fn write_down(take: Take, halt: &AtomicBool) -> Result<Option<String>, String> {
    let Take { recorder, live, language } = take;
    // the writer stops what it is doing; what it had not finished is part of the rest
    live.ending.store(true, Ordering::Relaxed);
    let asked = recorder.asked;
    let (sound, rate, broken) = recorder.finish();
    let seconds = sound.0.len() as f32 / rate as f32;
    let begun = Instant::now();
    let Some(Along { model: Some(model), done, text, language: heard_in, parts, drafts }) = live.end() else {
        log::line("voice: the speech model could not be read");
        return Err(NO_MODEL.into());
    };
    if halt.load(Ordering::Relaxed) {
        log::line("voice: stopped before anything was written down");
        return Ok(None);
    }
    let mut ready = Sound(resample(&sound.0[done.min(sound.0.len())..], rate, RATE));
    drop(sound);
    level_out(&mut ready.0);
    let mut text = text;
    let mut language_heard = heard_in;
    let mut rest = 0.0;
    if let Some(part) = spoken(&ready.0) {
        let said = prepared(&ready.0[part]);
        drop(ready);
        if halt.load(Ordering::Relaxed) {
            log::line("voice: stopped before anything was written down");
            return Ok(None);
        }
        match model.write(&said.0, &language, threads(), halt, &prompt_of(&text), care_for(said.0.len())) {
            Ok(written) => {
                join(&mut text, &tidy(&written.text));
                if !written.language.is_empty() {
                    language_heard = written.language;
                }
                rest = said.0.len() as f32 / RATE as f32;
            }
            Err(Failed::Stopped) => {
                log::line("voice: stopped before anything was written down");
                return Ok(None);
            }
            Err(Failed::Broken(code)) => {
                log::line(&format!("voice: writing down did not work (whisper said {code})"));
                return Err("What you said could not be written down.".into());
            }
        }
    }
    let words = text.split_whitespace().count();
    log::line(&format!(
        "voice: {seconds:.1} s heard, {} written down while listening and {} shown as a draft, the last {rest:.1} s written down in {:.1} s after the stop: {}, language {}",
        counted(parts, "part"),
        counted(drafts, "time"),
        begun.elapsed().as_secs_f32(),
        counted(words, "word"),
        if language_heard.is_empty() { "unknown" } else { language_heard.as_str() }
    ));
    if !text.is_empty() {
        return Ok(Some(text));
    }
    log::line(&format!("voice: nothing was heard in {seconds:.1} s"));
    Err(match broken {
        Some(why) => format!("The microphone stopped: {why}"),
        None => nothing_heard(asked),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f64, rate: u32, seconds: f64, height: f32) -> Vec<f32> {
        (0..(f64::from(rate) * seconds) as usize).map(|n| height * (2.0 * std::f64::consts::PI * hz * n as f64 / f64::from(rate)).sin() as f32).collect()
    }

    /// The largest difference between a resampled tone and the tone it
    /// should be, away from the ends where the sound begins and stops.
    fn off(hz: f64, from: u32, to: u32) -> f32 {
        let made = resample(&tone(hz, from, 0.5, 0.8), from, to);
        let meant = tone(hz, to, 0.5, 0.8);
        let edge = to as usize / 20;
        (edge..made.len().min(meant.len()) - edge).map(|n| (made[n] - meant[n]).abs()).fold(0f32, f32::max)
    }

    #[test]
    fn sound_at_the_rate_whisper_wants_is_left_as_it_is() {
        let sound = tone(440.0, 16_000, 0.1, 0.5);
        assert_eq!(resample(&sound, 16_000, 16_000), sound);
        assert!(resample(&[], 48_000, 16_000).is_empty());
    }

    #[test]
    fn a_resampled_recording_is_as_long_as_it_was() {
        assert_eq!(resample(&vec![0.0; 48_000], 48_000, 16_000).len(), 16_000);
        assert_eq!(resample(&vec![0.0; 44_100], 44_100, 16_000).len(), 16_000);
        assert_eq!(resample(&vec![0.0; 8_000], 8_000, 16_000).len(), 16_000);
        assert_eq!(resample(&vec![0.0; 96_000], 96_000, 16_000).len(), 16_000);
    }

    #[test]
    fn a_steady_level_stays_the_same_level() {
        for from in [48_000, 44_100, 32_000, 8_000] {
            let made = resample(&vec![0.5; from as usize / 2], from, 16_000);
            for value in &made[800..made.len() - 800] {
                assert!((value - 0.5).abs() < 1e-4, "{from} Hz: {value}");
            }
        }
    }

    #[test]
    fn a_voice_comes_through_as_it_was() {
        // the rates microphones give, and tones from the range of a voice
        for from in [48_000, 44_100, 96_000, 32_000, 22_050, 8_000] {
            for hz in [200.0, 1_000.0, 3_000.0] {
                let most = off(hz, from, 16_000);
                assert!(most < 0.01, "{hz} Hz from {from} Hz is off by {most}");
            }
        }
        // a rate that shares little with 16000: the filter is then worked
        // out for the nearest of 1024 places between two samples
        let most = off(1_000.0, 44_101, 16_000);
        assert!(most < 0.02, "off by {most}");
    }

    #[test]
    fn what_the_new_rate_cannot_hold_is_filtered_out() {
        // 12 kHz does not fit in 16000 samples a second: unfiltered it would
        // come back as a tone of 4 kHz that nobody made
        for from in [48_000, 44_100, 96_000] {
            let made = resample(&tone(12_000.0, from, 0.5, 0.8), from, 16_000);
            let most = made[800..made.len() - 800].iter().fold(0f32, |most, v| most.max(v.abs()));
            assert!(most < 0.008, "{from} Hz: {most} is left");
        }
    }

    #[test]
    fn silence_and_a_click_are_nothing_said() {
        assert_eq!(spoken(&vec![0.0; 48_000]), None);
        assert_eq!(spoken(&[]), None);
        // the hiss of a quiet room
        let hiss: Vec<f32> = (0..48_000u32).map(|n| if n % 2 == 0 { 0.0006 } else { -0.0006 }).collect();
        assert_eq!(spoken(&hiss), None);
        // one loud click of 60 ms in three seconds of silence
        let mut click = vec![0.0; 48_000];
        click[16_000..16_960].copy_from_slice(&tone(1_000.0, 16_000, 0.06, 0.5));
        assert_eq!(spoken(&click), None);
    }

    #[test]
    fn what_was_said_is_kept_with_a_little_around_it() {
        // a second of silence, a second of voice, a second of silence
        let mut sound = vec![0.0; 48_000];
        sound[16_000..32_000].copy_from_slice(&tone(300.0, 16_000, 1.0, 0.2));
        let part = spoken(&sound).unwrap();
        assert_eq!(part, 16_000 - AROUND * PIECE..32_000 + AROUND * PIECE);
        // a quiet voice counts as well
        let mut quiet = vec![0.0; 48_000];
        quiet[16_000..32_000].copy_from_slice(&tone(300.0, 16_000, 1.0, 0.006));
        assert_eq!(spoken(&quiet), Some(16_000 - AROUND * PIECE..32_000 + AROUND * PIECE));
        // a recording that is voice from end to end is kept whole
        let all = tone(300.0, 16_000, 1.0, 0.2);
        assert_eq!(spoken(&all), Some(0..16_000));
    }

    #[test]
    fn a_steady_offset_is_no_sound() {
        let mut offset = vec![0.02f32; 48_000];
        level_out(&mut offset);
        assert_eq!(spoken(&offset), None);
        let mut nothing: Vec<f32> = Vec::new();
        level_out(&mut nothing);
    }

    #[test]
    fn quiet_sound_is_brought_up_and_never_past_thirty_times() {
        let mut quiet = tone(300.0, 16_000, 0.1, 0.07);
        bring_up(&mut quiet);
        let peak = quiet.iter().fold(0f32, |most, v| most.max(v.abs()));
        assert!((peak - 0.7).abs() < 0.01, "{peak}");
        let mut hiss = tone(300.0, 16_000, 0.1, 0.001);
        bring_up(&mut hiss);
        let peak = hiss.iter().fold(0f32, |most, v| most.max(v.abs()));
        assert!((peak - 0.03).abs() < 0.001, "{peak}");
        // too loud comes back within bounds, and silence stays silence
        let mut loud = vec![1.4, -1.4, 0.7];
        bring_up(&mut loud);
        assert!((loud[0] - 0.7).abs() < 1e-6);
        let mut still = vec![0.0; 10];
        bring_up(&mut still);
        assert_eq!(still, vec![0.0; 10]);
    }

    #[test]
    fn the_text_goes_into_the_box_as_one_tidy_line() {
        assert_eq!(tidy(" Open  the ticket\n and close it. "), "Open the ticket and close it.");
        assert_eq!(tidy(" [BLANK_AUDIO] "), "");
        assert_eq!(tidy(""), "");
        // words whisper says over and over are kept once
        assert_eq!(
            tidy("And so, my fellow Americans, And so, my fellow Americans, And so, my fellow Americans, and so, my fellow Americans,"),
            "And so, my fellow Americans,"
        );
        assert_eq!(tidy("Open the the the the the ticket"), "Open the ticket");
        assert_eq!(tidy("thank you. Thank you. Thank you."), "thank you.");
        // what people do say twice stays
        assert_eq!(tidy("No, no, that is not it."), "No, no, that is not it.");
        assert_eq!(tidy("ask not what your country can do for you, ask what you can do for your country."), "ask not what your country can do for you, ask what you can do for your country.");
    }

    /// Talk and silence, one after the other: (seconds, loud or not).
    fn talk(parts: &[(f64, bool)]) -> Vec<f32> {
        parts.iter().flat_map(|(seconds, loud)| tone(300.0, 16_000, *seconds, if *loud { 0.2 } else { 0.0 })).collect()
    }

    #[test]
    fn a_part_is_written_down_for_good_after_a_pause() {
        // silence, two seconds of talk, a pause of a second, talk again: cut in the middle of the pause
        let sound = talk(&[(1.0, false), (2.0, true), (1.0, false), (2.0, true)]);
        assert_eq!(part_end(&sound), Some(175 * PIECE));
        // the user stopped talking for now: cut a little after the last word
        assert_eq!(part_end(&talk(&[(2.0, true), (0.7, false)])), Some(115 * PIECE));
        // a short breath in the middle of talk is no pause
        assert_eq!(part_end(&talk(&[(2.0, true), (0.3, false), (2.0, true)])), None);
        // a short remark waits for what follows, unless the user is quiet for long after it
        assert_eq!(part_end(&talk(&[(0.5, true), (0.7, false)])), None);
        assert_eq!(part_end(&talk(&[(0.5, true), (2.0, false)])), Some(40 * PIECE));
        // nothing said, nothing to cut
        assert_eq!(part_end(&talk(&[(3.0, false)])), None);
        assert_eq!(part_end(&[]), None);
    }

    #[test]
    fn who_talks_on_without_a_pause_is_cut_where_it_is_quietest() {
        let mut sound = talk(&[(25.0, true)]);
        // a softer moment, though no pause, at 16 seconds
        for sample in &mut sound[800 * PIECE..805 * PIECE] {
            *sample *= 0.25;
        }
        assert_eq!(part_end(&sound), Some(802 * PIECE));
        // under 24 seconds it all waits for a pause
        assert_eq!(part_end(&sound[..23 * 16_000]), None);
    }

    #[test]
    fn the_parts_run_on_from_each_other() {
        let mut text = String::new();
        join(&mut text, "");
        assert_eq!(text, "");
        join(&mut text, "Open the ticket.");
        join(&mut text, "");
        join(&mut text, "And close it.");
        assert_eq!(text, "Open the ticket. And close it.");
        // whisper gets the end of what was said, from a whole word on
        assert_eq!(prompt_of(&text), text);
        let long = "word ".repeat(100);
        let prompt = prompt_of(long.trim());
        assert!(prompt.chars().count() <= PROMPT_CHARS && prompt.starts_with("word") && prompt.ends_with("word"), "{prompt}");
        assert_eq!(prompt_of(""), "");
    }

    #[test]
    fn without_the_speech_model_the_writer_along_writes_nothing() {
        let heard = Arc::new(Heard {
            samples: Mutex::new(talk(&[(2.0, true)])),
            frames: AtomicUsize::new(32_000),
            loud: AtomicU32::new(0),
            full: AtomicBool::new(false),
            broken: Mutex::new(None),
        });
        let live = Live::start(heard, 16_000, PathBuf::from("no such file"), "en".into());
        let along = live.end().expect("the writer did not come back");
        assert!(along.model.is_none() && along.text.is_empty() && along.done == 0 && along.parts == 0);
    }

    #[test]
    fn the_meter_runs_from_quiet_to_loud() {
        assert_eq!(meter(0.0), 0.0);
        assert_eq!(meter(f32::NAN), 0.0);
        assert_eq!(meter(0.0005), 0.0);
        assert_eq!(meter(1.0), 1.0);
        let (soft, firm) = (meter(0.01), meter(0.1));
        assert!(soft > 0.3 && soft < 0.5, "{soft}");
        assert!(firm > soft && firm < 1.0, "{firm}");
    }

    #[test]
    fn a_language_is_a_short_code_or_left_to_whisper() {
        assert_eq!(language(Some("nl")), "nl");
        assert_eq!(language(Some(" EN ")), "en");
        assert_eq!(language(Some("haw")), "haw");
        assert_eq!(language(Some("auto")), "auto");
        assert_eq!(language(None), "auto");
        assert_eq!(language(Some("")), "auto");
        assert_eq!(language(Some("nl-NL")), "auto");
        assert_eq!(language(Some("n1")), "auto");
        assert_eq!(language(Some("../x")), "auto");
    }

    fn sink(channels: usize, most: usize) -> Sink {
        let heard = Arc::new(Heard {
            samples: Mutex::new(Vec::with_capacity(most)),
            frames: AtomicUsize::new(0),
            loud: AtomicU32::new(0),
            full: AtomicBool::new(false),
            broken: Mutex::new(None),
        });
        Sink { heard, channels, most }
    }

    #[test]
    fn every_channel_of_the_microphone_becomes_one() {
        let two = sink(2, 100);
        two.take(&[0.2f32, 0.4, -1.0, 1.0, 0.5, 0.5]);
        assert_eq!(*held(&two.heard.samples), vec![0.3, 0.0, 0.5]);
        assert_eq!(two.heard.frames.load(Ordering::Relaxed), 3);
        // whole numbers, as some microphones give them, come out between -1 and 1
        let whole = sink(1, 100);
        whole.take(&[16_384i16, -16_384, 0]);
        assert_eq!(*held(&whole.heard.samples), vec![0.5, -0.5, 0.0]);
        let loud = f32::from_bits(whole.heard.loud.load(Ordering::Relaxed));
        assert!((loud - (0.5f32 / 1.5f32.sqrt())).abs() < 1e-4, "{loud}");
    }

    #[test]
    fn a_recording_stops_growing_at_its_longest() {
        let short = sink(1, 4);
        short.take(&[0.1f32, 0.2, 0.3]);
        assert!(!short.heard.full.load(Ordering::Relaxed));
        short.take(&[0.4f32, 0.5, 0.6]);
        assert_eq!(*held(&short.heard.samples), vec![0.1, 0.2, 0.3, 0.4]);
        assert!(short.heard.full.load(Ordering::Relaxed));
        // what came in is still counted, for the clock in the window
        assert_eq!(short.heard.frames.load(Ordering::Relaxed), 6);
    }

    /// Only read from macOS: no microphone is opened and nobody is asked.
    #[cfg(target_os = "macos")]
    #[test]
    fn macos_says_whether_the_microphone_may_be_used() {
        let now = permission::microphone();
        println!("the microphone: {now:?}");
        assert_eq!(permission::microphone(), now);
        assert_eq!(nothing_heard(false), if now == permission::Microphone::Allowed { NOTHING_HEARD } else { NOT_ALLOWED });
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn whisper_works_on_the_fast_cores_of_a_mac() {
        let threads = threads();
        println!("whisper works with {threads} threads");
        assert!((1..=8).contains(&threads));
    }

    #[test]
    fn sound_is_overwritten_when_it_is_let_go() {
        let mut sound = vec![0.25f32; 64];
        wipe(&mut sound);
        assert!(sound.iter().all(|v| *v == 0.0));
    }

    #[test]
    fn nothing_is_stopped_where_nothing_runs() {
        let voice = Voice::new();
        assert!(!voice.cancel("a test"));
        assert!(!voice.close("a test"));
        assert_eq!(voice.level(), None);
        assert_eq!(voice.stop(), Err("ClaudeDo was not listening.".to_string()));
        // without the speech model the microphone is never opened
        assert_eq!(voice.start(None, "auto"), Err(NO_MODEL.to_string()));
        assert_eq!(voice.level(), None);
    }

    /// The stages a recording goes through, set by hand: no microphone is
    /// opened here.
    #[test]
    fn a_window_put_away_closes_the_microphone_and_leaves_the_writing() {
        let voice = Voice::new();
        let model = || Some(PathBuf::from("no such file"));
        // the microphone is being opened: nothing second starts, and closing it is something stopped
        *held(&voice.stage) = Stage::Opening(1);
        assert_eq!(voice.start(model(), "auto"), Err("ClaudeDo is listening already.".to_string()));
        assert_eq!(voice.level(), None);
        assert!(voice.close("a test"));
        assert!(matches!(*held(&voice.stage), Stage::Idle));
        // what is being written down goes on when the microphone is closed
        let halt = Arc::new(AtomicBool::new(false));
        *held(&voice.stage) = Stage::Writing(halt.clone());
        assert!(!voice.close("a test"));
        assert!(!halt.load(Ordering::Relaxed));
        assert_eq!(voice.start(model(), "auto"), Err("ClaudeDo is still writing down what you said.".to_string()));
        assert_eq!(voice.stop(), Err("ClaudeDo was not listening.".to_string()));
        assert!(matches!(*held(&voice.stage), Stage::Writing(_)));
        // and it stops when the user stops it
        assert!(voice.cancel("a test"));
        assert!(halt.load(Ordering::Relaxed));
        assert!(matches!(*held(&voice.stage), Stage::Writing(_)));
    }

    #[test]
    fn only_the_whole_speech_model_is_the_speech_model() {
        // a folder without one, and a file of another size under its name
        let dir = std::env::temp_dir().join(format!("claudedo-voice-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(model(&[dir.clone()]), None);
        std::fs::create_dir_all(dir.join("voice")).unwrap();
        std::fs::write(dir.join("voice").join(MODEL), b"not a model").unwrap();
        assert_eq!(model(&[dir.clone()]), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A wav file of whole numbers of 16 bits: its samples, its rate and its
    /// channels.
    fn wav(bytes: &[u8]) -> (Vec<f32>, u32, u16) {
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        let (mut at, mut rate, mut channels, mut samples) = (12, 0, 0, Vec::new());
        while at + 8 <= bytes.len() {
            let size = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().unwrap()) as usize;
            let body = &bytes[at + 8..(at + 8 + size).min(bytes.len())];
            match &bytes[at..at + 4] {
                b"fmt " => {
                    assert_eq!(u16::from_le_bytes([body[0], body[1]]), 1, "not plain numbers");
                    channels = u16::from_le_bytes([body[2], body[3]]);
                    rate = u32::from_le_bytes(body[4..8].try_into().unwrap());
                    assert_eq!(u16::from_le_bytes([body[14], body[15]]), 16, "not 16 bits");
                }
                b"data" => samples = body.chunks_exact(2).map(|two| f32::from(i16::from_le_bytes([two[0], two[1]])) / 32_768.0).collect(),
                _ => {}
            }
            at += 8 + size + size % 2;
        }
        (samples, rate, channels)
    }

    /// The whole road with the real speech model and a real voice, without a
    /// microphone: the recording that comes with whisper.cpp, eleven seconds
    /// of a speech by John F. Kennedy. Run by hand, it takes the model of
    /// half a gigabyte:
    ///   cargo test --offline voice::tests::a_real_voice -- --ignored --nocapture
    #[test]
    #[ignore = "reads the speech model of half a gigabyte and works for several seconds"]
    fn a_real_voice_is_written_down() {
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let file = model(&[here.to_path_buf()]).expect("voice/ggml-small.bin is not there, or not whole");
        let (speech, rate, channels) = wav(&std::fs::read(here.join("vendor/whisper.cpp/samples/jfk.wav")).unwrap());
        assert_eq!((rate, channels), (16_000, 1));
        let begun = Instant::now();
        let model = Model::open(&file).expect("the speech model could not be read");
        println!("the model was read in {:.2} s", begun.elapsed().as_secs_f32());
        let go_on = AtomicBool::new(false);
        let said = "ask not what your country can do for you";
        for (language, threads) in [("en", 4), ("auto", 4), ("en", 8), ("en", 2)] {
            let begun = Instant::now();
            let written = model.write(&speech, language, threads, &go_on, "", Care::Full).ok().expect("whisper did not write it down");
            println!("{language}, {threads} threads: {:.2} s, language {}: {}", begun.elapsed().as_secs_f32(), written.language, tidy(&written.text));
            assert!(tidy(&written.text).to_lowercase().contains(said));
            assert_eq!(written.language, "en");
        }
        // The road a recording takes: from the rate of a microphone down to
        // 16000, the silence cut off, brought up, and then written down.
        for from in [48_000, 44_100] {
            let recorded = resample(&speech, 16_000, from);
            let mut ready = resample(&recorded, from, RATE);
            level_out(&mut ready);
            let part = spoken(&ready).expect("the voice was taken for silence");
            let mut kept = ready[part].to_vec();
            bring_up(&mut kept);
            let begun = Instant::now();
            let written = model.write(&kept, "en", threads(), &go_on, "", Care::Full).ok().expect("whisper did not write it down");
            println!("by way of {from} Hz, {:.1} s kept: {:.2} s: {}", kept.len() as f32 / 16_000.0, begun.elapsed().as_secs_f32(), tidy(&written.text));
            assert!(tidy(&written.text).to_lowercase().contains(said));
        }
        // a short remark, as a task often is: the first three seconds
        let begun = Instant::now();
        let written = model.write(&speech[..48_000], "en", threads(), &go_on, "", Care::Full).ok().expect("whisper did not write it down");
        println!("three seconds: {:.2} s: {}", begun.elapsed().as_secs_f32(), tidy(&written.text));
        // silence is nothing said, and a stop that was asked for is obeyed
        let nothing = model.write(&vec![0.0; LEAST], "en", threads(), &go_on, "", Care::Full).ok().map(|written| tidy(&written.text));
        println!("silence gives: {nothing:?}");
        let halt = AtomicBool::new(true);
        assert!(matches!(model.write(&speech, "en", threads(), &halt, "", Care::Full), Err(Failed::Stopped)));
        drop(model);

        // Writing along (0.4.9): the speech comes in as from a microphone, a
        // tenth of a second at a time and at the pace it was spoken, with two
        // seconds of silence before it and one after.
        let mut stream = vec![0.0f32; 32_000];
        stream.extend_from_slice(&speech);
        stream.extend(std::iter::repeat_n(0.0f32, 16_000));
        let heard = Arc::new(Heard {
            samples: Mutex::new(Vec::with_capacity(stream.len())),
            frames: AtomicUsize::new(0),
            loud: AtomicU32::new(0),
            full: AtomicBool::new(false),
            broken: Mutex::new(None),
        });
        let live = Live::start(heard.clone(), 16_000, file.clone(), "en".into());
        let begun = Instant::now();
        let mut last = (String::new(), String::new());
        for piece in stream.chunks(1_600) {
            held(&heard.samples).extend_from_slice(piece);
            thread::sleep(Duration::from_millis(100));
            let now = held(&live.shown);
            if (now.text.as_str(), now.draft.as_str()) != (last.0.as_str(), last.1.as_str()) {
                println!("{:5.1} s: [{}] {}", begun.elapsed().as_secs_f32(), now.text, now.draft);
                last = (now.text.clone(), now.draft.clone());
            }
        }
        // the user is done: what is left after the last pause is written down
        let stop = Instant::now();
        live.ending.store(true, Ordering::Relaxed);
        let along = live.end().expect("the writer did not come back");
        let model = along.model.expect("the writer had no model");
        let mut text = along.text;
        let rest = &stream[along.done..];
        if let Some(part) = spoken(rest) {
            let said = prepared(&rest[part]);
            let written = model.write(&said.0, "en", threads(), &go_on, &prompt_of(&text), care_for(said.0.len())).ok().expect("whisper did not write the rest down");
            join(&mut text, &tidy(&written.text));
        }
        println!(
            "written along: {} parts, {} drafts, {:.1} s left after the stop, written down {:.2} s after it: {text}",
            along.parts,
            along.drafts,
            rest.len() as f32 / 16_000.0,
            stop.elapsed().as_secs_f32()
        );
        assert!(along.drafts > 0, "no draft was shown while the speech came in");
        assert!(text.to_lowercase().contains(said), "{text}");
    }
}
