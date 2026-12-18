//! The command system's promises (engine plan G3.2, acceptance C4 and C5):
//! every command has typed parameters, a dry run and precise errors; a list
//! of commands saved as text replays to the same mesh byte for byte; a step
//! in the middle can be changed and the rest replays; undo and redo return
//! to the same mesh.

use bhippi_geom::{COMMANDS, Command, History, Mesh, mesh_hash};

/// A unit cube.
fn cube() -> Mesh {
    Mesh::from_text(
        "bhippi-mesh 1\nv 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 0 0 1\nv 1 0 1\nv 1 1 1\nv 0 1 1\n\
         f 0 3 2 1\nf 4 5 6 7\nf 0 1 5 4\nf 1 2 6 5\nf 2 3 7 6\nf 3 0 4 7\n",
    )
    .unwrap()
}

/// The cube without its top, and a vertex on its own (id 8).
fn open_box() -> Mesh {
    Mesh::from_text(
        "bhippi-mesh 1\nv 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 0 0 1\nv 1 0 1\nv 1 1 1\nv 0 1 1\nv 5 5 5\n\
         f 0 3 2 1\nf 0 1 5 4\nf 1 2 6 5\nf 2 3 7 6\nf 3 0 4 7\n",
    )
    .unwrap()
}

/// Two squares facing each other: the one mesh `bridge` can be tried on.
fn two_squares() -> Mesh {
    Mesh::from_text(
        "bhippi-mesh 1\nv 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 0 0 1\nv 1 0 1\nv 1 1 1\nv 0 1 1\n\
         f 0 1 2 3\nf 4 7 6 5\n",
    )
    .unwrap()
}

/// Two closed cubes that poke into each other: `union` and the cuts need
/// closed parts.
fn two_solids() -> Mesh {
    let mut m = Mesh::new();
    for line in ["cube position=[0, 0, 0] size=1", "cube position=[0.5, 0.25, 0.25] size=1"] {
        Command::parse(line).unwrap().apply(&mut m).unwrap();
    }
    m
}

fn base_for(command: &str) -> Mesh {
    match command {
        "bridge" | "bridge_edges" => two_squares(),
        "union" | "cut_box" | "cut_cylinder" => two_solids(),
        _ => open_box(),
    }
}

