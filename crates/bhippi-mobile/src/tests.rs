use crate::*;

fn pixel() -> &'static DeviceSpec {
    find("pixel-8").unwrap()
}

fn running() -> FakeDevice {
    let mut device = FakeDevice::new(pixel().clone());
    device.start();
    device
}

fn tap(device: &mut FakeDevice, (x, y): (i32, i32)) {
    device.input(Input::Down { x, y });
    device.input(Input::Up { x, y });
}

/// Frames until the screen goes still (bounded, so a bug cannot hang).
fn drain(device: &mut FakeDevice) -> usize {
    (0..100).take_while(|_| device.frame().is_some()).count()
}

#[test]
fn the_catalogue_is_sane() {
    let mut ids: Vec<_> = catalog().iter().map(|d| d.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), catalog().len(), "ids are unique");
    assert!(catalog().len() >= 80, "every current model");
    for d in catalog() {
        let id = d.id;
        assert!(id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'));
        assert!(!d.name.is_empty() && !d.maker.is_empty(), "{id}");
        assert!(d.width > 0 && d.height >= d.width, "{id}: portrait sizes");
        assert!((1. ..=4.).contains(&d.pixel_ratio), "{id}");
        assert!(d.corner_radius * 2 < d.width, "{id}");
        // The layout size agrees with the pixels and the ratio.
        let (pw, ph) = d.points();
        assert!((pw as f32 * d.pixel_ratio - d.width as f32).abs() <= d.pixel_ratio, "{id}");
        assert!((ph as f32 * d.pixel_ratio - d.height as f32).abs() <= d.pixel_ratio * 1.5, "{id}");
        // The system's bars leave most of the screen.
        assert!(d.safe_top + d.safe_bottom < ph / 4, "{id}");
        // Apple devices cannot run here; a swipe bar or a home button, never both.
        assert_eq!(d.preview_only(), d.system != System::Android, "{id}");
        assert_ne!(d.group(), Group::Custom, "{id}");
        assert_eq!(d.family == Family::Foldable, d.alt.is_some(), "{id}");
        // Every screen a model has: a believable size for its pixels (a
        // wrong ratio or diagonal shows up as an odd number of layout units
        // per inch), and overlays that stay on it, however it is held.
        for alt in [false, true] {
            for landscape in [false, true] {
                let s = d.screen(Layout { landscape, alt });
                let diagonal = ((s.width.pow(2) + s.height.pow(2)) as f32).sqrt();
                let units_per_inch = diagonal / s.inches / s.pixel_ratio;
                assert!((118. ..=200.).contains(&units_per_inch), "{id}: {units_per_inch}");
                assert_eq!(
                    s.width > s.height,
                    landscape != (alt_is_wide(d) && alt && d.alt.is_some()),
                    "{id}"
                );
                assert!(s.bezel.0 > 0. && s.bezel.1 > 0., "{id}");
                for shape in [s.cut(), s.indicator(), s.fold_line()].into_iter().flatten() {
                    assert!(shape.x >= 0. && shape.y >= 0., "{id}: {shape:?}");
                    assert!(shape.x + shape.w <= s.width as f32 + 0.01, "{id}: {shape:?}");
                    assert!(shape.y + shape.h <= s.height as f32 + 0.01, "{id}: {shape:?}");
                    assert!(shape.w > 0. && shape.h > 0., "{id}: {shape:?}");
                }
            }
        }
    }
    assert_eq!(pixel().points(), (411, 914));
    assert_eq!(find("iphone-13-mini").unwrap().points(), (375, 812));
    assert!(find("no-such-phone").is_none());
    // Every section of the picker has something in it.
    for group in Group::ALL {
        let filled = catalog().iter().any(|d| d.group() == group);
        assert_eq!(filled, group != Group::Custom, "{}", group.label());
    }
}

/// Whether a model's other screen is wider than tall when upright.
fn alt_is_wide(d: &DeviceSpec) -> bool {
    d.alt.is_some_and(|a| a.width > a.height)
}

