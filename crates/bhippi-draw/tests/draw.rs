//! G3.21 and G3.22: every command does what it says, pixel for pixel.

use std::sync::Arc;

use bhippi_draw::{COMMANDS, DrawDoc, Pic, Wanted, sheet, tiles};

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const NONE: [u8; 4] = [0; 4];

fn doc(text: &str) -> DrawDoc {
    DrawDoc::from_text(text, None).unwrap_or_else(|e| panic!("{e}"))
}

/// A picture as text: R, B, . for empty, ? for anything else.
fn look(p: &Pic) -> String {
    let rows: Vec<String> =
        p.px.chunks(p.w)
            .map(|r| {
                r.iter()
                    .map(|c| match *c {
                        RED => 'R',
                        BLUE => 'B',
                        [_, _, _, 0] => '.',
                        _ => '?',
                    })
                    .collect()
            })
            .collect();
    rows.join("/")
}

fn shown(text: &str) -> String {
    look(&doc(text).frame(0, 1.0))
}

#[test]
fn shapes_fill_exactly_their_pixels() {
    let c = "canvas size=[6, 4]\n";
    for (line, want) in [
        ("rect at=[1, 1] size=[3, 2] color=#f00", "....../.RRR../.RRR../......"),
        ("rect at=[0, 0] size=[6, 4] stroke=#f00 color=#00f", "RRRRRR/RBBBBR/RBBBBR/RRRRRR"),
        ("rect at=[1, 0] size=[4, 3] stroke=#f00", ".RRRR./.R..R./.RRRR./......"),
        ("line points=[0, 0, 3, 3] color=#f00", "R...../.R..../..R.../...R.."),
        ("line points=[0, 3, 5, 3] color=#f00", "....../....../....../RRRRRR"),
        ("ellipse center=[2, 2] radius=[2, 2] color=#f00", ".RR.../RRRR../RRRR../.RR..."),
        ("polygon points=[0, 0, 4, 0, 4, 4, 0, 4] color=#f00", "RRRR../RRRR../RRRR../RRRR.."),
        ("path d=\"M0 0H4V2H0Z\" color=#f00", "RRRR../RRRR../....../......"),
        ("path d=\"m1 1 h2 v2 h-2 z\" color=#f00", "....../.RR.../.RR.../......"),
        ("dots points=[0, 0, 5, 3] color=#f00", "R...../....../....../.....R"),
    ] {
        assert_eq!(shown(&format!("{c}{line}")), want, "{line}");
    }
}

#[test]
fn pixels_come_from_text_and_named_colours() {
    let text = "canvas size=[4, 2]\ncolor_define name=r color=#ff0000\ncolor_define name=b color=#0000ff\n\
                rect at=[0, 0] size=[4, 2] color=b\npixels at=[1, 0] rows=.r/_r";
    assert_eq!(shown(text), "BBRB/B.RB");
    let e = DrawDoc::from_text("canvas size=[4, 4]\npixels at=[0, 0] rows=rx", None).unwrap_err();
    assert_eq!((e.code, e.location.as_str()), ("unknown_colour", "step 2: pixels.rows"));
}

#[test]
fn pouring_outlining_and_moving() {
    let box_ = "canvas size=[5, 5]\nrect at=[1, 1] size=[3, 3] stroke=#f00\n";
    assert_eq!(shown(&format!("{box_}fill at=[2, 2] color=#00f")), "...../.RRR./.RBR./.RRR./.....");
    assert_eq!(shown(&format!("{box_}fill at=[0, 0] color=#00f")), "BBBBB/BRRRB/BR.RB/BRRRB/BBBBB");
    let dot = "canvas size=[5, 5]\ndots points=[2, 2] color=#f00\n";
    assert_eq!(shown(&format!("{dot}outline color=#00f")), "...../..B../.BRB./..B../.....");
    assert_eq!(
        shown(&format!("{dot}outline color=#00f corners=true")),
        "...../.BBB./.BRB./.BBB./....."
    );
    let l =
        "canvas size=[3, 3]\nline points=[0, 0, 0, 2] color=#f00\ndots points=[1, 0] color=#00f\n";
    assert_eq!(shown(&format!("{l}move by=[1, 1]")), ".../.RB/.R.");
    assert_eq!(shown(&format!("{l}move by=[-1, 0] wrap=true")), "B.R/..R/..R");
    assert_eq!(shown(&format!("{l}flip axis=x")), ".BR/..R/..R");
    assert_eq!(shown(&format!("{l}flip axis=y")), "R../R../RB.");
    assert_eq!(shown(&format!("{l}turn")), "RRR/..B/...");
    assert_eq!(shown(&format!("{l}symmetry")), "RBR/R.R/R.R");
    assert_eq!(shown(&format!("{l}recolor from=#f00 to=#00f")), "BB./B../B..");
    assert_eq!(shown(&format!("{l}clear")), ".../.../...");
}