/// One valid use of every command on [`open_box`] (`bridge` needs two holes
/// apart: [`two_squares`]).
const SAMPLES: &[&str] = &[
    "add_vertex position=[2, 2, 2]",
    "move_vertex vertex=0 position=[0, 0, -1]",
    "remove_vertex vertex=8",
    "add_face vertices=[4, 5, 6, 7]",
    "remove_face face=0",
    "remove_faces faces=[0, 1]",
    "split_edge edge=0 position=[0, 0.5, 0]",
    "split_face face=0 from=0 to=2",
    "join_faces edge=3",
    "flip",
    "plane position=[3, 0, 0] size=1",
    "grid position=[3, 0, 0] size=1 columns=3 rows=2",
    "cube position=[3, 0, 0] size=1",
    "sphere position=[3, 0, 0] radius=1 segments=8 rings=4",
    "cylinder position=[3, 0, 0] radius=1 depth=2 segments=8",
    "cone position=[3, 0, 0] radius=1 depth=2 segments=8",
    "torus position=[5, 0, 0] radius=1 tube=0.25 segments=8 tube_segments=6",
    "extrude faces=[0] distance=0.5",
    "inset faces=[0, 1] fraction=0.25",
    "bevel edges=[3] width=0.1",
    "loop_cut edge=6 fraction=0.25",
    "knife point=[0, 0, 0.5] normal=[0, 0, 1]",
    "fill edge=5",
    "bridge from=0 to=4",
    "merge vertices=[4, 5]",
    "merge_by_distance distance=1",
    "dissolve_edges edges=[3]",
    "dissolve_vertices vertices=[0]",
    "mirror axis=x merge=0.001",
    "box position=[3, 0, 0] size=[1, 2, 0.5]",
    "pipe path=[3, 0, 0, 3, 0, 1, 4, 0, 2] radius=0.1 segments=8",
    "lathe position=[3, 0, 0] outline=[0, 0, 0.5, 0.2, 0, 1] segments=8",
    "move_faces faces=[0] by=[0, 0, -1]",
    "turn_faces faces=[0] axis=z degrees=30",
    "scale_faces faces=[0] factor=[2, 2, 1]",
    "move_points vertices=[4, 5] by=[0, 0, 0.5]",
    "turn_points vertices=[4, 5, 6, 7] center=[0.5, 0.5, 1] axis=[0, 0, 1] degrees=20",
    "scale_points vertices=[4, 5, 6, 7] center=[0.5, 0.5, 1] factor=[0.5, 0.5, 1]",
    "average_points vertices=[4] strength=0.5",
    // G4.24
    "soft_move_points vertices=[4] by=[0, 0, 0.5] radius=1.2 falloff=smooth symmetry=none",
    "soft_turn_points vertices=[4, 5] center=[0.5, 0.5, 1] axis=[0, 0, 1] degrees=20 radius=0.5 falloff=linear symmetry=x",
    "soft_scale_points vertices=[4] center=[0.5, 0.5, 1] factor=[0.5, 0.5, 1] radius=2 falloff=sphere symmetry=y",
    "sphere_points vertices=[0, 1, 4] strength=1",
    "push_points vertices=[4, 5, 6, 7] distance=0.2",
    "pull_points vertices=[4, 6] distance=0.1",
    "smooth_points vertices=[4] strength=0.5 repeat=2",
    "randomize_points vertices=[4, 5] amount=0.05 seed=3",
    "merge_near vertices=[4, 5, 6] distance=1.1",
    "collapse_edges edges=[4]",
    "delete_vertices vertices=[0]",
    "delete_edges edges=[3]",
    "detach_faces faces=[0]",
    "duplicate_faces faces=[0, 1] by=[0, 0, -3]",
    "flip_faces faces=[0, 1, 2, 3, 4]",
    "extrude_each faces=[0, 1] distance=0.25",
    "poke_faces faces=[0]",
    "triangulate_faces faces=[0, 2]",
    "divide_faces faces=[0] levels=2",
    "connect vertices=[0, 2]",
    "chamfer_vertices vertices=[0, 4] fraction=0.25",
    "extrude_edges edges=[5, 8] by=[0, 0, 0.5]",
    "fill_holes edges=[5, 8]",
    "bridge_edges edges=[0, 7]",
    "relief stone=0.12 wave=0.004",
    "subdivide levels=1",
    "union",
    "cut_box position=[-0.5, -0.5, -0.5] size=[0.2, 0.2, 0.2]",
    "cut_cylinder position=[-0.25, -0.3, 0] axis=z radius=0.1 depth=3 segments=12",
    // G4.22 cutting tools.
    "loop_cuts edge=6 count=2 slide=0.25",
    "multi_cut stops=[4, 0.5, 6, 0.5, 9, 0.5]",
    "knife_path points=[0.5, 0, 0, 0.5, 0, 1] view=[0, 1, 0] through=0",
    "bisect point=[0, 0, 0.5] normal=[0, 0, 1] keep=1 fill=1",
    "edge_slide edges=[6] amount=0.5 even=0",
    "vertex_slide vertex=4 toward=5 amount=0.5",
];

