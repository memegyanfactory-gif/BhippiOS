use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{Cursor, Write};

use super::*;

#[derive(Default)]
struct FakeSystem {
    uninstall: RefCell<HashMap<String, UninstallEntry>>,
    run: RefCell<HashMap<String, String>>,
}

impl System for FakeSystem {
    fn write_uninstall(&self, name: &str, entry: &UninstallEntry) -> io::Result<()> {
        self.uninstall.borrow_mut().insert(name.into(), entry.clone());
        Ok(())
    }
    fn read_uninstall(&self, name: &str) -> Option<UninstallEntry> {
        self.uninstall.borrow().get(name).cloned()
    }
    fn remove_uninstall(&self, name: &str) -> io::Result<()> {
        self.uninstall.borrow_mut().remove(name);
        Ok(())
    }
    fn set_run(&self, name: &str, command: Option<&str>) -> io::Result<()> {
        match command {
            Some(c) => self.run.borrow_mut().insert(name.into(), c.into()),
            None => self.run.borrow_mut().remove(name),
        };
        Ok(())
    }
    fn run_value(&self, name: &str) -> Option<String> {
        self.run.borrow().get(name).cloned()
    }
    fn create_shortcut(&self, lnk: &Path, target: &Path, _workdir: &Path) -> io::Result<()> {
        fs::write(lnk, target.display().to_string())
    }
}

fn payload(files: &[(&str, &[u8])]) -> Cursor<Vec<u8>> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for (name, bytes) in files {
        zip.start_file(*name, options).unwrap();
        zip.write_all(bytes).unwrap();
    }
    let mut cursor = zip.finish().unwrap();
    cursor.set_position(0);
    cursor
}

fn app_payload() -> Cursor<Vec<u8>> {
    payload(&[("bhippi.exe", b"app v1")])
}

fn layout(root: &Path, autostart: bool) -> Layout {
    Layout {
        install_dir: root.join("Programs").join(APP_NAME),
        start_menu: Some(root.join("Start Menu")),
        reg_name: "BhippiOS-Test".into(),
        autostart,
    }
}

#[test]
fn install_lays_out_files_shortcut_and_registry() {
    let root = tempfile::tempdir().unwrap();
    let system = FakeSystem::default();
    let layout = layout(root.path(), true);
    install(app_payload(), &layout, "0.9.0", &system, |p| fs::write(p, b"stub")).unwrap();

    let dir = &layout.install_dir;
    assert_eq!(fs::read(dir.join("bhippi.exe")).unwrap(), b"app v1");
    assert_eq!(fs::read(dir.join("uninstall.exe")).unwrap(), b"stub");
    assert!(layout.shortcut().unwrap().is_file());

    let entry = system.read_uninstall("BhippiOS-Test").unwrap();
    assert_eq!(entry.display_name, "Bhippi OS");
    assert_eq!(entry.display_version, "0.9.0");
    assert_eq!(entry.install_location, dir.display().to_string());
    assert!(
        entry.uninstall_string.ends_with("uninstall.exe\" --uninstall --reg-name BhippiOS-Test")
    );
    assert!(entry.quiet_uninstall_string.ends_with("--silent"));
    let run = system.run_value("BhippiOS-Test").unwrap();
    assert!(run.contains("bhippi.exe"));
    // A sign-in start goes straight to the notification area.
    assert!(run.ends_with("bhippi.exe\" --background"), "{run}");
}

#[test]
fn reinstall_removes_old_wallpapers() {
    let root = tempfile::tempdir().unwrap();
    let system = FakeSystem::default();
    let layout = layout(root.path(), false);
    let old = layout.install_dir.join("assets/wallpapers/live");
    fs::create_dir_all(&old).unwrap();
    fs::write(old.join("01-misty-lake-trees.mp4"), b"video").unwrap();
    install(app_payload(), &layout, "0.9.1", &system, |p| fs::write(p, b"s")).unwrap();
    assert!(!layout.install_dir.join("assets").exists());
    assert!(layout.exe().is_file());
}

