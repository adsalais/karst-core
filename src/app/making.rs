//! Generated worlds: where they are kept, and having world-builder make
//! one while something says how far it is.
//!
//! A world is a folder named after its seed: `tiles`, its store
//! (atlas.rs), `world.png`, its map, and `world.txt`, its wonders. It is
//! made in a folder beside it that ends in `.part`, and has its own name
//! only once it is whole.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

/// The generated world there is to try things on.
pub const TRIAL_WORLD: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../world-builder/worlds/game-42");
/// Where cargo leaves world-builder's programs, if they are not beside this one.
const BUILDER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../world-builder/target/release");

/// A world that is there to be played in.
#[derive(Clone, PartialEq, Debug)]
pub struct Kept {
    pub name: String,
    pub folder: PathBuf,
    /// Its map, if it has one.
    pub map: PathBuf,
}

/// The worlds in `folder`, by their seeds, after the one to try things on.
pub fn kept(folder: &Path) -> Vec<Kept> {
    let trial = PathBuf::from(TRIAL_WORLD);
    let trial = trial.exists().then(|| Kept { name: "TEST WORLD 42".into(), map: map_of(&trial), folder: trial });
    let names = std::fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|entry| entry.file_name().into_string().ok());
    let mut seeds: Vec<u64> = names.filter_map(|name| name.parse().ok()).collect();
    seeds.sort_unstable();
    trial.into_iter().chain(seeds.into_iter().map(|seed| of_seed(folder, seed))).collect()
}

/// The map of the world in `folder`, wherever that is.
pub fn map_of(folder: &Path) -> PathBuf {
    let trial = Path::new(TRIAL_WORLD);
    if folder.canonicalize().is_ok_and(|folder| trial.canonicalize().is_ok_and(|trial| trial == folder)) { trial.with_file_name("aligned-42.png") } else { folder.join("world.png") }
}

pub fn of_seed(folder: &Path, seed: u64) -> Kept {
    let own = folder.join(seed.to_string());
    Kept { name: format!("WORLD {seed}"), map: map_of(&own), folder: own }
}

/// How far a job is.
#[derive(Clone, Default)]
pub struct Told {
    /// From 0 to 1.
    pub done: f32,
    pub what: String,
    /// It has ended: well, or why not.
    pub ended: Option<Result<(), String>>,
}

/// world-builder at work, on a thread that listens to it. Dropped, it stops, and leaves nothing half made.
pub struct Job {
    told: Arc<Mutex<Told>>,
    /// The program that runs, and whether the job is to stop.
    runs: Arc<Mutex<(Option<Child>, bool)>>,
    thread: Option<JoinHandle<()>>,
}

/// A program of the job, and up to where it takes the bar.
type Step = (Command, f32);

impl Job {
    /// The map of the world of `seed`, small and rough, in `file` (a .png): 5 s.
    pub fn preview(seed: u64, file: &Path) -> Job {
        let folder = file.with_extension("part");
        let atlas = folder.join("map.npz");
        let steps = vec![(builder("world-builder", &["--seed", &seed.to_string(), "--cell", "19", "--fine", "0", "--progress", "--out"], &atlas), 1.0)];
        let file = file.to_path_buf();
        Job::start(folder, steps, move |folder| std::fs::rename(folder.join("map.png"), file))
    }

    /// The whole world of `seed`, among those in `folder`: some 6 minutes.
    pub fn world(seed: u64, worlds: &Path) -> Job {
        let own = of_seed(worlds, seed).folder;
        let folder = own.with_extension("part");
        let atlas = folder.join("world.npz");
        let first = builder("world-builder", &["--seed", &seed.to_string(), "--progress", "--out"], &atlas);
        let mut second = builder("bake", &[], &atlas);
        second.arg("2").arg(folder.join("tiles")).arg("--progress");
        // (68 s of 386.)
        Job::start(folder, vec![(first, 0.18), (second, 1.0)], move |folder| {
            // (108 MB, that nothing reads any more: the seed gives it again.)
            std::fs::remove_file(folder.join("world.npz"))?;
            std::fs::rename(folder, own)
        })
    }

    /// Runs `steps` one after the other, that write into `folder`, then `finish` with it; the folder is then gone, whatever happened.
    fn start(folder: PathBuf, steps: Vec<Step>, finish: impl FnOnce(&Path) -> std::io::Result<()> + Send + 'static) -> Job {
        let (told, runs) = (Arc::new(Mutex::new(Told::default())), Arc::new(Mutex::new((None, false))));
        let thread = std::thread::spawn({
            let (told, runs) = (told.clone(), runs.clone());
            move || {
                // (What a job that was killed with the game left there.)
                let _ = std::fs::remove_dir_all(&folder);
                let made = std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()));
                let ended = made.and_then(|_| all(steps, &told, &runs)).and_then(|_| finish(&folder).map_err(|e| e.to_string()));
                let _ = std::fs::remove_dir_all(&folder);
                told.lock().unwrap().ended = Some(ended);
            }
        });
        Job { told, runs, thread: Some(thread) }
    }

    pub fn told(&self) -> Told {
        self.told.lock().unwrap().clone()
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        {
            let mut runs = self.runs.lock().unwrap();
            runs.1 = true;
            if let Some(child) = &mut runs.0 {
                let _ = child.kill();
            }
        }
        let _ = self.thread.take().map(JoinHandle::join);
    }
}