/// C4: every command has typed parameters, a dry run that changes nothing
/// and reports what the real run then does, and did-you-mean for a
/// misspelled command or parameter.
#[test]
fn every_command_has_a_dry_run_and_precise_errors() {
    for spec in COMMANDS {
        let base = base_for(spec.name);
        let line = SAMPLES
            .iter()
            .find(|l| l.split(' ').next() == Some(spec.name))
            .unwrap_or_else(|| panic!("no sample for `{}`", spec.name));
        let command = Command::parse(line).unwrap_or_else(|e| panic!("{line}: {e}"));
        assert_eq!(command.name(), spec.name);

        let mesh = base.clone();
        let would = command.dry_run(&mesh).unwrap_or_else(|e| panic!("{line}: {e}"));
        assert_eq!(mesh, base, "`{line}`: the dry run changed the mesh");
        let mut real = base.clone();
        assert_eq!(command.apply(&mut real).unwrap(), would, "{line}");
        assert_eq!(real.validate(), Vec::<String>::new(), "{line}");
        assert_ne!(real, base, "`{line}` did nothing");

        // The command's name misspelled.
        let wrong = line.replacen(spec.name, &format!("{}x", spec.name), 1);
        let e = Command::parse(&wrong).unwrap_err();
        assert_eq!(e.code, "unknown_command", "{wrong}");
        assert!(e.did_you_mean.iter().any(|n| n == spec.name), "{wrong}: {:?}", e.did_you_mean);

        for param in spec.params {
            // The parameter's name misspelled.
            let wrong = line.replacen(&format!("{}=", param.name), &format!("{}x=", param.name), 1);
            let e = Command::parse(&wrong).unwrap_err();
            assert_eq!(e.code, "unknown_parameter", "{wrong}");
            assert_eq!(e.did_you_mean, [param.name], "{wrong}");
            assert_eq!(e.location, format!("{}.{}x", spec.name, param.name));
            // The parameter left out.
            let call = bhippi_geom::Call::parse(line).unwrap();
            let without = bhippi_geom::Call {
                name: call.name.clone(),
                args: call.args.iter().filter(|(k, _)| k != param.name).cloned().collect(),
            };
            let e = Command::from_call(&without).unwrap_err();
            assert_eq!(e.code, "missing_parameter", "{line} without {}", param.name);
            // The wrong type.
            let mut bad = call.clone();
            for (k, v) in &mut bad.args {
                if k == param.name {
                    *v = bhippi_geom::Value::Word("wrong".into());
                }
            }
            let e = Command::from_call(&bad).unwrap_err();
            assert_eq!(e.code, "wrong_type", "{line} with {}=wrong", param.name);
            assert_eq!(e.location, format!("{}.{}", spec.name, param.name));
            assert!(!e.fix.is_empty() && !param.about.is_empty());
        }
    }
    assert_eq!(SAMPLES.len(), COMMANDS.len());
}

struct Rng(u32);
impl Rng {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }
    fn unit(&mut self) -> f32 {
        (self.next() % 2001) as f32 / 1000.0 - 1.0
    }
}

/// A random command that may or may not fit the mesh.
fn random_command(mesh: &Mesh, rng: &mut Rng) -> Command {
    let pick = |n: usize, r: u32| if n == 0 { 0 } else { r as usize % n };
    let vertices: Vec<_> = mesh.vertices().collect();
    let edges: Vec<_> = mesh.edges().collect();
    let faces: Vec<_> = mesh.faces().collect();
    let position = [rng.unit() * 3.0, rng.unit() * 3.0, rng.unit() * 3.0];
    let (a, b) = (rng.next(), rng.next());
    match rng.next() % 12 {
        0..=2 => Command::SplitEdge { edge: edges[pick(edges.len(), a)], position },
        3..=5 => {
            let face = faces[pick(faces.len(), a)];
            let corners: Vec<_> = mesh.face_vertices(face).collect();
            Command::SplitFace {
                face,
                from: corners[pick(corners.len(), a)],
                to: corners[pick(corners.len(), b)],
            }
        }
        6 => Command::JoinFaces { edge: edges[pick(edges.len(), a)] },
        7..=8 => Command::MoveVertex { vertex: vertices[pick(vertices.len(), a)], position },
        9 => Command::AddVertex { position },
        10 => Command::RemoveFace { face: faces[pick(faces.len(), a)] },
        _ => Command::Flip,
    }
}

/// A history of exactly `count` commands on the cube, each of which ran.
/// Step 3 is always a vertex move, so it can be changed without breaking
/// the steps after it. Also the mesh hash after every step (index 0: none).
fn forty(seed: u32, count: usize) -> (History, Vec<u64>) {
    let mut rng = Rng(seed);
    let mut history = History::new(cube());
    let mut hashes = vec![history.hash()];
    while history.applied() < count {
        let command = if history.applied() == 2 {
            Command::parse("move_vertex vertex=6 position=[1.25, 1.5, 2]").unwrap()
        } else {
            random_command(history.mesh(), &mut rng)
        };
        let before = history.clone();
        match history.run(command) {
            Ok(_) => {
                assert_eq!(history.mesh().validate(), Vec::<String>::new());
                hashes.push(history.hash());
            }
            Err(e) => {
                assert!(e.location.starts_with(&format!("step {}: ", before.applied() + 1)), "{e}");
                assert_eq!(history, before, "a refused command changed the history");
            }
        }
    }
    (history, hashes)
}

