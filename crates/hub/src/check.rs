//! Checks an uploaded package in a process of its own (ADRs 0152, 0210). `run` starts it, `answer` is what it does: it limits
//! itself before it reads the first byte, so whatever a package makes a decoder do ends there and the hub goes on.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Read};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use civbb_format::audio::check_clips;
use civbb_format::cost::CostProfile;
use civbb_format::package::{ContentKind, Platform};
use civbb_format::{BlobId, Caps, Document, Package, ReadLimits, validate};
use civbb_texture::{MAX_TEXTURE_BYTES, decode};
use serde::{Deserialize, Serialize};
use tokio::io::AsyncReadExt;
use tokio::process::Command;

use crate::error::Error;

/// Bytes of the checker's answer at most.
const ANSWER: u64 = 256 * 1024;
/// Characters of a refusal at most.
const REASON: usize = 500;
/// How much longer than its own limit the hub waits for the checker, which starts and says goodbye in this time.
const GRACE: Duration = Duration::from_secs(5);

/// What one check may take.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Bytes of memory, the package's own included.
    pub memory: u64,
    /// Seconds, of the clock and of the processor.
    pub seconds: u32,
}

/// What a package that passed is.
#[derive(Debug, Serialize, Deserialize)]
pub struct Checked {
    /// The avatar's name, as its creator wrote it.
    pub name: String,
    /// What it was compiled for.
    pub platform: Platform,
    /// Counted here, not taken from the package.
    pub cost: CostProfile,
}

/// The checker's answer on its standard output.
#[derive(Serialize, Deserialize)]
enum Verdict {
    Passed(Checked),
    /// The package's fault; its owner is told.
    Refused(String),
    /// The checker's own.
    Failed(String),
}

/// Has `checker`, a `civbb-hub`, check the `bytes` of `package` within `limits`.
pub async fn run(checker: &Path, limits: Limits, package: std::fs::File, bytes: u64) -> Result<Checked, Error> {
    let mut command = Command::new(checker);
    command.arg("check");
    command.args([limits.memory, limits.seconds.into(), bytes].map(|n| n.to_string()));
    let answer = finish(command, limits, package).await;
    answer.map_err(|e| match e {
        Error::Internal(why) => Error::Internal(format!("the checker {}: {why}", checker.display())),
        refused => refused,
    })
}

/// Runs the checker to its end, or to that of its time.
async fn finish(mut command: Command, limits: Limits, package: std::fs::File) -> Result<Checked, Error> {
    // No error output: it could hold whatever the package says.
    command.stdin(package).stdout(Stdio::piped()).stderr(Stdio::null());
    // No console at all: one of its own, even a hidden one, is a process more to wait for before the checker starts (#410).
    #[cfg(windows)]
    command.creation_flags(windows_sys::Win32::System::Threading::DETACHED_PROCESS);
    let failed = |e: io::Error| Error::Internal(e.to_string());
    let mut process = command.kill_on_drop(true).spawn().map_err(failed)?;
    let done = async {
        let mut answer = Vec::new();
        if let Some(out) = process.stdout.take() {
            out.take(ANSWER).read_to_end(&mut answer).await?;
        }
        Ok((process.wait().await?, answer))
    };
    let time = Duration::from_secs(limits.seconds.into());
    let Ok(done) = tokio::time::timeout(time + GRACE, done).await else {
        return Err(Error::Package(format!("checking it takes longer than {time:?}")));
    };
    let (status, answer) = done.map_err(failed)?;
    match serde_json::from_slice(&answer) {
        Ok(Verdict::Passed(checked)) if status.success() => Ok(checked),
        Ok(Verdict::Refused(why)) if status.success() => Err(Error::Package(why)),
        Ok(Verdict::Failed(why)) => Err(Error::Internal(why)),
        // It did not live to say why.
        _ => Err(Error::Package(
            "checking it takes too much memory or time, or breaks a decoder".into(),
        )),
    }
}

/// The whole life of the checker: limits this process, checks the package of `bytes` on `input`, and returns the answer to write.
pub fn answer(limits: Limits, input: impl Read, bytes: u64) -> String {
    let verdict = match limit(limits) {
        Err(e) => Verdict::Failed(format!("cannot limit itself: {e}")),
        Ok(()) => match check(input, bytes) {
            Ok(checked) => Verdict::Passed(checked),
            Err(why) => Verdict::Refused(plain(&why)),
        },
    };
    serde_json::to_string(&verdict).unwrap_or_default()
}

/// `text` without what could turn the terminal or the text around it, and not too long: it quotes the package.
fn plain(text: &str) -> String {
    let safe = |c: char| if c.is_control() { ' ' } else { c };
    text.chars().map(safe).take(REASON).collect()
}

