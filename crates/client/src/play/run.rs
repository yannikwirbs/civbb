//! Plays a scenario through the assembled viewer and fills the run folder (ADR 0312).

use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use bevy_tasks::Task;
use serde_json::Value;

use super::clock::Clock;
use super::desk::Desk;
use super::diff;
use super::judge::AROUND;
use super::log::{Header, Log};
use super::pictures::Pictures;
use super::scenario::{GENERATED, Scenario, Step, TIMED};
use super::steps::Steps;
use super::watch::Watch;
use crate::frame::Fixed;
use crate::mirror::test_mirror;
use crate::package::{self, Handle, Package};
use crate::recording::Replay;
use crate::scripts::{self, Scripts};
use crate::settings::Kept;
use crate::view::{Config, Stage, drive};

/// The log's name in the run folder.
pub const LOG: &str = "log.jsonl";

/// What a run came to.
#[derive(Clone, Debug, Default)]
pub struct Played {
    /// Frames made.
    pub frames: u32,
    /// Pictures saved.
    pub pictures: u32,
    /// Why the run failed, one line each; empty when it didn't.
    pub failed: Vec<String>,
}

/// Plays `scenario`, named `name`, into the folder `out`: offscreen, or in a window with `show`. `Err` where the run
/// could not be set up or its log not written.
pub fn play(scenario: &Scenario, name: &str, out: &Path, show: bool) -> Result<Played, String> {
    play_to(scenario, name, out, show, 0)
}

/// [`play`], but a run of steps lasts to frame `until` at least: one played again is to be as long as the first.
pub(super) fn play_to(scenario: &Scenario, name: &str, out: &Path, show: bool, until: u32) -> Result<Played, String> {
    let started = Instant::now();
    let cfg = config(scenario)?;
    // What is there under a film's name and no earlier run wrote is the user's: it is neither written over nor, later,
    // deleted. A run that is refused for it leaves the earlier one whole.
    let ours = written(out);
    let mut films = (scenario
        .films
        .iter()
        .map(|f| f.file())
        .filter(|f| !ours.iter().any(|o| same(o, f))))
    .map(|f| out.join(f));
    if let Some(there) = films.find(|p| p.symlink_metadata().is_ok()) {
        return Err(theirs(&there));
    }
    clear(out)?;
    let path = out.join(LOG);
    let at = |e: std::io::Error| format!("{}: {e}", path.display());
    let mut log = Log::new(BufWriter::new(File::create(&path).map_err(at)?));
    let names = scenario.avatars.iter().flat_map(|a| {
        // No paths in the log.
        let file = Path::new(a).file_stem().unwrap_or_default();
        let name = file.to_string_lossy().into_owned();
        std::iter::repeat_n(name, scenario.copies as usize)
    });
    log.begin(&Header {
        scenario: name.into(),
        rate: match scenario.clock() {
            Clock::Rate(rate) => rate,
            Clock::Times(_) => 0,
        },
        seed: scenario.seed,
        avatars: names.collect(),
    });
    let mut run = Run {
        scenario,
        desk: scenario.desk.clone().map(Desk::new),
        clock: scenario.clock(),
        watch: Watch::default(),
        log,
        steps: Steps::new(scenario.steps.clone(), scenario.rate),
        pictures: Pictures::new(out, scenario),
        started,
        until,
        troubled: false,
        played: Played::default(),
    };
    let fixed = Fixed {
        step: 1.0 / scenario.rate as f32,
        seed: scenario.seed,
    };
    let ended = drive(cfg, fixed, scenario.size, show, |stage| run.after(stage));
    match ended {
        Ok(s) if s.validation_errors > 0 => {
            run.fails("client", format!("{} validation errors", s.validation_errors));
        }
        Ok(_) => {}
        // `drive`'s own words, not a fault of the renderer.
        Err(civbb_render::Error::Target(why)) => run.fails("client", why),
        Err(e) => run.fails("client", e.to_string()),
    }
    // Whatever ended the run, what is still open holds what there was.
    for why in run.pictures.finish(&mut run.log) {
        run.fails("client", why);
    }
    run.log.finish().map_err(at)?;
    run.played.pictures = run.pictures.saved();
    Ok(run.played)
}