/// C5, first part: 40 commands saved as text replay to a byte-identical mesh.
#[test]
fn forty_commands_saved_as_text_replay_to_the_same_bytes() {
    for seed in [1u32, 0xBEEF, 20_261_215] {
        let (history, _) = forty(seed, 40);
        let text = history.to_text();
        assert_eq!(text.lines().count(), 41, "a header and 40 commands");
        let kinds: std::collections::BTreeSet<&str> =
            history.commands().iter().map(Command::name).collect();
        assert!(kinds.len() >= 5, "seed {seed}: the list is too plain: {kinds:?}");

        let replayed = History::from_text(cube(), &text).unwrap();
        assert_eq!(replayed.mesh().to_text(), history.mesh().to_text());
        // The same down to the ids of removed elements.
        assert_eq!(replayed.mesh(), history.mesh());
        assert_eq!(replayed.to_text(), text);
        assert_eq!(replayed.commands(), history.commands());
        // And a second replay of that.
        let again = History::from_text(cube(), &replayed.to_text()).unwrap();
        assert_eq!(again.mesh().to_text().into_bytes(), history.mesh().to_text().into_bytes());
    }
}

/// C5, second part: editing step 3 and replaying gives the same as running
/// the edited list from scratch.
#[test]
fn editing_step_three_replays_like_the_edited_list_from_scratch() {
    let (mut history, _) = forty(7, 40);
    let original = history.clone();
    let new_step = Command::parse("move_vertex vertex=6 position=[-2, 0.125, 4]").unwrap();

    // From scratch: the saved text with its third command changed.
    let mut lines: Vec<String> = history.to_text().lines().map(str::to_string).collect();
    assert!(lines[3].starts_with("move_vertex vertex=6"), "{}", lines[3]);
    lines[3] = new_step.to_string();
    let scratch = History::from_text(cube(), &(lines.join("\n") + "\n")).unwrap();

    history.replace(2, new_step).unwrap();
    assert_eq!(history.mesh(), scratch.mesh());
    assert_eq!(history.mesh().to_text(), scratch.mesh().to_text());
    assert_eq!(history.to_text(), scratch.to_text());
    assert_eq!(history, scratch);
    assert_ne!(history.mesh().to_text(), original.mesh().to_text(), "the edit shows in the result");
    assert_eq!(history.applied(), 40);

    // Taking a step out and putting it back gives the first mesh again.
    let third = original.commands()[2].clone();
    history.remove(2).unwrap();
    assert_eq!(history.commands().len(), 39);
    history.insert(2, third).unwrap();
    assert_eq!(history, original);
}

/// An edit that breaks a later step is refused, names that step, and
/// leaves the history as it was.
#[test]
fn an_edit_that_breaks_a_later_step_is_refused_and_changes_nothing() {
    let text = "bhippi-commands 1\n\
                split_edge edge=0 position=[0, 0.5, 0]\n\
                move_vertex vertex=8 position=[0, 0.5, -1]\n\
                split_face face=0 from=8 to=1\n";
    let mut history = History::from_text(cube(), text).unwrap();
    let before = history.clone();
    // Without the split, vertex 8 never exists: step 2 cannot run.
    let e = history.replace(0, Command::Flip).unwrap_err();
    assert_eq!(e.code, "missing_element");
    assert_eq!(e.location, "step 2: move_vertex.vertex");
    assert_eq!(history, before);
    // Taken out, the old step 2 is step 1 of the new list.
    let e = history.remove(0).unwrap_err();
    assert_eq!(e.location, "step 1: move_vertex.vertex");
    assert_eq!(history, before);
    // The new step itself refused: it is the one named.
    let e = history.replace(2, Command::parse("join_faces edge=99").unwrap()).unwrap_err();
    assert_eq!(e.location, "step 3: join_faces.edge");
    assert_eq!(history, before);
    let e = history.replace(3, Command::Flip).unwrap_err();
    assert_eq!((e.code, e.location.as_str()), ("missing_step", "step 4"));
    assert!(history.insert(3, Command::Flip).is_ok(), "one past the end adds a step");
}

