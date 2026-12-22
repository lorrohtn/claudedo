//! The keys ClaudeDo asks Windows for: the shortcut that opens the window
//! from anywhere, the microphone key that starts and ends talking instead of
//! typing (End, since 0.4.9), and, only while Claude works, the Esc key that
//! stops it. While Claude works the microphone key is let go: nobody talks
//! to ClaudeDo then, and the key is an ordinary key again for Claude and for
//! every program.
//!
//! All three are asked for with RegisterHotKey: Windows does the listening and
//! posts a message when the combination is pressed. ClaudeDo installs no
//! keyboard hook, reads no other key and holds none back.
//!
//! The shortcut is a combination with Ctrl, Alt or Win, or one of a few keys
//! on its own (Home, since 0.3.5, is what ClaudeDo comes with). A key that is
//! the shortcut on its own is ClaudeDo's for as long as ClaudeDo runs:
//! Windows passes it to no other program. That is what RegisterHotKey does
//! with any combination; with a single key it is felt more.
//!
//! When Claude itself has to press the very key that is the shortcut, in the
//! program it works in, ClaudeDo lets go of the shortcut for that one press
//! and takes it back after (`lend_shortcut`, `return_shortcut`).
//!
//! A thread of its own registers the keys and waits for those messages; a
//! registered key belongs to the thread that asked for it.
//!
//! What ClaudeDo's own code asks of that thread ("take the Esc key", "give
//! it back", "let go of it while Claude presses Esc itself") waits in a row
//! inside this program (`Order`, `ORDERS`), and the one message that is
//! posted to the thread only says that something waits (since 0.5.1). Up to
//! 0.5.0 each question was a message of its own, and the thread did what
//! such a message said whoever had posted it: another program on this PC
//! could make ClaudeDo let go of the Esc key in the middle of a task, and
//! nothing noticed. Now a message from outside asks for nothing, a message
//! to quit that ClaudeDo did not ask for itself is not obeyed, and before
//! every step of a task the thread is asked whether the Esc key is still the
//! stop (`stop_holds`): no answer or a no ends the task. What this does not
//! see: a program that takes the key away from every program on this PC, with
//! a keyboard hook of its own.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::Mutex;
use std::time::Duration;

use tauri::AppHandle;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, KillTimer, PeekMessageW, PostThreadMessageW, SetTimer, MSG, PM_NOREMOVE, WM_APP, WM_HOTKEY, WM_TIMER, WM_USER,
};

use crate::log;

const ID_TOGGLE: i32 = 1;
const ID_STOP: i32 = 2;
const ID_STOP_SHIFT: i32 = 3;
const ID_MIC: i32 = 4;
const VK_ESCAPE: u32 = 0x1B;

/// "Something waits in ORDERS." The one message ClaudeDo's own code posts to
/// the shortcut thread. It carries nothing: what is asked waits inside this
/// program, where no other program can put anything.
const WM_LOOK: u32 = WM_APP + 7;

/// What ClaudeDo's own code asks of the shortcut thread.
enum Order {
    /// Somebody picked another shortcut.
    Rebind(Combo, SyncSender<bool>),
    /// A run starts, or the user tests the key: take the Esc key.
    Arm(SyncSender<bool>),
    /// The run is over: give the Esc key back.
    Disarm,
    /// Claude presses Esc itself: let go of the key, for this long at the most.
    Pause(Duration, SyncSender<bool>),
    /// Claude's own key press is done: take the Esc key back now.
    Resume,
    /// Claude presses the shortcut's own key: let go of the shortcut, for
    /// `LENT_AT_MOST` at the most.
    Lend(SyncSender<bool>),
    /// That press is done, or the run is over: take the shortcut back.
    Return,
    /// Somebody picked another microphone key, or none.
    MicRebind(Option<Combo>, SyncSender<bool>),
    /// A run starts: let go of the microphone key.
    MicOff,
    /// The run is over: take the microphone key back.
    MicOn,
    /// "Is the Esc key the stop right now?"
    Holds(SyncSender<bool>),
    /// ClaudeDo quits: give the keys back.
    Quit,
}

/// What waits for the shortcut thread, the oldest first.
static ORDERS: Mutex<VecDeque<Order>> = Mutex::new(VecDeque::new());

/// The next thing ClaudeDo's own code asked for, when there is one. The row
/// is not held while that is done.
fn next_order() -> Option<Order> {
    ORDERS.lock().ok().and_then(|mut waiting| waiting.pop_front())
}