#[test]
fn a_screen_follows_how_the_device_is_held() {
    let upright = pixel().screen(Layout::default());
    assert_eq!((upright.width, upright.height), (1080, 2400));
    let cut = upright.cut().expect("a camera hole");
    assert!((cut.x + cut.w / 2. - 540.).abs() < 0.01, "centred at the top");
    assert!(cut.y < 100. && !cut.attached);
    assert!(upright.indicator().is_none() && upright.fold_line().is_none());
    assert!(!upright.home_button);

    // Turned, the top is on the left: the hole moves there.
    let turned = pixel().screen(Layout { landscape: true, alt: false });
    assert_eq!((turned.width, turned.height), (2400, 1080));
    assert_eq!(turned.points(), (914, 411));
    let cut = turned.cut().unwrap();
    assert!(cut.x < 100. && (cut.y + cut.h / 2. - 540.).abs() < 0.01);
    assert_eq!(turned.bezel, (upright.bezel.1, upright.bezel.0));

    // An iPhone: a notch grown from the edge, and a swipe bar that stays
    // along the bottom whichever way the phone is turned.
    let iphone = find("iphone-14").unwrap();
    let s = iphone.screen(Layout::default());
    assert!(s.cut().unwrap().attached && s.cut().unwrap().y == 0.);
    let bar = s.indicator().unwrap();
    assert!(bar.y > s.height as f32 * 0.95);
    let s = iphone.screen(Layout { landscape: true, alt: false });
    assert_eq!(s.cut().unwrap().x, 0.);
    let bar = s.indicator().unwrap();
    assert!(bar.y > s.height as f32 * 0.9 && bar.w > bar.h);
    // The old shape with a button: thick ends, no bar.
    let se = find("iphone-se-3").unwrap().screen(Layout::default());
    assert!(se.home_button && se.indicator().is_none() && se.cut().is_none());
    assert!(se.bezel.1 > se.bezel.0 * 3.);

    // A foldable's inner screen, with its fold down the middle.
    let fold = find("pixel-fold").unwrap();
    assert_eq!(fold.alt_label(), Some("Unfold"));
    let open = fold.screen(Layout { landscape: false, alt: true });
    assert_eq!((open.width, open.height), (2208, 1840));
    let line = open.fold_line().unwrap();
    assert!((line.x + line.w / 2. - 1104.).abs() < 0.01 && line.h == 1840.);
    let line = fold.screen(Layout { landscape: true, alt: true }).fold_line().unwrap();
    assert!((line.y + line.h / 2. - 1104.).abs() < 0.01 && line.w == 1840.);
    // A model with one screen ignores the request for the other.
    assert_eq!(pixel().screen(Layout { landscape: false, alt: true }), upright);
    assert_eq!(pixel().alt_label(), None);
}

#[test]
fn the_test_device_turns_and_unfolds() {
    let mut host = MobileHost::fake(find("pixel-fold").unwrap().clone());
    host.start();
    assert_eq!((host.frame().unwrap().width, host.frame().is_none()), (1080, true));
    host.set_view_size(540, 1046);
    host.set_layout(Layout { landscape: true, alt: false });
    let frame = host.frame().expect("turning redraws");
    assert_eq!((frame.width, frame.height), (2092, 1080), "the old view size is dropped");
    assert_eq!(host.screen().width, 2092);
    host.set_layout(Layout { landscape: true, alt: false });
    assert!(host.frame().is_none(), "the same layout changes nothing");
    host.set_layout(Layout { landscape: false, alt: true });
    let frame = host.frame().unwrap();
    assert_eq!((frame.width, frame.height), (2208, 1840));
    // A tap lands on the tile under it in the new shape.
    let mut device = FakeDevice::new(pixel().clone());
    device.start();
    device.set_layout(Layout { landscape: true, alt: false });
    let (x, y) = device.tile_centre(11);
    assert!(x > 1200 && y < 1080, "the last tile is on the right ({x}, {y})");
    tap(&mut device, (x, y));
    assert!(device.tiles()[11]);
    // Another model starts upright again.
    host.select_fake(pixel().clone());
    assert_eq!(host.layout(), Layout::default());
}

#[test]
fn custom_sizes_and_search() {
    let custom = DeviceSpec::custom(800, 1280, 2.).expect("in range");
    assert_eq!((custom.id, custom.points()), ("custom", (400, 640)));
    assert_eq!((custom.family, custom.group()), (Family::Phone, Group::Custom));
    assert_eq!(DeviceSpec::custom(1600, 2560, 2.).unwrap().family, Family::Tablet);
    assert!(DeviceSpec::custom(CUSTOM_MIN - 1, 1280, 2.).is_none());
    assert!(DeviceSpec::custom(800, CUSTOM_MAX + 1, 2.).is_none());
    assert!(DeviceSpec::custom(800, 1280, 0.5).is_none());
    assert!(DeviceSpec::custom(800, 1280, f32::NAN).is_none());
    // A wide custom size is allowed (a kiosk, a car screen).
    assert!(DeviceSpec::custom(1920, 1080, 1.).is_some());

    assert_eq!(search("").len(), catalog().len());
    assert_eq!(search("   ").len(), catalog().len());
    let ids = |q: &str| search(q).iter().map(|d| d.id).collect::<Vec<_>>();
    assert_eq!(ids("pixel 8"), ["pixel-8", "pixel-8-pro"]);
    assert_eq!(ids("duo"), ["iphone-duo"]);
    assert!(ids("PRO max").len() >= 8 && ids("PRO max").iter().all(|id| id.ends_with("-pro-max")));
    assert!(ids("samsung").iter().all(|id| id.starts_with("galaxy")));
    assert!(ids("fold").len() >= 12, "phones that fold, and those named Fold");
    assert!(ids("ipad").len() >= 6 && ids("ipad").iter().all(|id| id.starts_with("ipad")));
    assert!(ids("nokia 3310").is_empty());
    assert_eq!(find("pixel-8").unwrap().summary(), "6.2″ · 1080 × 2400");
}