/// The W3C formulas, worked out by hand.
#[test]
fn layers_blend_by_the_documented_formulas() {
    let two = |set: &str| {
        let d = doc(&format!(
            "canvas size=[1, 1]\nrect at=[0, 0] size=[1, 1] color=#804020\nlayer_add name=top\n\
             rect at=[0, 0] size=[1, 1] color=#4080ff\nlayer_set layer=top {set}"
        ));
        d.frame(0, 1.0).px[0]
    };
    assert_eq!(two("opacity=1"), [0x40, 0x80, 0xff, 255]);
    assert_eq!(two("opacity=0.5"), [96, 96, 144, 255]);
    assert_eq!(two("blend=multiply"), [32, 32, 32, 255]);
    assert_eq!(two("blend=screen"), [160, 160, 255, 255]);
    assert_eq!(two("blend=add"), [192, 192, 255, 255]);
    assert_eq!(two("visible=false"), [0x80, 0x40, 0x20, 255]);
    let half = doc("canvas size=[1, 1]\ndots points=[0, 0] color=#ff000080");
    assert_eq!(half.frame(0, 1.0).px[0], [255, 0, 0, 128]);
}

#[test]
fn frames_clips_and_the_sheet_agree_with_the_engine() {
    let d = doc("canvas size=[4, 4]\ndots points=[0, 0] color=#f00\nframe_add count=8 copy=0\n\
                 on frame=3\nclear\ndots points=[3, 3] color=#00f\nclip name=run from=1 to=4 fps=12");
    assert_eq!(d.frames(), 9);
    let s = sheet::sheet(&d, 1.0);
    assert_eq!((s.w, s.h), (32, 8));
    assert_eq!(s.get(8, 0), Some(RED), "frame 2");
    assert_eq!(s.get(12, 0), Some(NONE), "frame 3 was cleared");
    assert_eq!(s.get(15, 3), Some(BLUE));
    assert_eq!(s.get(0, 4), Some(RED), "frame 8 starts the second row");
    let i = sheet::info(&d, "assets/sprites/x.png");
    assert_eq!(i["grid"], serde_json::json!({ "columns": 8, "rows": 2 }));
    assert_eq!(i["sprite-animation"]["clips"]["run"]["cells"], serde_json::json!([1, 2, 3, 4]));
    // A removed frame takes the clip with it.
    let mut d = d;
    d.run("frame_remove frame=2").unwrap();
    assert_eq!((d.clips()[0].from, d.clips()[0].to), (1, 3));
    // Undo goes back through everything, past the kept steps too.
    let text = d.to_text();
    for k in 0..60 {
        d.run(&format!("dots points=[{}, 1] color=#00f", k % 4)).unwrap();
    }
    for _ in 0..60 {
        d.undo().unwrap();
    }
    assert_eq!(d.to_text(), text);
    assert_eq!(sheet::sheet(&d, 1.0), sheet::sheet(&doc(&text), 1.0));
}

#[test]
fn a_fade_in_pixels_uses_only_its_two_colours() {
    let d = doc("canvas size=[16, 16]\nrect at=[0, 0] size=[16, 16] color=#f00 to=#00f");
    let p = d.frame(0, 1.0);
    assert_eq!(p.colours().len(), 2);
    let reds = |y: usize| p.px[y * 16..y * 16 + 16].iter().filter(|c| **c == RED).count();
    assert_eq!((reds(0), reds(15)), (16, 0));
    assert!(reds(4) >= reds(8) && reds(8) >= reds(12), "it fades downwards");
}

#[test]
fn quantize_keeps_to_the_palette() {
    let loader = |_: &Wanted| {
        let mut p = Pic::new(8, 8);
        for (i, c) in p.px.iter_mut().enumerate() {
            *c = [(i * 4) as u8, 30, 200, if i % 8 == 7 { 60 } else { 255 }];
        }
        Ok(vec![p])
    };
    let text = "canvas size=[8, 8]\nimage file=a.png\nquantize colors=4";
    let d = DrawDoc::from_text(text, Some(Arc::new(loader))).unwrap();
    assert_eq!(d.palette().len(), 4);
    let p = d.frame(0, 1.0);
    assert!(p.px.iter().all(|c| *c == NONE || d.palette().contains(c)));
    assert_eq!(p.px.iter().filter(|c| **c == NONE).count(), 8, "faint pixels are emptied");
    assert!(sheet::facts(&d).1.is_empty());
    let off = doc("canvas size=[2, 2]\npalette colors=[#000, #fff]\ndots points=[0, 0] color=#f00");
    assert!(sheet::facts(&off).1[0].starts_with("off_palette: #ff0000"));
}

