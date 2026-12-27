//! Real-time tests on a loaded PC (#286): a priority for what stands in for devices, lines and other PCs, and a second and
//! third try for a test that fails while the PC has no time left.

use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

/// Runs until one passes, or fails on a PC with time left.
const RUNS: usize = 3;
/// The share of the PC's time that is idle when it has time left, in every second of a run.
const SPARE: f64 = 0.25;

/// Lets the calling thread run before every program's usual threads. Only for what stands in for something outside the client,
/// not for the code under test. Not `civbb_audio::device::prioritise`: on a PC without idle time Windows takes the class of
/// audio callbacks away again, for seconds, from a process that uses it for more than a little.
pub fn stand_in() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
        };
        // SAFETY: the pseudo handle of the calling thread is always valid.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) };
    }
}

/// How long the PC's processors were idle since it started, and how long there were any, in the same unit.
#[cfg(windows)]
fn idle() -> [u64; 2] {
    use windows_sys::Win32::Foundation::FILETIME;
    let [mut idle, mut kernel, mut user] = [FILETIME::default(); 3];
    // SAFETY: the three outlive the call.
    unsafe { windows_sys::Win32::System::Threading::GetSystemTimes(&mut idle, &mut kernel, &mut user) };
    let [idle, kernel, user] =
        [idle, kernel, user].map(|t| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime));
    // The kernel's time contains the idle time.
    [idle, kernel + user]
}

#[cfg(not(windows))]
fn idle() -> [u64; 2] {
    let stat = std::fs::read_to_string("/proc/stat").expect("the processors' times");
    let all = stat
        .lines()
        .next()
        .expect("a line for all processors")
        .split_whitespace();
    let times: Vec<u64> = all.skip(1).map(|t| t.parse().expect("a number")).collect();
    [times[3], times.iter().sum()]
}

/// Runs `run`, which returns `Err` with what it saw if it fails. A failure counts at once if the PC had time left. If not, it
/// may be the PC's: `run` is repeated, but it never passes for that, and the last one counts whatever the PC was like.
pub fn unless_overloaded(run: impl Fn() -> Result<(), String>) {
    for n in 1.. {
        let (running, ended) = channel::<()>();
        let watch = std::thread::spawn(move || {
            stand_in();
            let (mut last, mut least) = (idle(), 1.0f64);
            while ended.recv_timeout(Duration::from_secs(1)) == Err(RecvTimeoutError::Timeout) {
                let now = idle();
                least = least.min((now[0] - last[0]) as f64 / (now[1] - last[1]) as f64);
                last = now;
            }
            least
        });
        let Err(why) = run() else { return };
        drop(running);
        let spare = watch.join().expect("the watch");
        let run = format!(
            "run {n} of {RUNS}, {:.0} % of the PC idle in its busiest second: {why}",
            spare * 100.0
        );
        assert!(n < RUNS && spare < SPARE, "{run}");
        eprintln!("the PC is overloaded, again: {run}");
    }
}

/// [`unless_overloaded`] for a `test` that fails by panicking.
pub fn judged(test: impl Fn()) {
    unless_overloaded(|| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(&test)).map_err(|e| {
            let text = e.downcast_ref::<String>().cloned();
            text.or_else(|| e.downcast_ref::<&str>().map(ToString::to_string))
                .unwrap_or_default()
        })
    });
}