/// A run between two frames.
struct Run<'a> {
    scenario: &'a Scenario,
    desk: Option<Desk>,
    clock: Clock,
    watch: Watch,
    log: Log<BufWriter<File>>,
    steps: Steps,
    pictures: Pictures,
    started: Instant,
    until: u32,
    troubled: bool,
    played: Played,
}

impl Run<'_> {
    /// Looks at the frame just made and sets up the next; false ends the run.
    fn after(&mut self, stage: &mut Stage) -> bool {
        // The run is failing already, and `drive` says why.
        if stage.error().is_some() {
            return false;
        }
        let frame = stage.frame();
        self.played.frames = frame;
        let now = self.clock.time(frame);
        self.log.at_time(frame, now);
        self.watch.look(stage.runtime(), &mut self.log);
        let trouble = (stage.runtime().world.get_resource::<Scripts>()).and_then(Scripts::trouble);
        if let Some(why) = trouble.filter(|_| !self.troubled).map(str::to_owned) {
            self.troubled = true;
            self.fails("client", format!("scripts: {why}"));
        }
        if frame == 0 {
            if let Some(mut scripts) = stage.runtime().world.get_resource_mut::<Scripts>() {
                let limit = Duration::try_from_secs_f32(self.scenario.real_limit).unwrap_or(Duration::MAX);
                scripts.wait_for(limit.saturating_sub(self.started.elapsed()));
            }
            stage.view(self.scenario.view);
            if self.scenario.headset.is_some() {
                stage.wear();
            }
        }
        if frame == 0
            && let Err(why) = self.pictures.begin(stage.runtime())
        {
            self.fails("client", why);
            return false;
        }
        if let Err(why) = self.pictures.due(stage, &mut self.log) {
            self.fails("client", why);
            return false;
        }
        if self.desk.is_some() || self.scenario.headset.is_some() {
            return self.replay(stage, now);
        }
        let done = match self.steps.advance(stage, &mut self.log, &mut self.pictures) {
            Ok(done) => done,
            Err(why) => {
                self.played.failed.push(why);
                return false;
            }
        };
        if done && !self.pictures.pending(frame) && frame >= self.until {
            return false;
        }
        let limit = self.scenario.limit;
        let over = if now >= f64::from(limit) {
            format!("not done within the limit of {limit} s")
        } else if self.started.elapsed().as_secs_f32() > self.scenario.real_limit {
            format!("not done within {} s of wall time", self.scenario.real_limit)
        } else {
            return true;
        };
        let why = self.steps.stop(&mut self.log, over);
        self.played.failed.push(why);
        false
    }

    /// Goes on with the recording at `now`; false at its end or the scenario's limit.
    fn replay(&mut self, stage: &mut Stage, now: f64) -> bool {
        let wall = self.started.elapsed().as_secs_f32();
        if wall > self.scenario.real_limit {
            self.fails(
                "client",
                format!("not done within {} s of wall time", self.scenario.real_limit),
            );
            return false;
        }
        let goes_on = match (&mut self.desk, &self.scenario.headset) {
            (Some(desk), _) => desk.next(stage, &mut self.log),
            (_, Some(headset)) => wear(headset, stage, &mut self.log),
            _ => false,
        };
        if goes_on && now < f64::from(self.scenario.limit) {
            return true;
        }
        if let Some(why) = self.desk.as_ref().and_then(Desk::strayed) {
            eprintln!("civbb-client: {why}");
        }
        if self.pictures.pending(stage.frame()) {
            self.fails("client", format!("it ends at {now:.2} s, before the last picture"));
        }
        false
    }

    /// `who` failed the run.
    fn fails(&mut self, who: &str, why: String) {
        self.log.event(who, "error", &[("why", why.as_str().into())]);
        self.played.failed.push(format!("{who}: {why}"));
    }
}