#[test]
fn sheets_from_outside_become_frames() {
    let loader = |w: &Wanted| {
        assert_eq!(w, &Wanted::Image { file: "run.png".into() });
        let mut p = Pic::new(6, 2);
        p.set(0, 0, RED);
        p.set(2, 0, BLUE);
        p.set(4, 1, RED);
        Ok(vec![p])
    };
    let text = "canvas size=[2, 2]\nimage file=run.png cells=[3, 1]";
    let d = DrawDoc::from_text(text, Some(Arc::new(loader))).unwrap();
    let frames: Vec<String> = (0..3).map(|f| look(&d.frame(f, 1.0))).collect();
    assert_eq!(frames, ["R./..", "B./..", "../R."]);
    let none = DrawDoc::from_text(text, None).unwrap_err();
    assert_eq!(none.code, "no_project");
}

#[test]
fn one_ground_gives_its_sixteen_tiles() {
    let d = doc(
        "canvas size=[16, 16]\nrect at=[0, 0] size=[4, 4] color=#f00\nlayer_add name=grass\n\
                 rect at=[0, 0] size=[4, 1] color=#00f\nlayer_add name=tiles\nautotile base=main edge=grass",
    );
    let p = d.frame(0, 1.0);
    let tile = |n: usize| look(&p.cut(((n % 4) * 4) as i32, ((n / 4) * 4) as i32, 4, 4));
    assert_eq!(tile(15), "RRRR/RRRR/RRRR/RRRR", "ground all round");
    assert_eq!(tile(14), "BBBB/RRRR/RRRR/RRRR", "open above");
    assert_eq!(tile(tiles::UP + tiles::DOWN + tiles::LEFT), "RRRB/RRRB/RRRB/RRRB");
    assert_eq!(tile(0), "BBBB/BRRB/BRRB/BBBB", "alone");
    assert_eq!(sheet::grid(&d), [4, 4]);
    let (w, h, t) = tiles::map(&["....", ".##.", "####"]);
    assert_eq!((w, h), (4, 3));
    assert_eq!(t[..4], [0; 4]);
    // Row 1: open above and left; open above and right.
    assert_eq!(t[5] as usize - 1, tiles::RIGHT + tiles::DOWN);
    assert_eq!(t[6] as usize - 1, tiles::LEFT + tiles::DOWN);
    assert_eq!(t[9] as usize - 1, 15);
}

#[test]
fn seams_are_measured() {
    let even = doc("canvas size=[8, 8]\nrect at=[0, 0] size=[8, 8] color=#777\ntileset tile=8");
    assert_eq!(tiles::seam(&even.frame(0, 1.0)), 0.0);
    let split = doc("canvas size=[8, 8]\nrect at=[0, 0] size=[8, 4] color=#000\n\
                     rect at=[0, 4] size=[8, 4] color=#fff");
    assert!(tiles::seam(&split.frame(0, 1.0)) > 0.5);
}

/// The same shapes at three sizes, and as SVG.
#[test]
fn vector_pictures_have_no_size_of_their_own() {
    let d = doc(
        "canvas size=[20, 20] kind=vector\nellipse center=[10, 10] radius=[8, 8] color=#f00\n\
                 path d=\"M4 10 C 4 4 16 4 16 10\" stroke=#00f width=2\nrect at=[0, 0] size=[4, 4] color=#fff to=#000",
    );
    for scale in [1.0, 4.0, 12.0] {
        let p = d.frame(0, scale);
        assert_eq!(p.w, (20.0 * scale) as usize);
        let red = p.px.iter().map(|c| f64::from(c[3])).sum::<f64>() / 255.0;
        let area = red / f64::from(scale * scale);
        // The circle and the box hardly overlap: 201 + 16.
        assert!((area - 217.0).abs() < 2.5, "{scale}: {area}");
    }
    let svg = sheet::svg(&d, 0).unwrap();
    assert!(svg.contains("viewBox=\"0 0 20 20\"") && svg.contains("linearGradient"), "{svg}");
    assert!(svg.contains("fill=\"#ff0000\" fill-opacity=\"1.000\""), "{svg}");
    assert!(svg.contains("stroke=\"#0000ff\""), "{svg}");
    let e = DrawDoc::from_text("canvas size=[9, 9] kind=vector\nfill at=[0, 0] color=#f00", None);
    assert_eq!(e.unwrap_err().code, "pixel_only");
    let mut d = d;
    d.run("flip axis=x").unwrap();
    assert!(d.frame(0, 1.0).get(18, 1).unwrap()[3] == 255, "the box is at the right now");
}