#[test]
fn a_device_that_is_off_shows_and_takes_nothing() {
    let mut device = FakeDevice::new(pixel().clone());
    assert_eq!(device.state(), DeviceState::Off);
    assert!(device.frame().is_none());
    let centre = device.tile_centre(0);
    tap(&mut device, centre);
    assert!(device.tiles().iter().all(|on| !on));
    assert!(device.frame().is_none());
}

#[test]
fn a_still_screen_makes_one_frame_then_none() {
    let mut device = running();
    let first = device.frame().expect("the first picture");
    assert_eq!((first.width, first.height), (1080, 2400));
    assert_eq!(first.bgra.len(), 1080 * 2400 * 4);
    assert_eq!(first.seq, 1);
    assert!(device.frame().is_none(), "nothing changed");
    assert!(device.frame().is_none());
}

#[test]
fn frames_come_at_the_size_shown() {
    let mut device = running();
    device.set_view_size(270, 600);
    let frame = device.frame().unwrap();
    assert_eq!((frame.width, frame.height), (270, 600));
    assert_eq!(frame.bgra.len(), 270 * 600 * 4);
    // Asking for the same size again changes nothing.
    device.set_view_size(270, 600);
    assert!(device.frame().is_none());
    // Never larger than the device itself.
    device.set_view_size(5000, 9000);
    let frame = device.frame().unwrap();
    assert_eq!((frame.width, frame.height), (1080, 2400));
}

#[test]
fn a_tap_turns_a_tile_on_and_the_picture_shows_it() {
    let mut device = running();
    let before = device.frame().unwrap();
    let (x, y) = device.tile_centre(4);
    tap(&mut device, (x, y));
    assert!(device.tiles()[4]);
    assert_eq!(device.tiles().iter().filter(|on| **on).count(), 1);
    // The ripple plays out over several frames, then the screen is still.
    let frames = drain(&mut device);
    assert!(frames > 3, "the ripple animates ({frames} frames)");
    assert!(device.frame().is_none());
    let at = |frame: &Frame, x: i32, y: i32| {
        let i = (y as usize * frame.width as usize + x as usize) * 4;
        [frame.bgra[i], frame.bgra[i + 1], frame.bgra[i + 2]]
    };
    // Typing nothing redraws the now still screen.
    device.input(Input::Text(String::new()));
    let after = device.frame().unwrap();
    assert_ne!(at(&before, x, y), at(&after, x, y), "the tile changed colour");
    assert_eq!(at(&after, x, y), [90, 200, 40]);
}

#[test]
fn back_undoes_the_last_tap_and_home_clears() {
    let mut device = running();
    let (a, b) = (device.tile_centre(1), device.tile_centre(7));
    tap(&mut device, a);
    tap(&mut device, b);
    device.input(Input::Key(Key::Back));
    assert!(device.tiles()[1] && !device.tiles()[7]);
    tap(&mut device, b);
    device.input(Input::Key(Key::Home));
    assert!(device.tiles().iter().all(|on| !on));
    // Tapping a lit tile turns it off again.
    tap(&mut device, a);
    tap(&mut device, a);
    assert!(!device.tiles()[1]);
}

#[test]
fn a_drag_counts_where_the_finger_lifts() {
    let mut device = running();
    let (from, to) = (device.tile_centre(0), device.tile_centre(11));
    device.input(Input::Down { x: from.0, y: from.1 });
    device.input(Input::Move { x: to.0, y: to.1 });
    device.input(Input::Up { x: to.0, y: to.1 });
    assert!(!device.tiles()[0] && device.tiles()[11]);
}

#[test]
fn the_host_ignores_input_while_off_and_keeps_power_across_models() {
    let mut host = MobileHost::fake(pixel().clone());
    host.input(Input::Text("hello".into()));
    assert!(host.frame().is_none());
    host.start();
    assert_eq!(host.state(), DeviceState::Running);
    assert!(host.frame().is_some());
    host.select_fake(find("tablet-10").unwrap().clone());
    assert_eq!(host.spec().id, "tablet-10");
    assert_eq!(host.state(), DeviceState::Running, "still on after switching model");
    let frame = host.frame().unwrap();
    assert_eq!((frame.width, frame.height), (1200, 1920));
    host.stop();
    assert_eq!(host.state(), DeviceState::Off);
}

#[test]
fn the_screen_fits_the_area_and_keeps_its_shape() {
    let area = Rect { x: 100., y: 50., w: 400., h: 800. };
    let fit = Fit::new(area, (1080, 2400), (40., 40.), 16., None);
    assert!(fit.body.x >= area.x + 16. - 0.01 && fit.body.y >= area.y + 16. - 0.01);
    assert!(fit.body.x + fit.body.w <= area.x + area.w - 16. + 0.01);
    assert!(fit.body.y + fit.body.h <= area.y + area.h - 16. + 0.01);
    assert!((fit.screen.w / fit.screen.h - 1080. / 2400.).abs() < 1e-4);
    // Centred both ways.
    assert!((fit.body.x + fit.body.w / 2. - 300.).abs() < 0.01);
    assert!((fit.body.y + fit.body.h / 2. - 450.).abs() < 0.01);
    // A zoom below the fit is used; one above it is capped.
    let small = Fit::new(area, (1080, 2400), (40., 40.), 16., Some(0.1));
    assert!((small.scale - 0.1).abs() < 1e-6);
    let capped = Fit::new(area, (1080, 2400), (40., 40.), 16., Some(9.));
    assert!((capped.scale - fit.scale).abs() < 1e-6);
    // A tiny area never divides by zero or goes negative.
    let tiny = Fit::new(Rect { x: 0., y: 0., w: 4., h: 4. }, (1080, 2400), (40., 40.), 16., None);
    assert!(tiny.scale > 0. && tiny.screen.w > 0.);
}

