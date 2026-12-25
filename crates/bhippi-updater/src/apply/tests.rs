use std::cell::RefCell;

use super::*;

/// An install folder with a "running" old exe and a downloaded new one.
fn setup() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("bhippi.exe");
    fs::write(&exe, b"old version 0.9.0").unwrap();
    let download = dir.path().join("download");
    fs::create_dir(&download).unwrap();
    let new_exe = download.join("bhippi-x64.exe");
    fs::write(&new_exe, b"new version 0.9.1").unwrap();
    (dir, exe, new_exe)
}

fn read(path: &Path) -> String {
    String::from_utf8(fs::read(path).unwrap()).unwrap()
}

#[test]
fn swap_moves_old_aside_and_marks_pending() {
    let (_dir, exe, new_exe) = setup();
    swap_in(&exe, &new_exe, "0.9.0", "0.9.1").unwrap();
    assert_eq!(read(&exe), "new version 0.9.1");
    assert_eq!(read(&old_exe(&exe)), "old version 0.9.0");
    let marker = read_marker(&exe).unwrap();
    assert_eq!(marker.state, MarkerState::Pending);
    assert_eq!((marker.from.as_str(), marker.to.as_str()), ("0.9.0", "0.9.1"));
    // The guard is running from the old exe: nothing is cleaned up yet.
    assert!(!cleanup(&exe));
    assert!(old_exe(&exe).exists());
}

#[test]
fn swap_with_a_missing_download_changes_nothing() {
    let (_dir, exe, new_exe) = setup();
    fs::remove_file(&new_exe).unwrap();
    assert!(swap_in(&exe, &new_exe, "0.9.0", "0.9.1").is_err());
    assert_eq!(read(&exe), "old version 0.9.0");
    assert!(!old_exe(&exe).exists());
    assert!(read_marker(&exe).is_none());
}

#[test]
fn swap_replaces_a_stale_old_exe() {
    let (_dir, exe, new_exe) = setup();
    fs::write(old_exe(&exe), b"ancient").unwrap();
    swap_in(&exe, &new_exe, "0.9.0", "0.9.1").unwrap();
    assert_eq!(read(&old_exe(&exe)), "old version 0.9.0");
}

#[test]
fn new_version_confirms_then_cleans_up() {
    let (_dir, exe, new_exe) = setup();
    swap_in(&exe, &new_exe, "0.9.0", "0.9.1").unwrap();
    // The new version starts.
    assert_eq!(on_start(&exe, "0.9.1"), StartupState::JustUpdated { from: "0.9.0".into() });
    assert!(!confirm(&exe, "0.9.2"), "only the version the update was for confirms");
    assert!(confirm(&exe, "0.9.1"));
    assert_eq!(read_marker(&exe).unwrap().state, MarkerState::Confirmed);
    assert!(cleanup(&exe));
    assert!(!old_exe(&exe).exists());
    assert!(read_marker(&exe).is_none());
    assert_eq!(read(&exe), "new version 0.9.1");
    // Later starts are ordinary.
    assert_eq!(on_start(&exe, "0.9.1"), StartupState::Normal);
}

#[test]
fn roll_back_restores_the_old_exe_and_reports_it() {
    let (_dir, exe, new_exe) = setup();
    swap_in(&exe, &new_exe, "0.9.0", "0.9.1").unwrap();
    roll_back(&exe, "crashed").unwrap();
    assert_eq!(read(&exe), "old version 0.9.0");
    assert!(!old_exe(&exe).exists());
    assert_eq!(read_marker(&exe).unwrap().state, MarkerState::RolledBack);
    // The restored old version learns about it once.
    assert_eq!(
        on_start(&exe, "0.9.0"),
        StartupState::UpdateFailed { version: "0.9.1".into(), reason: Some("crashed".into()) }
    );
    assert!(read_marker(&exe).is_none());
    assert_eq!(on_start(&exe, "0.9.0"), StartupState::Normal);
}

#[test]
fn roll_back_without_an_old_exe_fails_safely() {
    let (_dir, exe, _) = setup();
    assert!(roll_back(&exe, "x").is_err());
    assert_eq!(read(&exe), "old version 0.9.0");
}

#[test]
fn startup_removes_a_leftover_old_exe() {
    let (_dir, exe, _) = setup();
    fs::write(old_exe(&exe), b"left over").unwrap();
    assert_eq!(on_start(&exe, "0.9.0"), StartupState::Normal);
    assert!(!old_exe(&exe).exists());
}

#[test]
fn development_builds_are_not_replaced() {
    // SAFETY: no other test in this crate reads this variable.
    unsafe { std::env::remove_var("BHIPPI_UPDATE_ANY_PATH") };
    assert!(can_replace(Path::new(r"D:\Projects\Bhippi OS\target\debug\bhippi.exe")).is_err());
    assert!(can_replace(Path::new(r"D:\x\TARGET\Release\bhippi.exe")).is_err());
    let installed = r"C:\Users\me\AppData\Local\Programs\Bhippi OS\bhippi.exe";
    assert!(can_replace(Path::new(installed)).is_ok());
    assert!(can_replace(Path::new(r"D:\target\bhippi.exe")).is_ok());
}