#[test]
fn autostart_is_optional_and_reinstall_turns_it_off() {
    let root = tempfile::tempdir().unwrap();
    let system = FakeSystem::default();
    install(app_payload(), &layout(root.path(), true), "0.9.0", &system, |p| fs::write(p, b"s"))
        .unwrap();
    install(app_payload(), &layout(root.path(), false), "0.9.1", &system, |p| fs::write(p, b"s"))
        .unwrap();
    assert!(system.run_value("BhippiOS-Test").is_none());
    assert_eq!(system.read_uninstall("BhippiOS-Test").unwrap().display_version, "0.9.1");
}

#[test]
fn uninstall_leaves_no_trace_but_keeps_data_unless_asked() {
    let root = tempfile::tempdir().unwrap();
    let system = FakeSystem::default();
    let layout = layout(root.path(), true);
    install(app_payload(), &layout, "0.9.0", &system, |p| fs::write(p, b"stub")).unwrap();
    let data = root.path().join("AppData").join("BhippiOS");
    fs::create_dir_all(&data).unwrap();
    fs::write(data.join("bhippi.db"), b"chats").unwrap();

    uninstall(&layout.install_dir, "BhippiOS-Test", &system, None).unwrap();
    assert!(!layout.install_dir.exists());
    assert!(!layout.shortcut().unwrap().exists());
    assert!(system.read_uninstall("BhippiOS-Test").is_none());
    assert!(system.run_value("BhippiOS-Test").is_none());
    assert!(data.join("bhippi.db").is_file(), "chats are kept by default");

    install(app_payload(), &layout, "0.9.0", &system, |p| fs::write(p, b"stub")).unwrap();
    uninstall(&layout.install_dir, "BhippiOS-Test", &system, Some(&data)).unwrap();
    assert!(!data.exists());
}

#[test]
fn uninstall_never_wipes_a_folder_that_is_not_an_install() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("Documents");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("bhippi.exe"), b"x").unwrap();
    fs::write(dir.join("thesis.docx"), b"precious").unwrap();
    uninstall(&dir, "BhippiOS-Test", &FakeSystem::default(), None).unwrap();
    assert!(!dir.join("bhippi.exe").exists());
    assert!(dir.join("thesis.docx").is_file());
}

#[test]
fn unsafe_payload_paths_are_refused() {
    let root = tempfile::tempdir().unwrap();
    let evil = payload(&[("../escaped.txt", b"x")]);
    assert!(extract(evil, &root.path().join("app")).is_err());
    assert!(!root.path().join("escaped.txt").exists());
}

#[test]
fn removing_the_data_keeps_the_folders_chats_worked_in() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("BhippiOS");
    let work = data.join("worktrees").join("game-1a2b").join("mercury");
    fs::create_dir_all(&work).unwrap();
    fs::create_dir_all(data.join("checkpoints")).unwrap();
    fs::write(data.join("bhippi.db"), b"chats").unwrap();
    // Only empty folders: nothing to keep.
    assert_eq!(kept_worktrees(&data), None);
    fs::write(work.join("main.rs"), b"never committed").unwrap();
    assert_eq!(kept_worktrees(&data), Some(data.join("worktrees")));

    uninstall(&root.path().join("app"), "BhippiOS-Test", &FakeSystem::default(), Some(&data))
        .unwrap();
    assert_eq!(fs::read(work.join("main.rs")).unwrap(), b"never committed");
    assert!(!data.join("bhippi.db").exists());
    assert!(!data.join("checkpoints").exists());
}

#[cfg(windows)]
#[test]
fn data_that_cannot_be_deleted_is_reported_and_the_rest_goes() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("BhippiOS");
    fs::create_dir_all(&data).unwrap();
    for name in ["a.txt", "bhippi.db", "z.txt"] {
        fs::write(data.join(name), b"x").unwrap();
    }
    let held =
        fs::OpenOptions::new().read(true).share_mode(0).open(data.join("bhippi.db")).unwrap();
    assert!(remove_data(&data).is_err());
    assert!(!data.join("a.txt").exists() && !data.join("z.txt").exists());
    assert!(data.join("bhippi.db").exists());
    drop(held);
    remove_data(&data).unwrap();
    assert!(!data.exists());
}