#[test]
fn pane_positions_map_to_device_pixels() {
    let area = Rect { x: 0., y: 0., w: 604., h: 1264. };
    let fit = Fit::new(area, (1080, 2400), (0., 0.), 32., None);
    assert!((fit.scale - 0.5).abs() < 1e-6);
    let s = fit.screen;
    assert_eq!(fit.to_device(s.x, s.y), Some((0, 0)));
    assert_eq!(fit.to_device(s.x + s.w - 0.01, s.y + s.h - 0.01), Some((1079, 2399)));
    assert_eq!(fit.to_device(s.x + 270., s.y + 600.), Some((540, 1200)));
    assert_eq!(fit.to_device(s.x - 1., s.y + 10.), None);
    assert_eq!(fit.to_device(s.x + 10., s.y + s.h), None);
    // A drag that leaves the screen stays at the edge.
    assert_eq!(fit.to_device_clamped(s.x - 500., s.y + 600.), (0, 1200));
    assert_eq!(fit.to_device_clamped(s.x + 9999., s.y + 9999.), (1079, 2399));
    // At 150% display scaling the stream is asked for 1.5 times the size.
    assert_eq!(fit.view_pixels(1.5), (810, 1800));
}

#[test]
fn uneven_bezels_and_shapes_over_the_screen() {
    // A phone with thick ends: the screen sits lower than it sits in.
    let area = Rect { x: 0., y: 0., w: 1000., h: 1000. };
    let fit = Fit::new(area, (750, 1334), (45., 210.), 0., None);
    assert!((fit.screen.x - fit.body.x - 45. * fit.scale).abs() < 1e-3);
    assert!((fit.screen.y - fit.body.y - 210. * fit.scale).abs() < 1e-3);
    assert!((fit.body.h - 1000.).abs() < 1e-3, "the height is what limits it");
    // A shape in device pixels lands at the same scale.
    let r = fit.place(100., 200., 50., 10.);
    assert!((r.x - (fit.screen.x + 100. * fit.scale)).abs() < 1e-3);
    assert!((r.y - (fit.screen.y + 200. * fit.scale)).abs() < 1e-3);
    assert!((r.w - 50. * fit.scale).abs() < 1e-3 && (r.h - 10. * fit.scale).abs() < 1e-3);
}

#[test]
fn a_screen_dump_becomes_short_lines_with_refs() {
    let xml = r#"<?xml version='1.0' encoding='UTF-8' standalone='yes' ?><hierarchy rotation="0">
<node index="0" text="" resource-id="" class="android.widget.FrameLayout" package="com.example" content-desc="" checkable="false" checked="false" clickable="false" enabled="true" focusable="false" focused="false" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[0,0][1080,2400]">
<node index="0" text="Sign in &amp; go" resource-id="com.example:id/sign_in" class="android.widget.Button" package="com.example" content-desc="" checkable="false" checked="false" clickable="true" enabled="true" focusable="true" focused="false" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[100,200][500,320]" />
<node index="1" text="hunter2" resource-id="com.example:id/pass" class="android.widget.EditText" package="com.example" content-desc="" checkable="false" checked="false" clickable="true" enabled="true" focusable="true" focused="true" scrollable="false" long-clickable="true" password="true" selected="false" bounds="[100,400][980,520]" />
<node index="2" text="" resource-id="" class="android.widget.ImageView" package="com.example" content-desc="Profile &quot;photo&quot;&#10;of you" checkable="false" checked="false" clickable="false" enabled="true" focusable="false" focused="false" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[900,60][1020,180]" />
<node index="3" text="" resource-id="com.example:id/list" class="androidx.recyclerview.widget.RecyclerView" package="com.example" content-desc="" checkable="false" checked="false" clickable="false" enabled="false" focusable="true" focused="false" scrollable="true" long-clickable="false" password="false" selected="false" bounds="[0,600][1080,2400]" />
<node index="4" text="Hidden" resource-id="" class="android.widget.TextView" package="com.example" content-desc="" checkable="false" checked="true" clickable="false" enabled="true" focusable="false" focused="false" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[0,0][0,0]" />
</node></hierarchy>UI hierchary dumped to: /dev/tty"#;
    let nodes = parse_dump(xml);
    // The bare frame and the zero-size text are left out.
    assert_eq!(nodes.len(), 4);
    assert_eq!(nodes[0].text, "Sign in & go");
    assert_eq!((nodes[0].class.as_str(), nodes[0].id.as_str()), ("Button", "sign_in"));
    assert_eq!(nodes[0].bounds, (100, 200, 500, 320));
    assert_eq!(nodes[0].centre(), (300, 260));
    // What is typed into a password box is never passed on.
    assert!(nodes[1].password && nodes[1].text.is_empty());
    assert_eq!(nodes[2].label, "Profile \"photo\" of you");

    let lines: Vec<String> = render_ui(&nodes, 0.5).lines().map(str::to_string).collect();
    assert_eq!(lines[0], "[1] Button \"Sign in & go\" @150,130 clickable");
    assert_eq!(lines[1], "[2] EditText #pass @270,230 clickable focused password");
    assert_eq!(lines[2], "[3] ImageView \"Profile \"photo\" of you\" @480,60");
    assert_eq!(lines[3], "[4] RecyclerView #list @270,750 scrollable disabled");
    assert!(!lines.join("\n").contains("hunter2"));
    // Broken or empty input gives nothing, without a panic.
    assert!(parse_dump("").is_empty());
    assert!(parse_dump("<node text=\"cut off").is_empty());
    assert!(parse_dump("<node bounds=\"[1,2][x,y]\" text=\"odd\" />").is_empty());
    assert_eq!(render_ui(&[], 1.), "Nothing readable is on the screen.");
    // A very long screen is cut, and says so.
    let many = vec![nodes[0].clone(); 200];
    let said = render_ui(&many, 1.);
    assert_eq!(said.lines().count(), 151);
    assert!(said.ends_with("… and 50 more."));
}