/// What the fake new version does once started.
#[derive(Clone, Copy)]
enum Behaviour {
    Confirms,
    Crashes,
    Hangs,
}

struct FakeChild {
    exe: PathBuf,
    behaviour: Behaviour,
    polls: u32,
    killed: std::rc::Rc<RefCell<bool>>,
}

impl Child for FakeChild {
    fn has_exited(&mut self) -> bool {
        self.polls += 1;
        match self.behaviour {
            // Confirms on its second poll, as a real start takes a moment.
            Behaviour::Confirms => {
                if self.polls == 2 {
                    assert!(confirm(&self.exe, "0.9.1"));
                }
                false
            }
            Behaviour::Crashes => self.polls >= 2,
            Behaviour::Hangs => false,
        }
    }

    fn kill(&mut self) {
        *self.killed.borrow_mut() = true;
    }
}

struct FakeLauncher {
    behaviour: Behaviour,
    fail_first: bool,
    launches: RefCell<Vec<(String, Vec<String>)>>,
    killed: std::rc::Rc<RefCell<bool>>,
}

impl FakeLauncher {
    fn new(behaviour: Behaviour) -> Self {
        Self {
            behaviour,
            fail_first: false,
            launches: RefCell::default(),
            killed: std::rc::Rc::default(),
        }
    }
}

impl Launcher for FakeLauncher {
    fn launch(&self, exe: &Path, args: &[OsString]) -> io::Result<Box<dyn Child>> {
        let content = String::from_utf8(fs::read(exe)?).unwrap();
        self.launches
            .borrow_mut()
            .push((content, args.iter().map(|a| a.to_string_lossy().to_string()).collect()));
        if self.fail_first && self.launches.borrow().len() == 1 {
            return Err(io::Error::other("not a valid application"));
        }
        Ok(Box::new(FakeChild {
            exe: exe.to_path_buf(),
            behaviour: self.behaviour,
            polls: 0,
            killed: self.killed.clone(),
        }))
    }
}

const FAST: Duration = Duration::from_millis(1);

#[test]
fn guard_keeps_a_version_that_confirms() {
    let (_dir, exe, new_exe) = setup();
    swap_in(&exe, &new_exe, "0.9.0", "0.9.1").unwrap();
    let launcher = FakeLauncher::new(Behaviour::Confirms);
    assert_eq!(guard(&launcher, &exe, &[], Duration::from_secs(5), FAST), GuardOutcome::Confirmed);
    let launches = launcher.launches.borrow();
    assert_eq!(launches.len(), 1);
    assert_eq!(launches[0], ("new version 0.9.1".to_string(), vec![UPDATED_ARG.to_string()]));
    assert_eq!(read(&exe), "new version 0.9.1");
    // The new version's next start (or its delayed cleanup) removes the old exe.
    assert!(cleanup(&exe));
    assert!(!old_exe(&exe).exists());
}

#[test]
fn guard_rolls_back_a_version_that_crashes() {
    let (_dir, exe, new_exe) = setup();
    swap_in(&exe, &new_exe, "0.9.0", "0.9.1").unwrap();
    let launcher = FakeLauncher::new(Behaviour::Crashes);
    let outcome = guard(&launcher, &exe, &[], Duration::from_secs(5), FAST);
    assert!(
        matches!(outcome, GuardOutcome::RolledBack(ref r) if r.contains("closed")),
        "{outcome:?}"
    );
    assert_eq!(read(&exe), "old version 0.9.0");
    // Then the old version is started again, without arguments.
    let launches = launcher.launches.borrow();
    assert_eq!(launches.last().unwrap(), &("old version 0.9.0".to_string(), vec![]));
    assert!(matches!(on_start(&exe, "0.9.0"), StartupState::UpdateFailed { .. }));
}

#[test]
fn guard_rolls_back_a_version_that_never_confirms() {
    let (_dir, exe, new_exe) = setup();
    swap_in(&exe, &new_exe, "0.9.0", "0.9.1").unwrap();
    let launcher = FakeLauncher::new(Behaviour::Hangs);
    let outcome = guard(&launcher, &exe, &[], Duration::from_millis(30), FAST);
    assert!(
        matches!(outcome, GuardOutcome::RolledBack(ref r) if r.contains("within")),
        "{outcome:?}"
    );
    assert!(*launcher.killed.borrow(), "the hung process is stopped first");
    assert_eq!(read(&exe), "old version 0.9.0");
}