/// Every wrong line is refused in words, and nothing changes.
#[test]
fn wrong_lines_are_refused_by_name() {
    let mut d = doc("canvas size=[8, 8]\nlayer_add name=body");
    let before = d.frame(0, 1.0);
    for (line, code, means) in [
        ("rekt at=[0, 0] size=[2, 2]", "unknown_command", "rect"),
        ("rect at=[0, 0] size=[2, 2] colour=#f00", "unknown_parameter", "color"),
        ("rect at=[0, 0] size=2 color=#f00", "wrong_type", ""),
        ("rect at=[0, 0] size=[2, 2]", "missing_parameter", ""),
        ("rect at=[0, 0] size=[0, 2] color=#f00", "nothing_drawn", ""),
        ("rect at=[0, 0] at=[1, 1] size=[2, 2] color=#f00", "given_twice", ""),
        ("rect at=[0, 0 size=[2, 2]", "wrong_type", ""),
        ("rect nonsense", "bad_syntax", ""),
        ("line points=[0, 0, nan, 2] color=#f00", "wrong_type", ""),
        ("dots points=[0, 0] color=#f00 layer=bdy", "unknown_layer", "body"),
        ("on frame=4", "unknown_frame", ""),
        ("frame_add count=100000", "too_many", ""),
        ("canvas size=[4, 4]", "canvas_twice", ""),
        ("path d=\"L 2 2\" color=#f00", "bad_path", ""),
        ("path d=\"M 0 0 A 1 1 0 0 0 2 2\" color=#f00", "bad_path", ""),
        ("tileset tile=3", "bad_tile", ""),
        ("clip name=a from=0 to=3", "unknown_frame", ""),
        ("layer_set layer=body blend=multipl", "unknown_name", "multiply"),
    ] {
        let e = d.run(line).expect_err(line);
        assert_eq!(e.code, code, "{line}: {e}");
        assert!(!e.fix.is_empty(), "{line}");
        if !means.is_empty() {
            assert_eq!(e.did_you_mean.first().map(String::as_str), Some(means), "{line}");
        }
        assert_eq!(d.frame(0, 1.0), before);
    }
    assert_eq!(DrawDoc::new(None).run("clear").unwrap_err().code, "no_canvas");
}

/// Cut and altered lines never panic.
#[test]
fn damaged_lists_never_panic() {
    let text = "canvas size=[9, 7]\npalette preset=dusk16\nrect at=[1, 1] size=[5, 4] color=p3 to=p7 stroke=p1\n\
                path d=\"M1 1 Q 4 0 8 6 T 2 2 Z\" stroke=p2 color=p4\nframe_add copy=0\nmove by=[2, 1] wrap=true\n\
                ellipse center=[4, 3] radius=[3.5, 2] color=p9\nclip name=a from=0 to=1\nspeckle color=p1 amount=0.3";
    doc(text);
    let mut seed = 7u32;
    let mut next = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as usize
    };
    for _ in 0..3000 {
        let mut c: Vec<char> = text.chars().collect();
        for _ in 0..1 + next() % 4 {
            let i = next() % c.len().max(1);
            if c.is_empty() {
                break;
            }
            match next() % 3 {
                0 => c[i] = ['-', '9', '[', ']', '"', '.', ' ', '=', 'e', 'Z'][next() % 10],
                1 => drop(c.remove(i)),
                _ => c.truncate(i.max(1)),
            }
        }
        let t: String = c.into_iter().collect();
        if let Ok(d) = DrawDoc::from_text(&t, None)
            && d.size()[0] * d.size()[1] < 10_000
            && d.frames() > 0
        {
            sheet::facts(&d);
            sheet::png(&sheet::sheet(&d, 1.0)).unwrap();
        }
    }
}

#[test]
fn every_command_is_described() {
    for c in COMMANDS {
        assert!(c.about.ends_with('.'), "{}", c.name);
        assert!(c.params.iter().all(|p| !p.about.is_empty()));
    }
}