/// What the headset told for the next frame, which lasts as long as it did; false after the last. The recording's first
/// frame is the one before the headset was put on.
fn wear(headset: &Replay, stage: &mut Stage, log: &mut Log<BufWriter<File>>) -> bool {
    let n = stage.frame() as usize;
    for name in headset.done(n) {
        log.event("client", "quest", &[("done", name.into())]);
    }
    let Some((poses, lasts)) = headset.frame(n + 1) else {
        return false;
    };
    stage.headset(poses);
    // No longer than a frame of the session was.
    stage.lasts(lasts.min(0.1));
    true
}

fn config(scenario: &Scenario) -> Result<Config, String> {
    let desk = scenario.desk.as_deref();
    let start = desk.map(|d| &d.start);
    for file in start.iter().flat_map(|s| s.avatars.iter().chain(&s.world)) {
        file.check()?;
    }
    let lod = start.map_or(0, |s| s.lod);
    let key = || {
        scenario
            .key
            .as_deref()
            .ok_or_else(|| "`key` is missing, which a file needs".to_owned())
    };
    let mut packages = Vec::new();
    for avatar in &scenario.avatars {
        packages.push(match GENERATED.contains(&avatar.as_str()) {
            true => generated(avatar.clone(), desk.is_none()),
            false => {
                let (path, key) = (PathBuf::from(avatar), key()?.to_owned());
                package::spawn(move || package::load_avatar(&path, &key, lod, None))
            }
        });
    }
    let (world, mirror) = match scenario.world.as_deref() {
        None => (None, None),
        Some("test") => (
            Some(scripts::test_world(None)),
            Some(test_mirror(start.and_then(|s| s.mirror))),
        ),
        Some(path) => (Some(package::load_world(Path::new(path), key()?, None)?), None),
    };
    Ok(Config {
        packages,
        copies: scenario.copies,
        frames: None,
        warmup: 0,
        world,
        mirror,
        trackers: None,
        walk: None,
        turning: start.map_or_else(Default::default, |s| s.turning.into()),
        steer: Default::default(),
        vignette: start.map_or(0.0, |s| s.vignette),
        seated: false,
        one_handed: None,
        msaa: 1,
        keys: false,
        connect: None,
        talk: crate::voice::Talk::Off,
        // A headset session is one of a window, whose menu has a Voice page (ADR 0322).
        sounds: desk.map_or(scenario.headset.as_ref().map(|_| 1.0), |d| d.sounds),
        find: None,
        people: None,
        items: None,
        kept: start.and_then(|s| s.settings.clone()).map(Kept::given),
    })
}

/// An avatar that needs no file: `lean`, `bloated`, or `eyes`, the lean one with eyes that blink. With `animated` it
/// has the built-in animations, so it crouches and lies down to the eye. Not in a replay of a desk session: that
/// session showed it without them (ADR 0108), and the replay has to show the same.
fn generated(name: String, animated: bool) -> Task<Result<Handle, String>> {
    package::spawn(move || {
        let mut avatar = civbb_corpus::generate(&match name.as_str() {
            "bloated" => civbb_corpus::bloated(),
            _ => civbb_corpus::lean(),
        });
        if name == "eyes" {
            civbb_corpus::eyes::add(&mut avatar, true);
        }
        if name == "eyes" || animated {
            // As importers derive them; the eyes and the built-in animations turn bones by them.
            let hierarchy = avatar.hierarchy.clone();
            let humanoid = avatar.avatar_mut().and_then(|a| a.humanoid.as_mut());
            let humanoid = humanoid.ok_or("a generated avatar is a humanoid")?;
            humanoid.muscle_frames = civbb_anim::frames::derive(&hierarchy, humanoid);
        }
        if name == "fades" {
            // `lean` with toggles that cross-fade, set before the built-in layers come with their own.
            let layers = avatar.animator.iter_mut().flat_map(|a| &mut a.layers);
            for state in layers.flat_map(|l| &mut l.state_machine.states) {
                state.transitions.iter_mut().for_each(|t| t.duration = 1.0);
            }
        }
        if animated && !civbb_anim::defaults::apply(&mut avatar) {
            return Err(format!("`{name}` can't have the built-in animations"));
        }
        let id = package::generated_id(&avatar);
        let package = Package::named(avatar, Vec::new(), Some(id));
        // As for every avatar of the player's own: no frame does it.
        package.model.leans();
        Ok(package)
    })
}