#[test]
fn app_ids_cannot_carry_commands() {
    for good in ["com.example.app", "org.mozilla.firefox", "a.b_c.D9"] {
        assert!(crate::adb::package_is_safe(good), "{good}");
    }
    for bad in
        ["", "settings", "com.example; rm -rf /", "com.example app", "com.$(id)", "a.b'c", "a.b|c"]
    {
        assert!(!crate::adb::package_is_safe(bad), "{bad}");
    }
}

#[test]
fn typed_text_is_quoted_for_the_device() {
    assert_eq!(crate::adb::quoted("hello"), "'hello'");
    assert_eq!(crate::adb::quoted("two words"), "'two%swords'");
    // Nothing in the text can end the quotes and run as a command.
    assert_eq!(crate::adb::quoted("it's; rm -rf /"), "'it'\\''s;%srm%s-rf%s/'");
    assert_eq!(crate::adb::quoted("$(id) `id`"), "'$(id)%s`id`'");
    assert!(typeable("Hello, world! 123\nnext line"));
    assert!(!typeable("naïve") && !typeable("tab\there") && !typeable("日本"));
}

#[test]
fn the_test_device_answers_agents_too() {
    let mut host = MobileHost::fake(pixel().clone());
    assert!(host.ui().is_err() && host.screenshot(600).is_err(), "off: nothing to read");
    host.start();
    let nodes = host.ui().unwrap();
    assert_eq!(nodes.len(), 12);
    assert!(nodes.iter().all(|n| n.clickable && !n.checked));
    let shot = host.screenshot(600).unwrap().recv().unwrap().unwrap();
    assert_eq!((shot.width, shot.height), (270, 600));
    assert_eq!(&shot.png[..4], b"\x89PNG");
    // Taking a picture for an agent does not change what the pane is shown.
    host.set_view_size(540, 1200);
    let _ = host.frame();
    let _ = host.screenshot(300).unwrap().recv().unwrap().unwrap();
    host.input(Input::Text("x".into()));
    let frame = host.frame().unwrap();
    assert_eq!((frame.width, frame.height), (540, 1200));
    assert!(host.serial().is_none(), "not a real Android device");
}