/// C5, third part: undo then redo of every command returns the same hash.
#[test]
fn undo_then_redo_of_every_command_returns_the_same_mesh() {
    let (mut history, hashes) = forty(99, 40);
    let done = history.clone();
    assert_eq!(hashes.len(), 41);
    // Each command on its own: back one, forward one.
    for step in (1..=40).rev() {
        assert_eq!(history.hash(), hashes[step]);
        let here = history.mesh().clone();
        assert!(history.undo());
        assert_eq!(history.hash(), hashes[step - 1], "undo of step {step}");
        assert!(history.redo());
        assert_eq!(history.hash(), hashes[step], "redo of step {step}");
        assert_eq!(history.mesh(), &here, "redo of step {step} is the same mesh, ids and all");
        // Leave it undone and go on to the step before.
        assert!(history.undo());
    }
    assert_eq!(history.mesh(), &cube());
    assert!(!history.undo() && !history.can_undo());
    assert_eq!(history.commands().len(), 40, "undone commands are kept for redo");
    for hash in &hashes[1..] {
        assert!(history.redo());
        assert_eq!(history.hash(), *hash);
    }
    assert!(!history.redo() && !history.can_redo());
    assert_eq!(history, done);
    assert_eq!(history.hash(), mesh_hash(done.mesh()));

    // A new command after an undo drops what could be redone.
    for _ in 0..25 {
        history.undo();
    }
    history.run(Command::Flip).unwrap();
    assert_eq!((history.commands().len(), history.applied()), (16, 16));
    assert!(!history.can_redo());
    assert!(history.undo());
    assert_eq!(history.hash(), hashes[15]);
}

/// A dry run through the history changes nothing and says which step it
/// would be.
#[test]
fn a_dry_run_in_a_history_names_the_next_step() {
    let (history, _) = forty(3, 5);
    let before = history.clone();
    let would = history.dry_run(&Command::parse("add_vertex position=[1, 2, 3]").unwrap()).unwrap();
    assert_eq!(would.new_vertices.len(), 1);
    let e = history.dry_run(&Command::parse("remove_face face=999").unwrap()).unwrap_err();
    assert_eq!(e.location, "step 6: remove_face.face");
    assert_eq!(history, before);
}

/// Saved lists: comments and blank lines are skipped, and a bad line is
/// named by step and line.
#[test]
fn saved_lists_name_the_bad_line() {
    let e = History::from_text(cube(), "flip\n").unwrap_err();
    assert_eq!((e.code, e.location.as_str()), ("bad_command_text", "line 1"));
    let text =
        "bhippi-commands 1\n# turn it inside out\n\nflip\nsplit_egde edge=0 position=[0, 0, 0]\n";
    let e = History::from_text(cube(), text).unwrap_err();
    assert_eq!(e.code, "unknown_command");
    assert_eq!(e.location, "line 5, step 2: `split_egde`");
    assert_eq!(e.did_you_mean, ["split_edge"]);
    let ok = History::from_text(cube(), "bhippi-commands 1\n# only this\nflip\n").unwrap();
    assert_eq!(ok.to_text(), "bhippi-commands 1\nflip\n");
    assert!(ok.mesh().volume() < 0.0);
}

/// C5 for modelling: a model built from primitives and modelling commands
/// replays from its text to the same bytes, and an early step can be edited.
#[test]
fn a_modelled_shape_replays_to_the_same_bytes() {
    let text = "bhippi-commands 1\n\
                cube position=[0, 0, 5] size=2\n\
                extrude faces=[1, 5, 3] distance=0.5\n\
                inset faces=[0, 2, 4] fraction=0.25\n\
                extrude faces=[2, 0, 4] distance=-0.2\n\
                bevel edges=[0, 1, 2, 3, 4, 5] width=0.05\n\
                knife point=[0.1, 0, 0] normal=[1, 0.2, 0]\n\
                cylinder position=[4, 0, 5] radius=0.5 depth=2 segments=12\n\
                mirror axis=z merge=0\n\
                merge_by_distance distance=0.0001\n";
    let first = History::from_text(Mesh::new(), text).unwrap();
    assert!(first.mesh().validate().is_empty());
    assert!(first.mesh().is_closed());
    for _ in 0..8 {
        // Fresh hash seeds each time: any order left to chance would show.
        let again = History::from_text(Mesh::new(), &first.to_text()).unwrap();
        assert_eq!(again.mesh(), first.mesh());
        assert_eq!(again.mesh().to_text(), first.mesh().to_text());
    }
    let mut edited = first.clone();
    edited.replace(0, Command::parse("cube position=[0, 0, 5] size=3").unwrap()).unwrap();
    assert_eq!(edited.commands().len(), 9);
    assert!(edited.mesh().is_closed() && edited.mesh().volume() > first.mesh().volume());
    // A primitive that cannot be is refused and nothing changes.
    let before = edited.clone();
    let bad = Command::parse("sphere position=[0, 0, 0] radius=1 segments=2 rings=4").unwrap();
    let e = edited.run(bad).unwrap_err();
    assert_eq!((e.code, e.location.as_str()), ("bad_primitive", "step 10: sphere"));
    assert_eq!(edited, before);
}