/// Everything ADR 0152 asks for, in the order in which it makes the next step safe.
fn check(input: impl Read, bytes: u64) -> Result<Checked, String> {
    let limits = ReadLimits::default();
    let mut file = Vec::with_capacity(usize::try_from(bytes).map_err(|e| e.to_string())?);
    input.take(bytes).read_to_end(&mut file).map_err(|e| e.to_string())?;
    let package = Package::decode_unsigned(&file, &limits).map_err(|e| e.to_string())?;
    drop(file);
    let document = package.document(&limits).map_err(|e| e.to_string())?;
    if document.kind() != ContentKind::Avatar {
        return Err(format!("it is an {}: this hub keeps avatars", document.kind()));
    }
    validate(&document, &Caps::default(), |id| package.blob(id).is_some()).map_err(|errors| {
        let some: Vec<String> = errors.iter().take(5).map(ToString::to_string).collect();
        format!("invalid avatar: {}", some.join("; "))
    })?;
    check_clips(&document.audio, &Caps::default(), |id| package.blob(id))?;
    only_what_is_used(&package, &document)?;
    let root = package.blob(package.header.root).map_or(0, |b| b.len() as u64);
    let cost = CostProfile::count(&document, textures(&package, &document)?, root);
    if let Some(claimed) = &package.header.cost {
        if claimed.cpu.measured_us.is_some() || claimed.gpu.measured_us.is_some() {
            return Err("it claims a measured cost, which only the hub could give it".into());
        }
        if *claimed != cost {
            return Err("it claims another cost than it has".into());
        }
    }
    Ok(Checked {
        name: document.name,
        platform: package.header.platform,
        cost,
    })
}

/// A blob that the avatar does not use would make the hub a store for anything.
fn only_what_is_used(package: &Package, document: &Document) -> Result<(), String> {
    let mut used: BTreeSet<BlobId> = document.textures.iter().map(|t| t.blob).collect();
    used.extend(document.audio.clips.iter().map(|c| c.blob));
    used.extend(document.world().and_then(|w| w.scripts.as_ref()).map(|s| s.module));
    used.insert(package.header.root);
    match package.blobs.keys().find(|id| !used.contains(id)) {
        Some(id) => Err(format!("the avatar does not use blob {id}")),
        None => Ok(()),
    }
}

/// Decodes every texture, one at a time; the bytes they take together. What a client would leave out is refused.
fn textures(package: &Package, document: &Document) -> Result<u64, String> {
    let (mut sizes, mut total) = (BTreeMap::new(), 0);
    for t in &document.textures {
        let key = (t.blob, t.format as u8);
        let size = match sizes.get(&key) {
            Some(size) => *size,
            None => {
                let blob = package.blob(t.blob).ok_or("a texture's blob is missing")?;
                let image = decode(t, blob).map_err(|e| format!("texture {:?}: {e}", t.name))?;
                sizes.insert(key, image.bytes());
                image.bytes()
            }
        };
        total += size;
        if total > MAX_TEXTURE_BYTES {
            return Err(format!("its textures take more than {MAX_TEXTURE_BYTES} bytes"));
        }
    }
    Ok(total as u64)
}

