//! How late Windows wakes the threads that make voice (#303): one like the device's callback, which mixes 12 voices every 10 ms, and one
//! like the client's voice thread, which wakes every 5 ms and every 20 ms decodes 12 speakers and cleans and encodes the
//! microphone. Each in the audio class, as the client ships them, time-critical, and with a normal priority; first beside
//! nothing, then beside a process that keeps every core busy twice over. `cargo bench -p civbb-audio --bench late`, a minute.

use std::process::Command;
use std::time::{Duration, Instant};

use civbb_audio::device::prioritise;
use civbb_audio::mixer::{Mixer, Source, Spec, mixer};
use civbb_audio::opus::{Decoder, Encoder, FRAME};
use civbb_audio::process::{Parts, Processor};
use civbb_audio::spatial::Place;
use civbb_audio::{CHANNELS, RATE};
#[path = "../tests/made/mod.rs"]
mod made;

const VOICES: usize = 12;
/// What the callback mixes at once: 10 ms.
const BLOCK: usize = RATE as usize / 100;
/// Each measurement.
const LONG: Duration = Duration::from_secs(9);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Class {
    Audio,
    TimeCritical,
    Normal,
}

fn enter(class: Class) {
    match class {
        Class::Audio => prioritise(),
        #[cfg(windows)]
        Class::TimeCritical => {
            use windows_sys::Win32::System::Threading as t;
            // SAFETY: the pseudo handle of the calling thread is always valid.
            unsafe { t::SetThreadPriority(t::GetCurrentThread(), t::THREAD_PRIORITY_TIME_CRITICAL) };
        }
        _ => {}
    }
}

/// Runs `work` every `period` in `class` and gives each round's end after the time it was due, in milliseconds, sorted.
fn rounds(class: Class, period: Duration, mut work: impl FnMut(usize)) -> Vec<f64> {
    enter(class);
    let (start, mut late) = (Instant::now(), Vec::new());
    for n in 0.. {
        let due = start + period * n as u32;
        if due > start + LONG {
            break;
        }
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        work(n);
        late.push(due.elapsed().as_secs_f64() * 1e3);
    }
    late.sort_by(f64::total_cmp);
    late
}

fn callback(class: Class, mut mixer: Mixer, sources: Vec<Source>) -> Vec<f64> {
    let mut out = [0.0; BLOCK * CHANNELS];
    let late = rounds(class, Duration::from_millis(10), |_| mixer.render(&mut out));
    drop(sources);
    late
}

fn voice(class: Class, said: &[f32]) -> Vec<f64> {
    let (mut processor, mut encoder) = (Processor::new(Parts::default()), Encoder::default());
    let mut decoders: Vec<Decoder> = (0..VOICES).map(|_| Decoder::new(1)).collect();
    let (mut packet, mut heard) = (Vec::new(), [0.0; FRAME]);
    let frames = said.as_chunks::<FRAME>().0;
    rounds(class, Duration::from_millis(5), |n| {
        if n % 4 == 0 {
            for decoder in &mut decoders {
                decoder.decode((!packet.is_empty()).then_some(&packet[..]), &mut heard);
            }
            processor.played(&heard);
            let mut frame = frames[n / 4 % frames.len()];
            processor.process(&mut frame);
            if let Some(p) = encoder.encode(&frame) {
                packet = p.to_vec();
            }
        }
    })
}

fn show(name: &str, late: &[f64]) {
    let at = |share: f64| late[((late.len() - 1) as f64 * share) as usize];
    let missed = late.iter().filter(|l| **l > 20.0).count();
    println!(
        "    {name}: {:.2} / {:.2} / {:.1}, over 20 ms: {missed} of {}",
        at(0.5),
        at(0.99),
        at(1.0),
        late.len()
    );
}

fn main() {
    let cores = std::thread::available_parallelism().map_or(8, |n| n.get());
    if let Some(seconds) = std::env::args().skip_while(|a| a != "--burn").nth(1) {
        let end = Instant::now() + Duration::from_secs(seconds.parse().expect("seconds"));
        std::thread::scope(|s| {
            for _ in 0..2 * cores {
                s.spawn(|| while Instant::now() < end {});
            }
        });
        return;
    }
    let said = made::voice(10, 115.0, 7);
    println!("milliseconds from when a round was due to its end (median / 99 % / most)");
    for busy in [false, true] {
        println!(
            "{}",
            if busy {
                "every core busy twice over"
            } else {
                "beside nothing"
            }
        );
        let mut burning = busy.then(|| {
            let program = std::env::current_exe().expect("this program");
            // It ends by itself, also if this program doesn't.
            let seconds = (3 * LONG.as_secs() + 6).to_string();
            Command::new(program)
                .args(["--burn", &seconds])
                .spawn()
                .expect("starts")
        });
        std::thread::sleep(Duration::from_millis(500));
        for class in [Class::Audio, Class::TimeCritical, Class::Normal] {
            let (mut control, mixer) = mixer();
            let spec = Spec {
                stereo: false,
                normalise: true,
                spatial: 1.0,
                capacity: RATE as usize * 12,
            };
            let mut sources: Vec<Source> = (0..VOICES).map(|_| control.add(spec, 1.0).expect("room")).collect();
            for (i, source) in sources.iter_mut().enumerate() {
                source.push(&said);
                source.place(Place {
                    towards: [(i as f32).sin(), 0.2, (i as f32).cos()],
                    gain: 0.5,
                });
            }
            let (device, thread) = std::thread::scope(|s| {
                let device = s.spawn(move || callback(class, mixer, sources));
                let thread = s.spawn(|| voice(class, &said));
                (device.join().expect("ran"), thread.join().expect("ran"))
            });
            println!("  {class:?}");
            show("callback", &device);
            show("voice thread", &thread);
        }
        if let Some(mut child) = burning.take() {
            child.wait().expect("ends");
        }
    }
}