/// The commands a prop is blocked out with (G3.14), against exact volumes.
#[test]
fn props_are_blocked_out_with_boxes_pipes_lathes_joins_and_cuts() {
    use std::f64::consts::PI;
    let run = |lines: &[&str]| {
        let mut h = History::default();
        for l in lines {
            h.run(Command::parse(l).unwrap()).unwrap_or_else(|e| panic!("{l}: {e}"));
        }
        assert_eq!(h.mesh().validate(), Vec::<String>::new());
        h
    };
    let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-4 * b.abs().max(1.0), "{a} is not {b}");
    near(run(&["box position=[1, 2, 3] size=[1, 2, 0.5]"]).mesh().volume(), 1.0);
    // A 12-sided bar: the area of the polygon times the length.
    let polygon = |r: f64, n: f64| 0.5 * n * r * r * (2.0 * PI / n).sin();
    let bar = run(&["pipe path=[0, 0, 0, 0, 0, 2] radius=0.1 segments=12"]);
    near(bar.mesh().volume(), 2.0 * polygon(0.1, 12.0));
    let cone = run(&["lathe position=[0, 0, 1] outline=[0, 0, 0.5, 0, 0, 1] segments=24"]);
    near(cone.mesh().volume(), polygon(0.5, 24.0) / 3.0);
    assert!(cone.mesh().is_closed());
    // Two cubes overlapping in a quarter: 1 + 1 - 0.5 * 0.75 * 0.75.
    let two = ["cube position=[0, 0, 0] size=1", "cube position=[0.5, 0.25, 0.25] size=1"];
    let joined = run(&[two[0], two[1], "union"]);
    near(joined.mesh().volume(), 2.0 - 0.5 * 0.75 * 0.75);
    assert_eq!(joined.mesh().shell_count(), 1);
    // Holes through a cube along each axis keep facing the right way.
    for axis in ["x", "y", "z"] {
        let cut =
            format!("cut_cylinder position=[0, 0, 0] axis={axis} radius=0.2 depth=3 segments=16");
        let drilled = run(&[two[0], &cut]);
        near(drilled.mesh().volume(), 1.0 - polygon(0.2, 16.0));
        assert_eq!(drilled.mesh().euler(), 0, "a hole goes through");
    }
    // Turning a part keeps its ids and its size; a quarter turn swaps two axes.
    let turned = run(&[
        "box position=[0, 0, 1] size=[1, 2, 3]",
        "turn_faces faces=[0, 1] axis=x degrees=90",
    ]);
    near(turned.mesh().volume(), 6.0);
    let top = turned.mesh().vertices().map(|v| turned.mesh().position(v).unwrap()[2]);
    near(f64::from(top.fold(f32::MIN, f32::max)), 2.0);
    let smooth = run(&[two[0], "subdivide levels=2"]);
    assert_eq!(smooth.mesh().face_count(), 96);
    // Refusals say what is wrong and change nothing.
    for (line, code) in [
        ("box position=[0, 0, 0] size=[1, 0, 1]", "bad_size"),
        ("pipe path=[0, 0, 0] radius=1 segments=8", "path_too_short"),
        ("pipe path=[0, 0, 0, 1] radius=1 segments=8", "wrong_type"),
        ("cut_box position=[9, 9, 9] size=[1, 1, 1]", "cuts_nothing"),
        ("cut_box position=[0, 0, 0] size=[9, 9, 9]", "nothing_left"),
        ("union", "one_part"),
        ("remove_faces faces=[0, 99]", "missing_element"),
        ("remove_faces faces=[]", "nothing_selected"),
        ("move_faces faces=[99] by=[1, 0, 0]", "missing_element"),
        ("move_faces faces=[] by=[1, 0, 0]", "nothing_selected"),
        ("subdivide levels=9", "bad_value"),
    ] {
        let mut m = run(&[two[0]]).mesh().clone();
        let before = m.clone();
        let e = Command::parse(line).and_then(|c| c.apply(&mut m)).unwrap_err();
        assert_eq!((e.code, m == before), (code, true), "{line}: {e}");
    }
}