/// What the settings say when a combination cannot be the shortcut.
pub const NOT_A_HOTKEY: &str = "That cannot be the hotkey: use Ctrl, Alt or Win together with a key, or one of Home, End, Insert, Page Up and Page Down on its own.";
/// The same for the microphone key.
pub const NOT_A_MIC_KEY: &str = "That cannot be the microphone key: use Ctrl, Alt or Win together with a key, or one of Home, End, Insert, Page Up and Page Down on its own.";
/// The two keys cannot be the same.
pub const SAME_KEYS: &str = "The microphone key and the hotkey cannot be the same keys.";

/// How long the shortcut stays let go for one press of Claude's, at the most.
const LENT_AT_MOST: Duration = Duration::from_secs(30);
/// How long the Esc key stays let go for Claude's own press of it, at the
/// most, whatever is asked for.
const PAUSED_AT_MOST: Duration = Duration::from_secs(5);

/// A combination of keys: the modifiers and the key itself, as Windows counts them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Combo {
    pub mods: u32,
    pub vk: u32,
}

/// The keys that can be the shortcut all by themselves: Page Up, Page Down,
/// End, Home and Insert. A program can do without these more easily than
/// without a letter, an arrow or Delete. Whoever picks one gives that key to
/// ClaudeDo: for as long as ClaudeDo runs, Windows passes it to no other
/// program.
const ALONE: [u32; 5] = [0x21, 0x22, 0x23, 0x24, 0x2D];

/// Read a key combination as text: the keys to hold and the one key to press.
/// It takes the names the settings write ("Ctrl+Delete", "win+f12", "Home")
/// and the ones Claude writes for press_keys ("ctrl+del", "pgup"). None:
/// this is not such a combination.
fn read(text: &str) -> Option<Combo> {
    let mut mods = 0u32;
    let mut vk = 0u32;
    for part in text.split('+').map(|p| p.trim().to_ascii_lowercase()) {
        let key = match part.as_str() {
            "alt" => {
                mods |= MOD_ALT.0;
                continue;
            }
            "ctrl" | "control" => {
                mods |= MOD_CONTROL.0;
                continue;
            }
            "shift" => {
                mods |= MOD_SHIFT.0;
                continue;
            }
            "win" => {
                mods |= MOD_WIN.0;
                continue;
            }
            "backspace" => 0x08,
            "space" | "spacebar" => 0x20,
            "pageup" | "pgup" => 0x21,
            "pagedown" | "pgdn" => 0x22,
            "end" => 0x23,
            "home" => 0x24,
            "left" => 0x25,
            "up" => 0x26,
            "right" => 0x27,
            "down" => 0x28,
            "insert" | "ins" => 0x2D,
            "delete" | "del" => 0x2E,
            k if k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() => u32::from(k.as_bytes()[0].to_ascii_uppercase()),
            k if k.len() >= 2 && k.starts_with('f') => {
                let n: u32 = k[1..].parse().ok()?;
                if !(1..=12).contains(&n) {
                    return None;
                }
                0x6F + n
            }
            _ => return None,
        };
        if vk != 0 {
            return None;
        }
        vk = key;
    }
    (vk != 0).then_some(Combo { mods, vk })
}

/// Read a shortcut as it stands in the settings: "Home", "Ctrl+Delete",
/// "ctrl+alt+k", "win+f12". It needs Ctrl, Alt or Win, or it is one of the
/// few keys of `ALONE` with nothing held. Any other key on its own, and any
/// key with Shift only, is refused: registering that would take a key every
/// program needs away from all of them.
pub fn parse(text: &str) -> Option<Combo> {
    let combo = read(text)?;
    let held = combo.mods & (MOD_ALT.0 | MOD_CONTROL.0 | MOD_WIN.0) != 0;
    (held || (combo.mods == 0 && ALONE.contains(&combo.vk))).then_some(combo)
}

/// A combination as one number, to keep and to compare. Never 0.
fn packed(combo: Combo) -> u32 {
    (combo.mods << 16) | combo.vk
}

/// Is this key combination, as Claude writes one for press_keys, the one that
/// is packed in `held`?
fn same(keys: &str, held: u32) -> bool {
    held != 0 && read(keys).is_some_and(|combo| packed(combo) == held)
}