/// One of world-builder's programs, given `args` and `file`.
fn builder(name: &str, args: &[&str], file: &Path) -> Command {
    let beside = std::env::current_exe().ok().map(|own| own.with_file_name(name)).filter(|program| program.exists());
    let mut command = Command::new(beside.unwrap_or_else(|| Path::new(BUILDER).join(name)));
    command.args(args).arg(file).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    command
}

/// Runs the steps, and tells how far they are.
fn all(steps: Vec<Step>, told: &Mutex<Told>, runs: &Mutex<(Option<Child>, bool)>) -> Result<(), String> {
    let mut from = 0.0;
    for (mut command, to) in steps {
        let program = command.get_program().to_string_lossy().into_owned();
        let (out, mut wrong) = {
            let mut runs = runs.lock().unwrap();
            if runs.1 {
                return Err("stopped".into());
            }
            let mut child = command.spawn().map_err(|e| format!("{program} cannot be run ({e}): build world-builder with cargo build --release"))?;
            let pipes = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
            runs.0 = Some(child);
            pipes
        };
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if let Some((done, what)) = progress(&line) {
                let mut told = told.lock().unwrap();
                (told.done, told.what) = (from + (to - from) * done, what.into());
            }
        }
        // (It has closed what it writes to: it is at its end, or dead. What it says is wrong is a few lines, that wait for it to be read.)
        let mut said = String::new();
        let _ = wrong.read_to_string(&mut said);
        let child = runs.lock().unwrap().0.take();
        let status = child.expect("the one that was put there").wait().map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(said.lines().last().map_or_else(|| format!("{program}: {status}"), String::from));
        }
        from = to;
    }
    Ok(())
}

/// A line as world-builder tells its progress: how much is done, and what is being made.
fn progress(line: &str) -> Option<(f32, &str)> {
    let (done, what) = line.strip_prefix("progress ")?.split_once(' ')?;
    Some((done.parse().ok()?, what))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(job: &Job) -> Told {
        loop {
            let told = job.told();
            if told.ended.is_some() {
                return told;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn shell(says: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", says]).stdout(Stdio::piped()).stderr(Stdio::piped());
        command
    }

    #[test]
    fn a_job_tells_how_far_it_is_and_leaves_nothing_half_made() {
        let folder = std::env::temp_dir().join(format!("making-{}", std::process::id()));
        let kept = folder.with_extension("kept");
        let run = |steps, to: &Path| {
            let to = to.to_path_buf();
            Job::start(folder.clone(), steps, move |folder| std::fs::rename(folder, to))
        };
        // Two programs, the second from where the first took the bar.
        let job = run(vec![(shell("echo progress 1.0 seas"), 0.2), (shell("echo other; echo progress 0.5 hills and valleys"), 1.0)], &kept);
        let told = wait(&job);
        assert!(told.ended == Some(Ok(())) && (told.done - 0.6).abs() < 1e-6 && told.what == "hills and valleys");
        assert!(kept.exists() && !folder.exists());
        std::fs::remove_dir(&kept).unwrap();
        // One that fails says why, and what comes after it is not run.
        let job = run(vec![(shell("echo first >&2; echo no card >&2; exit 3"), 0.5), (shell("true"), 1.0)], &kept);
        assert_eq!(wait(&job).ended, Some(Err("no card".into())));
        // One that is stopped does not keep us waiting.
        let began = std::time::Instant::now();
        let job = run(vec![(shell("exec sleep 20"), 1.0)], &kept);
        std::thread::sleep(std::time::Duration::from_millis(50));
        drop(job);
        assert!(began.elapsed().as_secs() < 5 && !kept.exists() && !folder.exists());
    }

    #[test]
    fn worlds_are_listed_by_their_seeds() {
        let folder = std::env::temp_dir().join(format!("worlds-{}", std::process::id()));
        for name in ["10", "9", "11.part", "notes"] {
            std::fs::create_dir_all(folder.join(name)).unwrap();
        }
        let names: Vec<String> = kept(&folder).into_iter().map(|world| world.name).filter(|name| !name.starts_with("TEST")).collect();
        assert_eq!(names, ["WORLD 9", "WORLD 10"]);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
