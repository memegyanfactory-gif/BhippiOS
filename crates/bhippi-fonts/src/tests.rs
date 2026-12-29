use std::io::Write;

use super::*;

fn stored(data: &[u8]) -> Vec<u8> {
    ruzstd::encoding::compress_to_vec(data, ruzstd::encoding::CompressionLevel::Fastest)
}

/// A pack of two made-up families; `twist` spoils a hash or a name.
fn small(folder: &Path, twist: &str) -> PathBuf {
    let hash = |d: &[u8]| Sha256::digest(d).iter().map(|b| format!("{b:02x}")).collect::<String>();
    let one = stored(b"FASTlicence");
    let sha = if twist == "hash" { hash(b"other") } else { hash(b"FAST") };
    let file = if twist == "name" { "../Fast.ttf" } else { "Fast.ttf" };
    let index = format!(
        r#"{{"families":[
        {{"name":"Fast Lane","category":["sans serif"],"tags":{{"futuristic":90,"techno":80}},"scripts":["latin"],"designer":"","licence":"OFL-1.1","licence_file":"OFL.txt","licence_size":7,"axes":{{"wght":[100,900]}},"files":[{{"file":"{file}","style":"normal","weight":400,"size":4,"sha256":"{sha}"}}],"at":0,"packed":{}}},
        {{"name":"Old Book","category":["serif"],"tags":{{"calm":90}},"scripts":["latin","greek"],"designer":"","licence":"OFL-1.1","licence_file":"OFL.txt","axes":{{}},"files":[{{"file":"Old.ttf","style":"normal","weight":400,"size":4}}],"at":null}},
        {{"name":"Plain Text","category":["serif"],"tags":{{"calm":60}},"scripts":["latin"],"designer":"","licence":"OFL-1.1","licence_file":"OFL.txt","axes":{{}},"files":[{{"file":"P.ttf","style":"normal","weight":400,"size":4}}],"at":0}}]}}"#,
        one.len()
    );
    let head = stored(index.as_bytes());
    let path = folder.join(FILE);
    let mut out = File::create(&path).unwrap();
    out.write_all(MAGIC).unwrap();
    out.write_all(&(head.len() as u32).to_le_bytes()).unwrap();
    out.write_all(&head).unwrap();
    out.write_all(&one).unwrap();
    path
}

#[test]
fn a_family_comes_out_as_it_went_in() {
    let dir = tempfile::tempdir().unwrap();
    let pack = Pack::open(&small(dir.path(), "")).unwrap();
    let f = pack.family("fast-lane").expect("found however it is written");
    let taken = pack.take(f).unwrap();
    assert_eq!(taken.files, [("Fast.ttf".to_string(), b"FAST".to_vec())]);
    assert_eq!(taken.licence, ("OFL.txt".to_string(), b"licence".to_vec()));
    assert!(pack.take(pack.family("Old Book").unwrap()).is_err(), "only named");
}

#[test]
fn a_spoilt_pack_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let pack = Pack::open(&small(dir.path(), "hash")).unwrap();
    assert!(pack.take(&pack.families[0]).is_err(), "another file than the index says");
    assert!(Pack::open(&small(dir.path(), "name")).is_err(), "a file outside the folder");
    std::fs::write(dir.path().join("x"), b"something else").unwrap();
    assert!(Pack::open(&dir.path().join("x")).is_err());
}

#[test]
fn words_lead_to_fonts() {
    let dir = tempfile::tempdir().unwrap();
    let pack = Pack::open(&small(dir.path(), "")).unwrap();
    let names = |w: &str| {
        let (all, none) = find::find(&pack, w, 5);
        (all.iter().map(|f| f.name.clone()).collect::<Vec<_>>(), none)
    };
    assert_eq!(names("bold racing font"), (vec!["Fast Lane".into()], vec![]));
    assert_eq!(
        names("serif").0,
        ["Plain Text"],
        "sans serif is not serif; what is not here is not offered"
    );
    assert_eq!(names("racing flurb"), (vec!["Fast Lane".into()], vec!["flurb".into()]));
    assert_eq!(names("flurb"), (vec![], vec!["flurb".into()]));
    assert_eq!(
        ["Bold, racing", "thin serif", "racing"].map(find::weight),
        [Some(800), Some(300), None]
    );
}

/// The real pack: every family opens, matches its hash, and writes letters.
#[test]
#[ignore = "needs the built pack: BHIPPI_FONTS"]
fn every_family_of_the_real_pack_writes() {
    let pack = Pack::own().expect("BHIPPI_FONTS names the pack");
    let here: Vec<&Family> = pack.families.iter().filter(|f| f.is_here()).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let bad = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| {
                while let Some(f) =
                    here.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                {
                    let said = match pack.take(f) {
                        Err(e) => Some(e.to_string()),
                        Ok(t) => t.files.iter().find_map(|(name, data)| {
                            let w = draw::line(data, 400, "Aa1", [90, 40]);
                            match w {
                                None => Some(format!("{name} is no font")),
                                Some(w) if w.ink.iter().all(|v| *v == 0) => {
                                    Some(format!("{name} is blank"))
                                }
                                _ => None,
                            }
                        }),
                    };
                    if let Some(e) = said {
                        bad.lock().unwrap().push(format!("{}: {e}", f.name));
                    }
                }
            });
        }
    });
    let bad = bad.into_inner().unwrap();
    println!("{} families, {} with a fault: {bad:#?}", here.len(), bad.len());
    assert!(here.len() > 1_900);
    assert!(bad.iter().all(|b| b.starts_with("Adobe Blank")), "it alone is blank on purpose");
}