static THREAD: AtomicU32 = AtomicU32::new(0);
static REGISTERED: AtomicBool = AtomicBool::new(false);
/// The shortcut Windows has given out to ClaudeDo, packed. 0: none.
static HELD: AtomicU32 = AtomicU32::new(0);
/// Windows has given the microphone key out to ClaudeDo, or will when a run is over.
static MIC_REGISTERED: AtomicBool = AtomicBool::new(false);

/// Who the Esc key is listened for: nobody, a run, or the user's own test.
const FREE: u8 = 0;
const FOR_RUN: u8 = 1;
const FOR_TEST: u8 = 2;
static ESC_OWNER: AtomicU8 = AtomicU8::new(FREE);
/// Set while the user tests the Esc key: the next Esc is reported here and stops nothing.
static TEST: Mutex<Option<SyncSender<()>>> = Mutex::new(None);

/// Did Windows give the shortcut to ClaudeDo? "No" means another program has it.
pub fn registered() -> bool {
    REGISTERED.load(Ordering::SeqCst)
}

/// Did Windows give the microphone key to ClaudeDo? Also yes when there is
/// none, or while a run has let go of it.
pub fn mic_registered() -> bool {
    MIC_REGISTERED.load(Ordering::SeqCst)
}

/// The microphone key as the shortcut thread holds it.
#[derive(Default)]
struct MicKey {
    /// The key the user picked. None: no microphone key, or Windows would not give it out.
    combo: Option<Combo>,
    /// A run is on: the key is let go until it is over.
    lent: bool,
    /// Windows has given it out right now.
    held: bool,
}

impl MicKey {
    /// Ask Windows for the key, when there is one and no run has it let go.
    unsafe fn claim(&mut self) -> bool {
        if let Some(combo) = self.combo {
            if !self.held && !self.lent {
                self.held = RegisterHotKey(None, ID_MIC, HOT_KEY_MODIFIERS(combo.mods | MOD_NOREPEAT.0), combo.vk).is_ok();
                return self.held;
            }
        }
        true
    }

    unsafe fn release(&mut self) {
        if self.held {
            let _ = UnregisterHotKey(None, ID_MIC);
            self.held = false;
        }
    }
}

/// Runs on the thread of `start`, like everything that touches a registered key.
unsafe fn register(combo: Combo) -> bool {
    // "no repeat": holding the keys down does not open and close the window over and over
    let ok = RegisterHotKey(None, ID_TOGGLE, HOT_KEY_MODIFIERS(combo.mods | MOD_NOREPEAT.0), combo.vk).is_ok();
    REGISTERED.store(ok, Ordering::SeqCst);
    HELD.store(if ok { packed(combo) } else { 0 }, Ordering::SeqCst);
    ok
}

/// The shortcut while Claude presses its key itself.
#[derive(Default)]
struct Lent {
    /// ClaudeDo has let go of the shortcut and has to take it back.
    on: bool,
    /// The clock that takes it back when nobody says the press is done. 0: no clock runs.
    clock: usize,
}

/// Claude's own press is done, or its time is up: the shortcut is ClaudeDo's
/// again. When Windows has given it to another program in the meantime, the
/// tray icon is what is left to open the window with.
unsafe fn shortcut_back(lent: &mut Lent, have: &mut Option<Combo>) {
    if lent.clock != 0 {
        let _ = KillTimer(None, lent.clock);
        lent.clock = 0;
    }
    if !lent.on {
        return;
    }
    lent.on = false;
    if let Some(combo) = *have {
        if !register(combo) {
            *have = None;
            log::line("hotkeys: the shortcut could not be taken back, another program has it now. the tray icon still opens the window");
        }
    }
}

/// The Esc key as the shortcut thread holds it.
#[derive(Default)]
struct StopKey {
    /// Esc should be ClaudeDo's right now: a run or a test is on.
    wanted: bool,
    /// Windows has given it out.
    held: bool,
    /// The clock that takes Esc back after Claude pressed it itself. 0: no clock runs.
    timer: usize,
}

impl StopKey {
    /// Ask Windows for Esc. Esc with Shift comes along when it is free: Claude
    /// may be holding Shift for a capital letter at the moment the user hits Esc.
    unsafe fn claim(&mut self) -> bool {
        if !self.held {
            self.held = RegisterHotKey(None, ID_STOP, MOD_NOREPEAT, VK_ESCAPE).is_ok();
            if self.held {
                let _ = RegisterHotKey(None, ID_STOP_SHIFT, MOD_SHIFT | MOD_NOREPEAT, VK_ESCAPE);
            }
        }
        self.held
    }