/// Whether two names are one file's.
fn same(a: &str, b: &str) -> bool {
    a == b || cfg!(windows) && a.eq_ignore_ascii_case(b)
}

/// Why a run doesn't write `path`.
pub(super) fn theirs(path: &Path) -> String {
    let path = path.display();
    format!("{path} is there and no earlier run's log names it: delete it or use another --out")
}

/// Takes out of `folder`, which is the client's own choice, and of its pictures around what failed, what `scenario`
/// would write there and no log names: what a killed run left (#401). What a log names is left to [`clear`].
pub(super) fn sweep(scenario: &Scenario, folder: &Path) -> Result<(), String> {
    let taken = scenario.steps.iter().filter_map(|s| match s {
        Step::Picture(name) => Some(name.as_str()),
        _ => None,
    });
    let mut ends = Vec::new();
    for name in std::iter::once(TIMED).chain(taken) {
        ends.push(name.to_owned());
        ends.extend(scenario.cameras.iter().map(|c| format!("{name}-{}", c.name)));
    }
    ends.extend(scenario.diffs.iter().map(|d| format!("diff-{}", d.name)));
    // `<frame>-<end>.png`.
    let picture = |file: &str| {
        let parts = file.strip_suffix(".png").and_then(|f| f.split_once('-'));
        parts.is_some_and(|(frame, end)| {
            !frame.is_empty() && frame.bytes().all(|b| b.is_ascii_digit()) && ends.iter().any(|e| same(e, end))
        })
    };
    let films: Vec<String> = scenario.films.iter().map(|f| f.file()).collect();
    for dir in [folder.to_path_buf(), folder.join(AROUND)] {
        let at = |e: std::io::Error| format!("{}: {e}", dir.display());
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(at(e)),
        };
        let named = written(&dir);
        for entry in entries {
            let entry = entry.map_err(at)?;
            let Ok(file) = entry.file_name().into_string() else {
                continue;
            };
            let would = picture(&file) || films.iter().any(|f| same(f, &file));
            if would && !named.iter().any(|n| same(n, &file)) && !entry.file_type().map_err(at)?.is_dir() {
                std::fs::remove_file(entry.path()).map_err(at)?;
            }
        }
    }
    Ok(())
}

/// The files the log of an earlier run in `out` names: its pictures and films. None without a log of ours.
fn written(out: &Path) -> Vec<String> {
    let log = std::fs::read(out.join(LOG)).unwrap_or_default();
    let line = |l: &[u8]| serde_json::from_slice::<Value>(l).ok();
    let mut lines = log.split(|&b| b == b'\n');
    if lines
        .next()
        .and_then(line)
        .is_none_or(|first| first.get("format").is_none())
    {
        return Vec::new();
    }
    let named = |v: Value| {
        let file = v.get("file").filter(|_| v["who"] == "client" && v["event"].is_string());
        file.and_then(Value::as_str).map(str::to_owned)
    };
    // Plain names only: nothing outside the folder.
    let plain = |f: &String| Path::new(f).file_name().is_some_and(|name| name == f.as_str());
    lines.filter_map(line).filter_map(named).filter(plain).collect()
}

/// Makes `out` and takes away an earlier run's log, `diffs.jsonl` and what that log says it wrote. Every other file
/// is the user's. What a killed run wrote and its log didn't yet say stays.
pub(super) fn clear(out: &Path) -> Result<(), String> {
    let at = |e: std::io::Error| format!("{}: {e}", out.display());
    std::fs::create_dir_all(out).map_err(at)?;
    let own = [diff::FILE.to_owned(), LOG.to_owned()];
    for file in written(out).into_iter().chain(own) {
        let path = out.join(file);
        if path.is_file() {
            std::fs::remove_file(&path).map_err(at)?;
        }
    }
    Ok(())
}