/// An empty folder of this test's own.
fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("bhippi-mobile-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn projects_are_recognised_and_know_their_commands() {
    let dir = scratch("projects");
    let make = |name: &str, files: &[(&str, &str)]| {
        let root = dir.join(name);
        for (file, text) in files {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        root
    };
    let lines = |project: &Project| -> Vec<String> {
        project.steps("emulator-5554").iter().map(Step::line).collect()
    };

    let expo = detect(&make(
        "expo",
        &[("package.json", r#"{"dependencies":{"expo":"~52.0.0","react-native":"0.76"}}"#)],
    ))
    .unwrap();
    assert_eq!((expo.kind, expo.manager, expo.installed), (ProjectKind::Expo, Manager::Npm, false));
    assert_eq!(lines(&expo), ["npm install", "npx expo start --android"]);
    assert!(
        !expo.kind.needs_java() && expo.is_ready("Android Bundled 5236ms index.js (715 modules)")
    );

    // Inside a folder that is not a project itself, beside a game.
    let around = make(
        "around",
        &[
            ("game.json", "{}"),
            ("site/package.json", r#"{"scripts":{"dev":"vite"}}"#),
            ("phone/package.json", r#"{"dependencies":{"expo":"~52.0.0"}}"#),
        ],
    );
    assert!(detect(&around).is_none());
    let inside = crate::project::project_in(&around).unwrap();
    assert_eq!((inside.kind, &inside.dir), (ProjectKind::Expo, &around.join("phone")));
    assert!(inside.is_phone_app());
    assert!(!detect(&around.join("site")).unwrap().is_phone_app());

    let web = detect(&make(
        "web",
        &[
            ("package.json", r#"{"scripts":{"dev":"vite","start":"x"}}"#),
            ("pnpm-lock.yaml", ""),
            ("node_modules/.keep", ""),
        ],
    ))
    .unwrap();
    assert_eq!((web.kind, web.manager, web.installed), (ProjectKind::Web, Manager::Pnpm, true));
    assert_eq!(lines(&web), ["pnpm run dev"]);
    assert!(web.steps("x")[0].stays);

    let gradle = "android {\n defaultConfig {\n  applicationId = \"com.example.shop\"\n }\n}";
    let native =
        detect(&make("native", &[("settings.gradle.kts", ""), ("app/build.gradle.kts", gradle)]))
            .unwrap();
    assert_eq!(native.kind, ProjectKind::NativeAndroid);
    assert_eq!(native.app_id.as_deref(), Some("com.example.shop"));
    assert_eq!(lines(&native).len(), 1);
    assert!(lines(&native)[0].ends_with("installDebug") && native.kind.needs_java());

    let flutter =
        detect(&make("flutter", &[("pubspec.yaml", "name: app"), ("package.json", "{}")])).unwrap();
    assert_eq!(lines(&flutter), ["flutter run -d emulator-5554"]);
    assert!(flutter.kind.needs_flutter() && !flutter.kind.needs_node());

    let rn = detect(&make(
        "rn",
        &[
            ("package.json", r#"{"dependencies":{"react-native":"0.76"}}"#),
            ("android/build.gradle", ""),
            ("yarn.lock", ""),
            ("node_modules/x", ""),
        ],
    ))
    .unwrap();
    assert_eq!(rn.kind, ProjectKind::ReactNative);
    assert_eq!(
        lines(&rn),
        ["yarn react-native start", "yarn react-native run-android --no-packager"]
    );

    let cap = detect(&make(
        "cap",
        &[
            ("package.json", r#"{"scripts":{"dev":"vite"}}"#),
            ("capacitor.config.ts", ""),
            ("node_modules/x", ""),
        ],
    ))
    .unwrap();
    assert_eq!(
        lines(&cap),
        ["npx cap add android", "npx cap run android --target emulator-5554"],
        "the Android side is added the first time"
    );
    std::fs::create_dir_all(cap.dir.join("android")).unwrap();
    assert_eq!(lines(&cap), ["npx cap run android --target emulator-5554"]);

    // Release builds: the store's file, made in the right folder.
    let release = |project: &Project| -> Vec<String> {
        project
            .release_steps()
            .unwrap()
            .iter()
            .map(|s| format!("{}{}", if s.dir.is_empty() { "" } else { "android> " }, s.line()))
            .collect()
    };
    assert!(release(&native)[0].ends_with("bundleRelease"));
    assert!(release(&rn)[0].starts_with("android> ") && release(&rn)[0].ends_with("bundleRelease"));
    assert_eq!(release(&flutter), ["flutter build appbundle"]);
    assert_eq!(release(&cap).len(), 2);
    assert_eq!(release(&web), ["pnpm run build"]);
    assert!(expo.release_steps().unwrap_err().contains("EAS"));
    assert!(native.release_outputs().is_empty(), "nothing built yet");
    let bundle = native.dir.join("app/build/outputs/bundle/release");
    std::fs::create_dir_all(&bundle).unwrap();
    std::fs::write(bundle.join("app-release.aab"), b"").unwrap();
    assert_eq!(native.release_outputs(), [bundle.join("app-release.aab")]);

    // Not a mobile project: nothing to run.
    assert!(detect(&make("rust", &[("Cargo.toml", "")])).is_none());
    assert!(detect(&make("lib", &[("package.json", r#"{"scripts":{"test":"x"}}"#)])).is_none());
    assert!(detect(&make("broken", &[("package.json", "{ not json")])).is_none());
    assert!(detect(&dir.join("missing")).is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn output_lines_are_cleaned_and_addresses_found() {
    let coloured = "\u{1b}[32m  ->\u{1b}[39m  Local: \u{1b}[1mhttp://localhost:5173/\u{1b}[22m\r";
    assert_eq!(plain(coloured), "  ->  Local: http://localhost:5173/");
    assert_eq!(plain("\u{1b}]0;title\u{7}done"), "done");
    let found = |line: &str| local_url(line);
    assert_eq!(
        found("  Local:   http://localhost:5173/"),
        Some(("http://localhost:5173/".into(), 5173))
    );
    assert_eq!(
        found("Server at http://127.0.0.1:3000"),
        Some(("http://localhost:3000/".into(), 3000))
    );
    assert_eq!(
        found("ready on http://0.0.0.0:8080/app?x=1 now"),
        Some(("http://localhost:8080/app?x=1".into(), 8080))
    );
    assert_eq!(found("see https://example.com:443/"), None);
    assert_eq!(found("http://localhost:notaport"), None);
}

#[test]
fn a_run_whose_command_fails_says_so() {
    let dir = scratch("run");
    std::fs::write(dir.join("settings.gradle"), "").unwrap();
    let project = detect(&dir).unwrap();
    let env = RunEnv {
        sdk_root: Some(dir.join("sdk")),
        adb: Some(Adb { exe: dir.join("no-adb"), serial: "emulator-5554".into() }),
        java_home: None,
        tools: Vec::new(),
        show: None,
        fetch: None,
    };
    // There is no gradlew in the folder: the first step cannot succeed.
    let run = Run::start(project, env);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while matches!(run.state(), RunState::Working(_)) && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    match run.state() {
        RunState::Failed(why) => assert!(why.contains("Building and installing"), "{why}"),
        other => panic!("expected a failure, got {other:?}"),
    }
    assert!(run.tail(50)[0].starts_with("> "), "the command is the first line");
    assert!(run.url().is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn every_body_has_a_frame_and_buttons_that_fit_its_sides() {
    for d in catalog() {
        let look = d.look();
        assert!((0. ..=1.).contains(&look.gloss) && (0.1..=0.9).contains(&look.band), "{}", d.id);
        assert!(!look.buttons.is_empty(), "{}", d.id);
        for button in look.buttons {
            assert!(button.at > 0. && button.len > 0. && button.at + button.len < 1., "{}", d.id);
        }
        // Buttons on one side do not overlap.
        for side in [Side::Left, Side::Right, Side::Top] {
            let mut on: Vec<_> = look.buttons.iter().filter(|b| b.side == side).collect();
            on.sort_by(|a, b| a.at.total_cmp(&b.at));
            for pair in on.windows(2) {
                assert!(pair[0].at + pair[0].len < pair[1].at, "{}: {side:?}", d.id);
            }
        }
    }
    // The camera strip is on the 16 and later, not the 16e or the 15.
    let strips = |id: &str| find(id).unwrap().look().buttons.iter().filter(|b| b.flush).count();
    assert_eq!((strips("iphone-16-pro"), strips("iphone-16e"), strips("iphone-15")), (1, 0, 0));
    // A Pro iPhone's titanium is lighter than the plain model's aluminium.
    let frame = |id: &str| find(id).unwrap().look().frame[0];
    assert!(frame("iphone-16-pro") > frame("iphone-16"));
    // An iPad's power button is on its top edge.
    assert!(find("ipad-air-11").unwrap().look().buttons.iter().any(|b| b.side == Side::Top));
}

#[test]
fn connected_phones_are_read_from_adbs_list() {
    let said = "* daemon started successfully\nList of devices attached\n\
                R58N123ABC             device usb:1-2 product:pa3q model:SM_S928B device:e3q\n\
                emulator-5554          device product:sdk_gphone64 model:sdk_gphone64_x86_64\n\
                39021FDJH000AB         unauthorized usb:1-4\n\
                192.168.0.31:5555      offline\n\n";
    let found = crate::usb::parse_devices(said);
    assert_eq!(found.len(), 3, "the emulator is not a connected phone");
    assert_eq!((found[0].serial.as_str(), found[0].model.as_str()), ("R58N123ABC", "SM S928B"));
    assert!(found[0].allowed);
    // Not yet allowed on the phone's own screen: listed, but not usable.
    assert!(!found[1].allowed && found[1].model == "39021FDJH000AB");
    assert!(!found[2].allowed);
    assert!(crate::usb::parse_devices("").is_empty());

    let screen = crate::usb::parse_screen(
        "Physical size: 1440x3120\nOverride size: 1080x2340\n",
        "Physical density: 600\nOverride density: 450\n",
    );
    assert_eq!(screen, Some((1080, 2340, 2.8125)));
    assert_eq!(
        crate::usb::parse_screen("Physical size: 1080x2400", "Physical density: 420"),
        Some((1080, 2400, 2.625))
    );
    assert_eq!(crate::usb::parse_screen("no", "idea"), None);
    assert_eq!(crate::usb::key_code(Key::Back), 4);
}

#[test]
fn a_recording_of_the_test_phone_is_a_playable_gif() {
    let dir = scratch("gif");
    let file = dir.join("recording.gif");
    let mut device = running();
    device.set_view_size(270, 600);
    let mut recording = GifRecording::start(&file).unwrap();
    let mut pushed = 0;
    for index in [0usize, 4, 8] {
        let centre = device.tile_centre(index);
        tap(&mut device, centre);
        while let Some(frame) = device.frame() {
            recording.push(&frame);
            pushed += 1;
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
    }
    assert!(pushed > 10);
    let saved = recording.finish().unwrap();
    assert_eq!(saved, file);
    let bytes = std::fs::read(&file).unwrap();
    assert_eq!(&bytes[..6], b"GIF89a");
    // It has several pictures, fewer than were pushed (too-close ones are skipped).
    use image::AnimationDecoder as _;
    let decoder = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes)).unwrap();
    let frames = decoder.into_frames().collect_frames().unwrap();
    assert!(frames.len() >= 3 && frames.len() < pushed, "{} of {pushed}", frames.len());
    assert_eq!(frames[0].buffer().dimensions(), (270, 600));
    // A place that cannot be written fails with words.
    assert!(GifRecording::start(&dir.join("no/such/folder/x.gif")).is_err());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_systems_own_account_of_the_screen_is_read() {
    // What a Pixel 8 emulator said, shortened.
    let dump = "DisplayDeviceInfo{\"Built-in Screen\": 1080 x 2400, density 420, cutout DisplayCutout{insets=Rect(0, 132 - 0, 0) waterfall=Insets{left=0, top=0, right=0, bottom=0} boundingRect={Bounds=[Rect(0, 0 - 0, 0), Rect(479, 0 - 601, 132), Rect(0, 0 - 0, 0), Rect(0, 0 - 0, 0)]} cutoutPathParserInfo={CutoutPathParserInfo{displayWidth=1080 displayHeight=2400 density={2.625} cutoutSpec={m 576,65.75 a 36.25,36.25 0 0 0 -72.5,0 36.25,36.25 0 0 0 72.5,0 z @left} rotation={0}}} sideOverrides={}}, touch INTERNAL, roundedCorners RoundedCorners{[RoundedCorner{position=TopLeft, radius=104, center=Point(104, 104)}, RoundedCorner{position=TopRight, radius=104, center=Point(976, 104)}]}}";
    let shape = parse_shape(dump).unwrap();
    assert_eq!(shape.hole, Some((539.75, 65.75, 36.25)), "the camera, where Android has it");
    assert_eq!((shape.corner_radius, shape.inset_top), (Some(104), 132));
    // A screen with nothing cut out of it.
    let plain = "cutout DisplayCutout{insets=Rect(0, 0 - 0, 0) waterfall=Insets{left=0, top=0, right=0, bottom=0} boundingRect={Bounds=[Rect(0, 0 - 0, 0), Rect(0, 0 - 0, 0), Rect(0, 0 - 0, 0), Rect(0, 0 - 0, 0)]} cutoutPathParserInfo={CutoutPathParserInfo{cutoutSpec={}}}}, roundedCorners RoundedCorners{[RoundedCorner{position=TopLeft, radius=0, center=Point(0, 0)}]}";
    assert_eq!(
        parse_shape(plain),
        Some(SystemShape { hole: None, corner_radius: None, inset_top: 0 })
    );
    // A cut-out that is not a plain circle is drawn in the middle of its box.
    let notch = "cutout DisplayCutout{insets=Rect(0, 90 - 0, 0) boundingRect={Bounds=[Rect(0, 0 - 0, 0), Rect(400, 0 - 680, 90), Rect(0, 0 - 0, 0), Rect(0, 0 - 0, 0)]} cutoutSpec={M 0,0 L -140,0 L -100,90 L 100,90 L 140,0 Z}}";
    let (x, y, r) = parse_shape(notch).unwrap().hole.unwrap();
    assert_eq!((x, y), (540., 45.));
    assert!(r > 20. && r < 45.);
    assert!(parse_shape("no display here").is_none());

    // Which settings a model borrows.
    let names = |id: &str| shape_overlays(find(id).unwrap());
    assert_eq!(names("pixel-8"), ["pixel_8"]);
    assert_eq!(names("pixel-9-pro-xl"), ["pixel_9_pro_xl", "pixel_8_pro"]);
    assert_eq!(names("pixel-11-pro"), ["pixel_11_pro", "pixel_9_pro"]);
    assert_eq!(names("galaxy-s24"), ["pixel_8"], "as wide as a Pixel 8, camera in the middle");
    assert!(names("small-phone").is_empty() && names("galaxy-s24-ultra").is_empty());

    // The pane draws the camera where the system has it, turned with the phone.
    let mut screen = pixel().screen(Layout::default());
    screen.hole = shape.hole;
    let cut = screen.cut().unwrap();
    assert!(
        (cut.x + cut.w / 2. - 539.75).abs() < 0.01 && (cut.y + cut.h / 2. - 65.75).abs() < 0.01
    );
    let mut turned = pixel().screen(Layout { landscape: true, alt: false });
    turned.hole = shape.hole;
    let cut = turned.cut().unwrap();
    assert!((cut.x + cut.w / 2. - 65.75).abs() < 0.01, "on the left when turned");
    assert!((cut.y + cut.h / 2. - (1080. - 539.75)).abs() < 0.01);
}

#[test]
fn known_failures_say_what_to_do() {
    let hint = |text: &str| crate::run::failure_hint(&[text.to_string()]);
    assert!(
        hint("ninja: error: Stat(x.cpp.o): Filename longer than 260 characters")
            .unwrap()
            .contains("shorter path")
    );
    assert!(
        hint("[fatal] The Capacitor CLI requires NodeJS >=24.0.0").unwrap().contains("Node.js")
    );
    assert!(
        hint("Failure [INSTALL_FAILED_USER_RESTRICTED: Install canceled by user]")
            .unwrap()
            .contains("Install via USB")
    );
    assert!(hint("error: cannot find symbol").is_none());
}