#[test]
fn guard_rolls_back_when_the_new_exe_will_not_launch() {
    let (_dir, exe, new_exe) = setup();
    swap_in(&exe, &new_exe, "0.9.0", "0.9.1").unwrap();
    let mut launcher = FakeLauncher::new(Behaviour::Confirms);
    launcher.fail_first = true;
    let outcome = guard(&launcher, &exe, &[], Duration::from_secs(5), FAST);
    assert!(matches!(outcome, GuardOutcome::RolledBack(_)), "{outcome:?}");
    assert_eq!(read(&exe), "old version 0.9.0");
}

#[test]
fn guard_without_a_pending_update_does_nothing() {
    let (_dir, exe, _) = setup();
    let launcher = FakeLauncher::new(Behaviour::Confirms);
    assert_eq!(
        guard(&launcher, &exe, &[], Duration::from_secs(1), FAST),
        GuardOutcome::NothingToDo
    );
    assert!(launcher.launches.borrow().is_empty());
}

#[test]
fn install_on_quit_waits_for_the_next_start_and_is_guarded() {
    let (_dir, exe, new_exe) = setup();
    stage_on_quit(&exe, &new_exe, "0.9.0", "0.9.1").unwrap();
    // Nothing is replaced yet, and the download may go.
    assert_eq!(read(&exe), "old version 0.9.0");
    fs::remove_file(&new_exe).unwrap();

    // The next start is the old version: it swaps and hands over to the guard.
    let mut guarded = false;
    assert!(install_staged(&exe, "0.9.0", |_| {
        guarded = true;
        Ok(())
    }));
    assert!(guarded);
    assert_eq!(read(&exe), "new version 0.9.1");
    assert!(!new_exe_path(&exe).exists());

    // A new version that will not even start is undone.
    let mut launcher = FakeLauncher::new(Behaviour::Confirms);
    launcher.fail_first = true;
    let args = [OsString::from("--background")];
    let outcome = guard(&launcher, &exe, &args, Duration::from_secs(5), FAST);
    assert!(matches!(outcome, GuardOutcome::RolledBack(_)), "{outcome:?}");
    assert_eq!(read(&exe), "old version 0.9.0");
    // Both were started the way Bhippi was.
    let launches = launcher.launches.borrow();
    assert_eq!(launches[0].1, [UPDATED_ARG, "--background"]);
    assert_eq!(launches[1].1, ["--background"]);
    assert!(matches!(startup_state(&exe, "0.9.0"), StartupState::UpdateFailed { .. }));
}

#[test]
fn a_waiting_update_that_cannot_be_installed_leaves_the_app_as_it_was() {
    let (_dir, exe, new_exe) = setup();
    stage_on_quit(&exe, &new_exe, "0.9.0", "0.9.1").unwrap();
    assert!(!install_staged(&exe, "0.9.0", |_| Err(io::Error::other("no guard"))));
    assert_eq!(read(&exe), "old version 0.9.0");
    assert_eq!(startup_state(&exe, "0.9.0"), StartupState::Normal);
    assert!(!new_exe_path(&exe).exists());
    assert!(!old_exe(&exe).exists());

    // Another version was installed meanwhile: the waiting one is dropped.
    stage_on_quit(&exe, &new_exe, "0.9.0", "0.9.1").unwrap();
    assert!(!install_staged(&exe, "0.9.2", |_| panic!("not for this version")));
    assert_eq!(startup_state(&exe, "0.9.2"), StartupState::Normal);
    assert!(!new_exe_path(&exe).exists());
    assert!(read_marker(&exe).is_none());
}

#[test]
fn install_on_quit_with_a_missing_download_keeps_the_app() {
    let (_dir, exe, new_exe) = setup();
    fs::remove_file(&new_exe).unwrap();
    assert!(stage_on_quit(&exe, &new_exe, "0.9.0", "0.9.1").is_err());
    assert_eq!(read(&exe), "old version 0.9.0");
    assert!(read_marker(&exe).is_none());
}

#[test]
fn the_guard_passes_on_what_follows_the_exe() {
    let args = ["bhippi.old.exe", GUARD_ARG, "bhippi.exe", "--background"];
    assert_eq!(passed_on(args.into_iter().map(OsString::from)), ["--background"]);
    assert!(passed_on(args[..3].iter().map(OsString::from)).is_empty());
}

#[test]
fn old_downloads_go_and_newer_ones_stay() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["0.9.0", "0.9.1", "0.10.0", "notes"] {
        fs::create_dir(dir.path().join(name)).unwrap();
        fs::write(dir.path().join(name).join("bhippi-x64.exe"), b"x").unwrap();
    }
    remove_old_downloads(dir.path(), "0.9.1");
    let left = ["0.9.0", "0.9.1", "0.10.0", "notes"].map(|n| dir.path().join(n).exists());
    assert_eq!(left, [false, false, true, true]);
    remove_old_downloads(&dir.path().join("missing"), "0.9.1");
}