/// Limits this process for good: memory, processor time, and no process beside it. It can still read files and reach the
/// network, which is why hubs for more than friends run on Linux (ADR 0275).
#[cfg(windows)]
fn limit(limits: Limits) -> io::Result<()> {
    use windows_sys::Win32::System::JobObjects as job;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    let ok = |result: i32| match result {
        0 => Err(io::Error::last_os_error()),
        _ => Ok(()),
    };
    let mut rules = job::JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    rules.BasicLimitInformation.LimitFlags = job::JOB_OBJECT_LIMIT_PROCESS_MEMORY
        | job::JOB_OBJECT_LIMIT_PROCESS_TIME
        | job::JOB_OBJECT_LIMIT_ACTIVE_PROCESS
        | job::JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
    rules.ProcessMemoryLimit = usize::try_from(limits.memory).map_err(io::Error::other)?;
    rules.BasicLimitInformation.PerProcessUserTimeLimit = i64::from(limits.seconds) * 10_000_000;
    rules.BasicLimitInformation.ActiveProcessLimit = 1;
    let size = size_of_val(&rules) as u32;
    // SAFETY: no attributes and no name are given, which both may be null.
    let own = unsafe { job::CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if own.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `own` is the job just made, `rules` is the structure this class of information asks for and outlives the call,
    // and `size` is its size.
    ok(unsafe {
        job::SetInformationJobObject(
            own,
            job::JobObjectExtendedLimitInformation,
            (&raw const rules).cast(),
            size,
        )
    })?;
    // SAFETY: both handles are valid; the job's is left open, as its limits are to hold until the process ends.
    ok(unsafe { job::AssignProcessToJobObject(own, GetCurrentProcess()) })
}

/// Limits this process for good: memory, processor time, no process beside it, and no file or socket opened from here on.
#[cfg(unix)]
fn limit(limits: Limits) -> io::Result<()> {
    use rustix::process::{Resource, Rlimit, setrlimit};

    for (what, most) in [
        (Resource::As, limits.memory),
        (Resource::Cpu, limits.seconds.into()),
        (Resource::Nproc, 0),
        // Standard input, output and error are open already.
        (Resource::Nofile, 3),
        (Resource::Fsize, 0),
        (Resource::Core, 0),
    ] {
        let most = Some(most);
        setrlimit(
            what,
            Rlimit {
                current: most,
                maximum: most,
            },
        )?;
    }
    #[cfg(target_os = "linux")]
    confine().map_err(io::Error::other)?;
    Ok(())
}

/// Leaves this process only the system calls that checking takes, for good: it reads and writes what is open already, and has
/// memory, locks and clocks. All others fail, so a decoder that is taken over gets no file, socket, process or signal (ADR 0275).
#[cfg(target_os = "linux")]
fn confine() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    use seccompiler::{BpfProgram, SeccompAction, SeccompFilter, apply_filter_all_threads};

    let allowed = [
        libc::SYS_read,
        libc::SYS_readv,
        libc::SYS_write,
        libc::SYS_writev,
        libc::SYS_close,
        libc::SYS_fstat,
        libc::SYS_lseek,
        libc::SYS_mmap,
        libc::SYS_mprotect,
        libc::SYS_munmap,
        libc::SYS_mremap,
        libc::SYS_madvise,
        libc::SYS_brk,
        libc::SYS_futex,
        libc::SYS_sched_yield,
        libc::SYS_sched_getaffinity,
        libc::SYS_clock_gettime,
        libc::SYS_clock_nanosleep,
        libc::SYS_nanosleep,
        libc::SYS_restart_syscall,
        libc::SYS_getrandom,
        libc::SYS_rt_sigaction,
        libc::SYS_rt_sigprocmask,
        libc::SYS_rt_sigreturn,
        libc::SYS_sigaltstack,
        libc::SYS_exit,
        libc::SYS_exit_group,
    ];
    let filter = SeccompFilter::new(
        allowed.map(|call| (call, Vec::new())).into(),
        SeccompAction::Errno(libc::EPERM as u32),
        SeccompAction::Allow,
        std::env::consts::ARCH.try_into()?,
    )?;
    Ok(apply_filter_all_threads(&BpfProgram::try_from(filter)?)?)
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    const LIMITS: Limits = Limits {
        memory: 1 << 30,
        seconds: 1,
    };

    /// A checker that does what the ignored test `name` does.
    fn checker(name: &str) -> std::process::Command {
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command.args(["--ignored", "--exact", &format!("check::tests::{name}")]);
        command
    }

    #[test]
    fn a_checker_that_never_ends_is_ended() {
        let nothing = std::fs::File::open(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).unwrap();
        let start = Instant::now();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        match runtime.block_on(finish(checker("sleeps").into(), LIMITS, nothing)) {
            Err(Error::Package(why)) => assert!(why.contains("takes longer than 1s"), "{why}"),
            other => panic!("{other:?}"),
        }
        let time = start.elapsed().as_secs();
        assert!((6..30).contains(&time), "{time} s");
    }

    #[test]
    #[ignore = "is the checker of the test above"]
    fn sleeps() {
        std::thread::sleep(Duration::from_secs(60));
    }

    /// Also without a hub that ends it. How soon Windows notices depends on what else the PC does.
    #[test]
    fn a_checker_ends_itself_after_its_time() {
        let start = Instant::now();
        let ended = checker("starts_a_process_and_works").output().unwrap();
        assert!(!ended.status.success(), "it could start another process");
        let time = start.elapsed();
        assert!(time >= Duration::from_millis(900), "{time:?}: {ended:?}");
    }

    #[test]
    #[ignore = "is the checker of the test above"]
    fn starts_a_process_and_works() {
        let program = std::env::current_exe().unwrap();
        limit(LIMITS).unwrap();
        let other = std::process::Command::new(program).arg("--list").spawn();
        while other.is_err() {
            std::hint::spin_loop();
        }
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_checker_opens_no_file_and_no_socket() {
        let ended = checker("reaches_for_files_and_sockets").output().unwrap();
        assert!(ended.status.success(), "{ended:?}");
    }

    #[test]
    #[ignore = "is the checker of the test above"]
    #[cfg(target_os = "linux")]
    fn reaches_for_files_and_sockets() {
        use std::os::fd::{FromRawFd, OwnedFd};

        limit(LIMITS).unwrap();
        // Makes room below the limit on open files, as a decoder that is taken over could.
        // SAFETY: nothing in this process uses its standard input, before or after.
        drop(unsafe { OwnedFd::from_raw_fd(0) });
        let denied = |e: Option<io::Error>| e.map(|e| e.kind()) == Some(io::ErrorKind::PermissionDenied);
        assert!(denied(std::fs::File::open("/etc/passwd").err()), "a file");
        assert!(denied(std::net::TcpStream::connect("127.0.0.1:9").err()), "TCP");
        assert!(denied(std::net::UdpSocket::bind("127.0.0.1:0").err()), "UDP");
        assert!(denied(std::os::unix::net::UnixStream::pair().err()), "a local socket");
    }

    #[test]
    fn a_refusal_is_short_and_plain() {
        assert_eq!(plain("a\u{1b}[2J\nb"), "a [2J b");
        assert_eq!(plain(&"\u{e4}".repeat(9999)).chars().count(), REASON);
    }
}