    unsafe fn release(&mut self) {
        if self.held {
            let _ = UnregisterHotKey(None, ID_STOP);
            let _ = UnregisterHotKey(None, ID_STOP_SHIFT);
            self.held = false;
        }
    }

    unsafe fn stop_clock(&mut self) {
        if self.timer != 0 {
            let _ = KillTimer(None, self.timer);
            self.timer = 0;
        }
    }

    /// Claude's own Esc is over: Esc is the stop again. A run whose stop cannot
    /// be heard does not go on.
    unsafe fn take_back(&mut self, app: &AppHandle) {
        self.stop_clock();
        if self.wanted && !self.claim() {
            self.wanted = false;
            log::line("hotkeys: the esc key could not be taken back");
            crate::stop(app, Some("ClaudeDo could not take the Esc key back, so it stopped Claude."));
        }
    }
}

/// Register the shortcut and the microphone key, and wait for Windows to say
/// a key was pressed, until ClaudeDo quits.
pub fn start(app: AppHandle, first: Option<Combo>, first_mic: Option<Combo>) {
    std::thread::spawn(move || unsafe {
        let mut msg = MSG::default();
        // asking for a message makes Windows give this thread a queue to post to
        let _ = PeekMessageW(&mut msg, None, WM_USER, WM_USER, PM_NOREMOVE);
        THREAD.store(GetCurrentThreadId(), Ordering::SeqCst);
        let mut have: Option<Combo> = None;
        let mut esc = StopKey::default();
        let mut lent = Lent::default();
        let mut mic = MicKey::default();
        if let Some(combo) = first {
            if register(combo) {
                have = Some(combo);
                log::line("hotkeys: the shortcut is registered");
            } else {
                log::line("hotkeys: windows did not give out the shortcut, another program has it. the tray icon still opens the window");
            }
        }
        mic.combo = first_mic;
        if mic.claim() {
            MIC_REGISTERED.store(true, Ordering::SeqCst);
            if mic.combo.is_some() {
                log::line("hotkeys: the microphone key is registered");
            }
        } else {
            mic.combo = None;
            MIC_REGISTERED.store(false, Ordering::SeqCst);
            log::line("hotkeys: windows did not give out the microphone key, another program has it. the microphone button still works");
        }
        // ClaudeDo itself asked this thread to end
        let mut quit = false;
        let mut strays = 0u32;
        let mut errors = 0u32;
        'listen: loop {
            let got = GetMessageW(&mut msg, None, 0, 0).0;
            if got == 0 {
                // A message to quit. ClaudeDo's own way to end this thread is
                // an order, so this one came from outside: the keys stay.
                strays += 1;
                if strays == 1 {
                    log::line("hotkeys: a message to quit reached the shortcut thread from outside claudedo, it was not obeyed");
                }
                continue;
            }
            if got < 0 {
                // something is wrong with the queue: a few tries, then this thread ends
                errors += 1;
                if errors > 40 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
            errors = 0;
            match msg.message {
                // Windows only says a key was pressed while that key is
                // ClaudeDo's: the same message at another moment is not from Windows
                WM_HOTKEY if msg.wParam.0 == ID_TOGGLE as usize => {
                    if have.is_some() && !lent.on {
                        let handle = app.clone();
                        let _ = app.run_on_main_thread(move || crate::toggle(&handle));
                    }
                }
                WM_HOTKEY if msg.wParam.0 == ID_MIC as usize => {
                    if mic.held {
                        let handle = app.clone();
                        let _ = app.run_on_main_thread(move || crate::mic_key(&handle));
                    }
                }
                WM_HOTKEY if msg.wParam.0 == ID_STOP as usize || msg.wParam.0 == ID_STOP_SHIFT as usize => {
                    let testing = TEST.lock().ok().and_then(|mut slot| slot.take());
                    if let Some(heard) = testing {
                        let _ = heard.send(());
                    } else if ESC_OWNER.load(Ordering::SeqCst) == FOR_RUN {
                        // The stop. It runs right here, on this thread: nothing
                        // stands between the key and the end of the run.
                        esc.wanted = false;
                        esc.stop_clock();
                        esc.release();
                        crate::stop(&app, None);
                    }
                }
                WM_TIMER if esc.timer != 0 && msg.wParam.0 == esc.timer => esc.take_back(&app),
                WM_TIMER if lent.clock != 0 && msg.wParam.0 == lent.clock => shortcut_back(&mut lent, &mut have),
                // Something waits, or so the message says: whatever ClaudeDo's
                // own code asked for is done, in the order it was asked. A
                // message from outside finds nothing here that it put there.
                WM_LOOK => {
                    while let Some(order) = next_order() {
                        match order {
                            Order::MicOff => {
                                mic.release();
                                mic.lent = true;
                            }
                            Order::MicOn => {
                                mic.lent = false;
                                if !mic.claim() {
                                    mic.combo = None;
                                    MIC_REGISTERED.store(false, Ordering::SeqCst);
                                    log::line("hotkeys: the microphone key could not be taken back, another program has it now. the microphone button still works");
                                }
                            }
                            Order::MicRebind(combo, reply) => {
                                let before = mic.combo;
                                mic.release();
                                mic.combo = combo;
                                let ok = mic.claim();
                                if !ok {
                                    // the new one is taken: the old one goes back on
                                    mic.combo = before;
                                    if !mic.claim() {
                                        mic.combo = None;
                                    }
                                }
                                // the key the settings keep is ClaudeDo's, or there is none
                                MIC_REGISTERED.store(ok || before.is_none() || mic.combo.is_some(), Ordering::SeqCst);
                                let _ = reply.send(ok);
                            }
                            Order::Arm(reply) => {
                                esc.wanted = esc.claim();
                                let _ = reply.send(esc.wanted);
                            }
                            Order::Disarm => {
                                esc.wanted = false;
                                esc.stop_clock();
                                esc.release();
                            }
                            Order::Pause(at_most, reply) => {
                                if esc.wanted && esc.held {
                                    esc.stop_clock();
                                    esc.release();
                                    esc.timer = SetTimer(None, 0, at_most.min(PAUSED_AT_MOST).as_millis() as u32, None);
                                    if esc.timer == 0 {
                                        // no clock, no pause: Esc stays the stop
                                        esc.claim();
                                    }
                                }
                                let _ = reply.send(true);
                            }
                            Order::Resume => esc.take_back(&app),
                            Order::Lend(reply) => {
                                // Claude presses the shortcut's own key: until that is
                                // done the key goes to the program Claude works in
                                if !lent.on && have.is_some() {
                                    let _ = UnregisterHotKey(None, ID_TOGGLE);
                                    lent.on = true;
                                    lent.clock = SetTimer(None, 0, LENT_AT_MOST.as_millis() as u32, None);
                                }
                                let _ = reply.send(true);
                            }
                            Order::Return => shortcut_back(&mut lent, &mut have),
                            Order::Rebind(combo, reply) => {
                                // a shortcut that is let go for a moment is taken back first
                                shortcut_back(&mut lent, &mut have);
                                let before = have.take();
                                if before.is_some() {
                                    let _ = UnregisterHotKey(None, ID_TOGGLE);
                                }
                                let ok = register(combo);
                                if ok {
                                    have = Some(combo);
                                } else if let Some(old) = before {
                                    // the new one is taken: the old one goes back on
                                    if register(old) {
                                        have = Some(old);
                                    }
                                }
                                let _ = reply.send(ok);
                            }
                            // Esc is the stop while Windows has given it out, and
                            // for the moment it is let go for Claude's own press,
                            // with the clock running that takes it back
                            Order::Holds(reply) => {
                                let _ = reply.send(esc.wanted && (esc.held || esc.timer != 0));
                            }
                            Order::Quit => {
                                quit = true;
                                break 'listen;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        THREAD.store(0, Ordering::SeqCst);
        esc.stop_clock();
        esc.release();
        mic.release();
        if lent.clock != 0 {
            let _ = KillTimer(None, lent.clock);
        }
        if have.take().is_some() && !lent.on {
            let _ = UnregisterHotKey(None, ID_TOGGLE);
        }
        if !quit {
            // This thread ends without ClaudeDo having asked for it: nothing
            // listens for the Esc key any more, so a run does not go on.
            log::line("hotkeys: the shortcut thread ended by itself, the keys are given back");
            if ESC_OWNER.load(Ordering::SeqCst) == FOR_RUN {
                crate::stop(&app, Some("ClaudeDo could no longer listen for the Esc key, so it stopped Claude."));
            }
        }
    });
}

/// Tell the shortcut thread something. Never waits, so it is safe from that
/// thread itself. What is asked waits inside this program; the message only
/// says that something waits.
fn post(order: Order) -> bool {
    let thread = THREAD.load(Ordering::SeqCst);
    if thread == 0 {
        return false;
    }
    match ORDERS.lock() {
        Ok(mut waiting) => waiting.push_back(order),
        Err(_) => return false,
    }
    unsafe { PostThreadMessageW(thread, WM_LOOK, WPARAM(0), LPARAM(0)).is_ok() }
}

/// Ask the shortcut thread something and wait for its yes or no. Not for the
/// shortcut thread itself: it would wait for its own answer. No answer in
/// two seconds is a no.
fn ask(order: impl FnOnce(SyncSender<bool>) -> Order) -> bool {
    let (reply, result) = sync_channel(1);
    post(order(reply)) && result.recv_timeout(Duration::from_secs(2)).unwrap_or(false)
}

/// Is the Esc key the stop right now? The thread that holds the key says so
/// itself. Asked before every step of a run (engine.rs, `gate`, since
/// 0.5.1): a no, or no answer because that thread is gone or stuck, ends the
/// run. Not for the shortcut thread itself.
pub fn stop_holds() -> bool {
    ESC_OWNER.load(Ordering::SeqCst) == FOR_RUN && ask(Order::Holds)
}

/// A run starts: Esc becomes the stop. Says no when the key cannot be had, and
/// a run does not start without it.
pub fn arm_stop() -> Result<(), String> {
    if ESC_OWNER.compare_exchange(FREE, FOR_RUN, Ordering::SeqCst, Ordering::SeqCst).is_err() {
        return Err("The Esc key is being tested. Try again in a moment.".into());
    }
    if ask(Order::Arm) {
        // and the microphone key is an ordinary key until the run is over
        post(Order::MicOff);
        return Ok(());
    }
    post(Order::Disarm);
    ESC_OWNER.store(FREE, Ordering::SeqCst);
    Err("Another program holds the Esc key, so Claude could not be stopped. Claude does not start without its stop.".into())
}

/// The run is over: Esc is an ordinary key again, and the microphone key is
/// ClaudeDo's again. Never waits.
pub fn disarm_stop() {
    if ESC_OWNER.load(Ordering::SeqCst) == FOR_RUN {
        post(Order::Disarm);
        post(Order::MicOn);
        ESC_OWNER.store(FREE, Ordering::SeqCst);
    }
}

/// Claude is about to press Esc itself. That one must reach the program it is
/// meant for and must not count as the user's stop, so ClaudeDo lets go of the
/// key until `resume_stop`, and for `at_most` at the longest.
pub fn pause_stop(at_most: Duration) {
    if ESC_OWNER.load(Ordering::SeqCst) == FOR_RUN {
        ask(|reply| Order::Pause(at_most, reply));
    }
}

/// Claude's own key press is done. Never waits.
pub fn resume_stop() {
    if ESC_OWNER.load(Ordering::SeqCst) == FOR_RUN {
        post(Order::Resume);
    }
}

/// Is this key combination, as Claude writes one for press_keys, the very
/// shortcut ClaudeDo holds? Pressed as it is, Windows would hand it to
/// ClaudeDo and not to the program Claude works in.
pub fn is_shortcut(keys: &str) -> bool {
    same(keys, HELD.load(Ordering::SeqCst))
}

/// Claude is about to press the key that is ClaudeDo's shortcut. That press
/// must reach the program Claude works in, so ClaudeDo lets go of the
/// shortcut until `return_shortcut`, and for `LENT_AT_MOST` at the longest.
/// Waits until the key is let go. Not for the shortcut thread itself.
pub fn lend_shortcut() {
    ask(Order::Lend);
}

/// That press is done, or the run is over: the shortcut is ClaudeDo's again.
/// Does nothing when it was not let go. Never waits.
pub fn return_shortcut() {
    post(Order::Return);
}

/// Listen for Esc for a while without a run, so the user can find out whether
/// the key reaches ClaudeDo from the window they are in. A remote desktop that
/// keeps the keyboard to itself, for one, does not pass it on.
pub fn test_stop(wait: Duration) -> Result<bool, String> {
    if ESC_OWNER.compare_exchange(FREE, FOR_TEST, Ordering::SeqCst, Ordering::SeqCst).is_err() {
        return Err("Claude is working. Test the Esc key when it is done.".into());
    }
    let (heard, result) = sync_channel(1);
    if let Ok(mut slot) = TEST.lock() {
        *slot = Some(heard);
    }
    let outcome = if ask(Order::Arm) {
        Ok(result.recv_timeout(wait).is_ok())
    } else {
        Err("Another program holds the Esc key, so ClaudeDo cannot listen for it.".to_string())
    };
    if let Ok(mut slot) = TEST.lock() {
        *slot = None;
    }
    post(Order::Disarm);
    ESC_OWNER.store(FREE, Ordering::SeqCst);
    outcome
}

/// Swap the shortcut for another one. Says no when Windows will not give the
/// new one out; the old one then keeps working.
pub fn rebind(text: &str) -> Result<(), String> {
    let combo = parse(text).ok_or(NOT_A_HOTKEY)?;
    if THREAD.load(Ordering::SeqCst) == 0 {
        return Err("The hotkey is not being listened for. Restart ClaudeDo.".into());
    }
    let (reply, result) = sync_channel(1);
    if !post(Order::Rebind(combo, reply)) {
        return Err("The hotkey could not be changed. Restart ClaudeDo.".into());
    }
    match result.recv_timeout(Duration::from_secs(2)) {
        Ok(true) => Ok(()),
        Ok(false) => Err(format!("Another program already uses {}. The old hotkey still works.", text.trim())),
        Err(_) => Err("The hotkey could not be changed. Restart ClaudeDo.".into()),
    }
}

/// Swap the microphone key for another one, or for none (empty). Says no
/// when Windows will not give the new one out; the old one then keeps working.
pub fn rebind_mic(text: &str) -> Result<(), String> {
    let combo = if text.trim().is_empty() { None } else { Some(parse(text).ok_or(NOT_A_MIC_KEY)?) };
    if THREAD.load(Ordering::SeqCst) == 0 {
        return Err("The microphone key is not being listened for. Restart ClaudeDo.".into());
    }
    let (reply, result) = sync_channel(1);
    if !post(Order::MicRebind(combo, reply)) {
        return Err("The microphone key could not be changed. Restart ClaudeDo.".into());
    }
    match result.recv_timeout(Duration::from_secs(2)) {
        Ok(true) => Ok(()),
        Ok(false) => Err(format!("Another program already uses {}. The old microphone key still works.", text.trim())),
        Err(_) => Err("The microphone key could not be changed. Restart ClaudeDo.".into()),
    }
}

/// Are these two key combinations, as the settings write them, the same keys to Windows?
pub fn same_keys(a: &str, b: &str) -> bool {
    matches!((read(a), read(b)), (Some(x), Some(y)) if packed(x) == packed(y))
}

/// ClaudeDo quits: give the keys back.
pub fn stop() {
    post(Order::Quit);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_are_read() {
        assert_eq!(parse("Ctrl+Delete"), Some(Combo { mods: 2, vk: 0x2E }));
        assert_eq!(parse("ctrl + alt + k"), Some(Combo { mods: 3, vk: 0x4B }));
        assert_eq!(parse("alt+shift+space"), Some(Combo { mods: 5, vk: 0x20 }));
        assert_eq!(parse("win+f12"), Some(Combo { mods: 8, vk: 0x7B }));
        assert_eq!(parse("control+1"), Some(Combo { mods: 2, vk: 0x31 }));
        assert_eq!(parse("Ctrl+PageDown"), Some(Combo { mods: 2, vk: 0x22 }));
        assert_eq!(parse("Alt+Up"), Some(Combo { mods: 1, vk: 0x26 }));
    }

    #[test]
    fn a_few_keys_can_be_the_shortcut_on_their_own() {
        assert_eq!(parse("Home"), Some(Combo { mods: 0, vk: 0x24 }));
        assert_eq!(parse(" end "), Some(Combo { mods: 0, vk: 0x23 }));
        assert_eq!(parse("Insert"), Some(Combo { mods: 0, vk: 0x2D }));
        assert_eq!(parse("PageUp"), Some(Combo { mods: 0, vk: 0x21 }));
        assert_eq!(parse("PageDown"), Some(Combo { mods: 0, vk: 0x22 }));
        // and with Ctrl, Alt or Win like any other key
        assert_eq!(parse("Ctrl+Home"), Some(Combo { mods: 2, vk: 0x24 }));
    }

    #[test]
    fn shortcuts_that_would_take_a_plain_key_are_refused() {
        // keys every program needs, on their own
        for keys in ["delete", "a", "7", "f5", "space", "backspace", "up", "left"] {
            assert_eq!(parse(keys), None, "{keys}");
        }
        // Shift alone holds nothing back: Shift+Home selects to the start of a line everywhere
        for keys in ["shift+delete", "shift+home", "shift+a", "shift+f5"] {
            assert_eq!(parse(keys), None, "{keys}");
        }
    }

    #[test]
    fn claudes_own_press_of_the_shortcut_is_recognised() {
        let home = packed(Combo { mods: 0, vk: 0x24 });
        assert!(same("home", home) && same(" Home ", home));
        // another key, or the same key with something held, is another combination to Windows
        for keys in ["shift+home", "ctrl+home", "end", "pgup", "", "home+home"] {
            assert!(!same(keys, home), "{keys}");
        }
        let ctrl_delete = packed(Combo { mods: 2, vk: 0x2E });
        assert!(same("ctrl+delete", ctrl_delete) && same("Control + Del", ctrl_delete));
        for keys in ["delete", "ctrl+shift+delete", "alt+delete", "ctrl+d"] {
            assert!(!same(keys, ctrl_delete), "{keys}");
        }
        // what press_keys can press and a shortcut cannot be
        for keys in ["enter", "esc", "win", "tab", "ctrl+plus", "ctrl+/", "f13"] {
            assert!(!same(keys, home) && !same(keys, ctrl_delete), "{keys}");
        }
        // no shortcut held: nothing is it
        assert!(!same("home", 0));
        assert_ne!(home, 0);
    }

    #[test]
    fn the_refusal_names_the_keys_that_can_stand_alone() {
        for key in ["Home", "End", "Insert", "Page Up", "Page Down"] {
            assert!(NOT_A_HOTKEY.contains(key), "{key}");
        }
        assert!(NOT_A_HOTKEY.contains("Ctrl, Alt or Win"));
    }

    #[test]
    fn the_same_keys_are_known_however_they_are_written() {
        assert!(same_keys("End", " end "));
        assert!(same_keys("Ctrl+Delete", "control+del"));
        assert!(!same_keys("End", "Home"));
        assert!(!same_keys("End", "Ctrl+End"));
        assert!(!same_keys("", ""));
        assert!(!same_keys("End", ""));
        for key in ["Home", "End", "Insert", "Page Up", "Page Down"] {
            assert!(NOT_A_MIC_KEY.contains(key), "{key}");
        }
    }

    #[test]
    fn what_is_asked_of_the_shortcut_thread_waits_inside_this_program() {
        // no thread listens in a test: nothing is posted, nothing waits, and every question is a no
        assert_eq!(THREAD.load(Ordering::SeqCst), 0);
        assert!(!post(Order::Disarm) && !ask(Order::Arm) && !ask(Order::Holds));
        assert!(next_order().is_none());
        // without a run the Esc key is not the stop, whoever asks
        assert!(!stop_holds());
        // what waits is done in the order it was asked
        let (reply, _result) = sync_channel(1);
        if let Ok(mut waiting) = ORDERS.lock() {
            waiting.push_back(Order::Pause(Duration::from_secs(60), reply));
            waiting.push_back(Order::Resume);
            waiting.push_back(Order::Quit);
        }
        assert!(matches!(next_order(), Some(Order::Pause(at_most, _)) if at_most.min(PAUSED_AT_MOST) == PAUSED_AT_MOST));
        assert!(matches!(next_order(), Some(Order::Resume)));
        assert!(matches!(next_order(), Some(Order::Quit)));
        assert!(next_order().is_none());
        // the one message that is posted says nothing of what is asked
        assert_eq!(WM_LOOK, WM_APP + 7);
    }

    #[test]
    fn nonsense_is_refused() {
        assert_eq!(parse(""), None);
        assert_eq!(parse("ctrl"), None);
        assert_eq!(parse("ctrl+"), None);
        assert_eq!(parse("ctrl+delete+k"), None);
        assert_eq!(parse("alt+f13"), None);
        assert_eq!(parse("alt+f0"), None);
        assert_eq!(parse("alt+fx"), None);
        assert_eq!(parse("alt+escape"), None);
        assert_eq!(parse("alt+é"), None);
    }
}
