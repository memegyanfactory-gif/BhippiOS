//! Thin line icons (Lucide style, drawn by hand on a 24-unit grid) and the
//! asset source that serves them to GPUI's `svg()` element.
//!
//! An icon is painted in its own text colour, which it does not inherit from
//! its parent: always set it, `icon(Icon::Search).text_color(theme.text_muted)`
//! (use `group_hover` for hover colours). Register [`Assets`]
//! with `Application::new().with_assets(bhippi_ui::icons::Assets)`; without
//! it icons draw nothing (but take their space).

use std::borrow::Cow;

use gpui::{Result, SharedString, Svg, prelude::*, px, svg};

/// Every icon Bhippi draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    Plus,
    Search,
    ChevronDown,
    ChevronUp,
    ChevronLeft,
    ChevronRight,
    Close,
    PanelLeft,
    PanelRight,
    PanelBottom,
    FocusView,
    ArrowUp,
    Stop,
    Mic,
    Terminal,
    Folder,
    FolderPlus,
    Globe,
    Gauge,
    Filter,
    Ellipsis,
    Minimize,
    Maximize,
    Restore,
    Check,
    Circle,
    CircleCheck,
    Loader,
    Columns,
    Archive,
    Grid,
    Message,
    File,
    ListTodo,
    Diff,
    AlertCircle,
    Info,
    Switch,
    Branch,
    Trash,
    List,
    Refresh,
    FoldVertical,
    UnfoldVertical,
    FileCode,
    Laptop,
    Agent,
    Plug,
    ArrowLeft,
    Eye,
    EyeOff,
    ExternalLink,
    Settings,
    Palette,
    Layout,
    ArrowRight,
    Code,
    Monitor,
    Sun,
    Moon,
    Type,
    Square,
    ChevronsLeft,
    ChevronsRight,
    AlertTriangle,
    Upload,
    /// Organize: one tall tile and two stacked (the panel layouts).
    Tiles,
    /// Dock a popped-out panel back into the window.
    Dock,
    Pencil,
    /// An arrow that is drawn, up to the right.
    InkArrow,
    More,
    Zap,
    Key,
    Shield,
    Bell,
    Keyboard,
    Lock,
    /// ↵: Enter (the send button while dictating).
    Return,
    /// A dashed ring: a task not started yet.
    CircleDashed,
    /// A shield with a check.
    ShieldCheck,
    /// Two lobes: Bhippi's memory (Settings › Memory).
    Brain,
    /// Soft wrap of long lines (Diff pane, editor).
    WrapText,
    /// A document with lines of text (markdown, plain text).
    FileText,
    /// A picture file.
    FileImage,
    /// A 3D model file (a box in perspective).
    Cube,
    /// Pause playback.
    Pause,
    /// A triangle mesh: wireframe.
    Wireframe,
    /// Arrows off a surface: vertex normals.
    Normals,
    /// A checkerboard: UV checker.
    Checker,
    /// Corner marks: the bounding box.
    Bounds,
    /// Joints linked by bones: the skeleton.
    Bone,
    /// An up arrow over a Z: the up axis.
    AxisUp,
    /// A sphere with a highlight: true material.
    Shine,
    /// Two overlapping sheets: copy.
    Copy,
    Rewind,
    Fork,
    ArrowDown,
    /// A phone (Settings › Phone, the title bar's "Phone connected").
    Smartphone,
    /// A phone in front of a tablet: the Mobile pane (building phone apps).
    Devices,
    /// Turn the device on its side (the Mobile pane).
    Rotate,
    Daylight,
    AssetShelf,
    InspectFields,
    SceneTree,
    SnapMagnet,
    ScaleObject,
    RotateObject,
    /// Run the project on the device (the Mobile pane).
    Play,
    /// A game controller: the Game pane.
    Gamepad,
    /// Advance one frame (the Game pane while paused).
    StepForward,
    /// Save a picture of the device's screen (the Mobile pane).
    Camera,
    /// Save a copy of a file somewhere else (an arrow into a tray).
    Download,
    /// The phone's volume-down button.
    VolumeDown,
    /// The phone's volume-up button.
    VolumeUp,
    /// Sound off (a muted player).
    VolumeOff,
    /// Record a lap (a chat timer card).
    Flag,
    /// A stopwatch (a chat timer card).
    Timer,
    /// Turn the device off or on.
    Power,
    /// Record the screen: a dot in a ring.
    Record,
    /// Fit to the room there is: four corners.
    FitScreen,
    /// A phone's recent apps: a rounded square.
    NavRecents,
    /// A phone's Home: a circle.
    NavHome,
    /// A phone's Back: a triangle pointing left.
    NavBack,
    /// An outlined star: make a model a favourite (the model picker).
    Star,
    /// A filled star: a favourite model.
    StarFilled,
    /// A forward slash: the composer's command menu.
    Slash,
    /// An at sign: mention a file or folder.
    AtSign,
    /// An open folder: pick a folder to add as a project.
    FolderOpen,
    /// A compass: the intro tour.
    Compass,
    /// Three small sparkles: try a sample project.
    Sparkles,
    ZoomIn,
    ZoomOut,
    ActualSize,
    FrameBack,
    FrameForward,
    Layers,
    Mips,
    Aperture,
    ToneCurve,
    /// Boxes joined by lines: a node graph.
    Nodes,
    /// Undo: an arrow turning back.
    Undo,
    /// Redo: an arrow turning forward.
    Redo,
    /// Scissors: cut the chosen text.
    Scissors,
    /// A clipboard: paste.
    Clipboard,
    /// Boxes in even columns: arrange nodes.
    Arrange,
    /// Scattered dots: points on a surface.
    Scatter,
    /// An eraser (the Draw editor).
    Eraser,
    /// A slanted line.
    Line,
    /// A tipped bucket with a drop: pour a colour.
    Bucket,
    /// A pipette: take a colour.
    Pipette,
    /// Four arrows: move something.
    Move,
    /// A round solid.
    Cylinder,
    /// A ball.
    Sphere,
    /// Faces pulled out of a solid.
    Extrude,
    /// A smaller face inside a face.
    Inset,
    /// A corner cut off.
    Bevel,
    /// Two solids made one.
    Union,
    /// A block with its corners rounded off.
    Smooth,
    /// A shape and its mirror image.
    Mirror,
    /// Bake maps.
    Flame,
    /// Two circles over each other: the frame before under this one.
    Onion,
    Shrink,
    Expand,
    ShadeTextured,
    Cone,
    Torus,
    Disc,
    Pipe,
    Capsule,
    PlaneMesh,
    LightPoint,
    LightSpot,
    SelectArrow,
    QuadView,
    SingleView,
    ShadeSolid,
    XRay,
    WireOnShaded,
    AxisLocal,
    StandOn,
    Marquee,
    Invert,
    /// A solid with four sides and a tip.
    Pyramid,
    /// A solid with a triangle at each end.
    Prism,
    /// A coil.
    Helix,
    /// A block with its corner marked: choose vertices.
    PickVertex,
    /// A block with an edge marked: choose edges.
    PickEdge,
    /// A block with a side filled: choose faces.
    PickFace,
    /// A block with a corner, an edge and a side marked.
    PickAny,
    /// A grid with a new line across it.
    InsertLoop,
    /// Two edges joined by a band.
    Bridge,
    /// A ring of edges with a new face inside.
    FillHole,
    /// Points drawn into one.
    MergePoints,
    /// An edge shrunk to a point.
    CollapseEdge,
    /// A corner cut off with a face.
    Chamfer,
    /// Two corners of a face joined.
    Connect,
    /// A bent line made even.
    EvenOut,
    /// A face with a point in its middle.
    Poke,
    /// A face cut into four.
    Divide,
    /// A face cut into triangles.
    Triangles,
    /// A face taken out of a surface.
    Extract,
    /// Faces pulled out one by one.
    ExtrudeEach,
    /// A choice spreading outwards.
    GrowPick,
    /// A choice drawing in.
    ShrinkPick,
    /// A line running round a ball.
    EdgeLoop,
    /// Edges side by side round a ball.
    EdgeRing,
    /// The outline round some faces.
    Perimeter,
    /// Every face of a part.
    WholePart,
    /// A choice that reaches what is behind.
    SeeThrough,
    /// An edge with new points along it.
    SubdivideEdge,
    /// A loop with a new one on each side.
    OffsetLoop,
    /// Two edges of a face joined across it.
    ConnectEdges,
    /// A surface cut open along an edge.
    EdgeSplit,
    /// A corner torn into two.
    Rip,
    /// An edge between faces fading away.
    Dissolve,
    /// A point between faces fading away.
    DissolveVertex,
    /// A divided face made one again.
    Unsubdivide,
    /// A point moved onto another.
    TargetWeld,
    /// A line swept round an axis.
    Spin,
    /// A line swept round an axis while rising.
    Screw,
    /// A hole filled with a grid.
    GridFill,
    /// Two loops joined by a band.
    BridgeLoops,
    /// An edge marked hard.
    MarkSharp,
    /// An edge marked as a seam, with stitches.
    MarkSeam,
    /// A smooth curve held sharp at an edge.
    Crease,
    /// An edge's mark taken off.
    ClearMark,
    // G4.22 cutting tools.
    /// A blade drawing a cut across a face.
    Knife,
    /// A path cut from edge to edge across faces.
    MultiCut,
    /// A solid cut through by a plane.
    Bisect,
    /// An edge between two rails, moved along them.
    EdgeSlide,
    /// A point moved along one edge.
    VertexSlide,
    /// A cut solid with its upper half kept.
    KeepFront,
    /// A cut solid with its lower half kept.
    KeepBack,
    /// A cut closed with a face.
    FillCut,
    /// Copies of a block in a row: the array modifier.
    ModArray,
    /// A sheet given thickness: the solidify modifier.
    ModSolidify,
    /// A face turned into a frame of bars.
    ModWireframe,
    /// A profile turning round an axis: the screw modifier.
    ModScrew,
    /// A surface pushed into bumps: the displace modifier.
    ModDisplace,
    /// Two points drawn into one: the weld modifier.
    ModWeld,
    /// A round shape pulled onto a block: the shrinkwrap modifier.
    ModShrinkwrap,
    /// A triangle with fewer lines: the decimate modifier.
    ModDecimate,
    /// One block split off another: separate parts.
    Separate,
    /// Two blocks brought into one: join another model.
    JoinParts,
    // G4.24 / G4.25
    /// Two dots joined by the shortest way.
    PickPath,
    /// Two faces alike, an equals sign between.
    PickSimilar,
    /// A folded edge with a hard crease.
    SharpEdge,
    /// Arrows pointing out from a middle and back.
    PushPull,
    /// A dot with rings fading round it: soft selection.
    SoftPick,
    /// A standing figure: the humanoid rig (G5.2).
    Humanoid,
    /// Two bones reaching for a target: an IK chain.
    IkChain,
    /// A crosshair: where an IK chain reaches.
    Target,
    /// A piece of film: videos.
    Film,
    /// Play, on a round button of its own.
    PlayFilled,
    /// Pause, on a round button of its own.
    PauseFilled,
    /// Over and over.
    Repeat,
    /// A sound as it swings.
    Wave,
    /// What follows moves along.
    Ripple,
    /// Another part of the same, in the same place.
    Slip,
    /// One piece becomes two.
    CutInTwo,
    /// A value at a moment.
    Diamond,
    /// What is said, as text.
    Subtitles,
    /// One picture turns into the next.
    Transition,
    /// Two that belong together.
    Linked,
    /// Back to the cut before.
    PreviousCut,
    /// On to the next cut.
    NextCut,
    /// Thirds over the picture.
    Guides,
    /// Values to turn.
    Sliders,
    /// Parts that are used again.
    Kit,
    /// What was done, step by step.
    History,
    /// Only this one is heard.
    Headphones,
    /// Music.
    Music,
    /// What stays in view.
    FocusPoint,
    /// The rows of a timeline.
    Lanes,
    /// A video inside the video.
    Comp,
    /// The shape of a picture.
    Ratio,
    /// In which order things stand.
    Order,
}

impl Icon {
    pub const ALL: [Self; 277] = [
        Self::Plus,
        Self::Search,
        Self::ChevronDown,
        Self::ChevronUp,
        Self::ChevronLeft,
        Self::ChevronRight,
        Self::Close,
        Self::PanelLeft,
        Self::PanelRight,
        Self::PanelBottom,
        Self::FocusView,
        Self::ArrowUp,
        Self::Stop,
        Self::Mic,
        Self::Terminal,
        Self::Folder,
        Self::FolderPlus,
        Self::Globe,
        Self::Gauge,
        Self::Filter,
        Self::Ellipsis,
        Self::Minimize,
        Self::Maximize,
        Self::Restore,
        Self::Check,
        Self::Circle,
        Self::CircleCheck,
        Self::Loader,
        Self::Columns,
        Self::Archive,
        Self::Message,
        Self::File,
        Self::ListTodo,
        Self::Diff,
        Self::AlertCircle,
        Self::Info,
        Self::Switch,
        Self::Branch,
        Self::Trash,
        Self::List,
        Self::Refresh,
        Self::FoldVertical,
        Self::UnfoldVertical,
        Self::FileCode,
        Self::Laptop,
        Self::Agent,
        Self::Plug,
        Self::ArrowLeft,
        Self::Eye,
        Self::EyeOff,
        Self::ExternalLink,
        Self::Settings,
        Self::Palette,
        Self::Layout,
        Self::ArrowRight,
        Self::Code,
        Self::Monitor,
        Self::Sun,
        Self::Moon,
        Self::Type,
        Self::Square,
        Self::ChevronsLeft,
        Self::ChevronsRight,
        Self::AlertTriangle,
        Self::Upload,
        Self::Tiles,
        Self::Dock,
        Self::Pencil,
        Self::InkArrow,
        Self::More,
        Self::Zap,
        Self::Key,
        Self::Shield,
        Self::Bell,
        Self::Keyboard,
        Self::Lock,
        Self::Return,
        Self::CircleDashed,
        Self::ShieldCheck,
        Self::Brain,
        Self::WrapText,
        Self::FileText,
        Self::FileImage,
        Self::Cube,
        Self::Pause,
        Self::Wireframe,
        Self::Normals,
        Self::Checker,
        Self::Bounds,
        Self::Bone,
        Self::AxisUp,
        Self::Shine,
        Self::Copy,
        Self::Rewind,
        Self::Fork,
        Self::ArrowDown,
        Self::Smartphone,
        Self::Devices,
        Self::Rotate,
        Self::Daylight,
        Self::AssetShelf,
        Self::InspectFields,
        Self::SceneTree,
        Self::SnapMagnet,
        Self::ScaleObject,
        Self::RotateObject,
        Self::Play,
        Self::Gamepad,
        Self::StepForward,
        Self::Camera,
        Self::Download,
        Self::VolumeDown,
        Self::VolumeUp,
        Self::VolumeOff,
        Self::Flag,
        Self::Timer,
        Self::Power,
        Self::Grid,
        Self::Record,
        Self::FitScreen,
        Self::NavRecents,
        Self::NavHome,
        Self::NavBack,
        Self::Star,
        Self::StarFilled,
        Self::Slash,
        Self::AtSign,
        Self::FolderOpen,
        Self::Compass,
        Self::Sparkles,
        Self::ZoomIn,
        Self::ZoomOut,
        Self::ActualSize,
        Self::FrameBack,
        Self::FrameForward,
        Self::Layers,
        Self::Mips,
        Self::Aperture,
        Self::ToneCurve,
        Self::Nodes,
        Self::Undo,
        Self::Redo,
        Self::Scissors,
        Self::Clipboard,
        Self::Arrange,
        Self::Scatter,
        Self::Eraser,
        Self::Line,
        Self::Bucket,
        Self::Pipette,
        Self::Move,
        Self::Cylinder,
        Self::Sphere,
        Self::Extrude,
        Self::Inset,
        Self::Bevel,
        Self::Union,
        Self::Smooth,
        Self::Mirror,
        Self::Flame,
        Self::Onion,
        Self::Shrink,
        Self::Expand,
        Self::ShadeTextured,
        Self::Cone,
        Self::Torus,
        Self::Disc,
        Self::Pipe,
        Self::Capsule,
        Self::PlaneMesh,
        Self::LightPoint,
        Self::LightSpot,
        Self::SelectArrow,
        Self::QuadView,
        Self::SingleView,
        Self::ShadeSolid,
        Self::XRay,
        Self::WireOnShaded,
        Self::AxisLocal,
        Self::StandOn,
        Self::Marquee,
        Self::Invert,
        Self::Pyramid,
        Self::Prism,
        Self::Helix,
        Self::PickVertex,
        Self::PickEdge,
        Self::PickFace,
        Self::PickAny,
        Self::InsertLoop,
        Self::Bridge,
        Self::FillHole,
        Self::MergePoints,
        Self::CollapseEdge,
        Self::Chamfer,
        Self::Connect,
        Self::EvenOut,
        Self::Poke,
        Self::Divide,
        Self::Triangles,
        Self::Extract,
        Self::ExtrudeEach,
        Self::GrowPick,
        Self::ShrinkPick,
        Self::EdgeLoop,
        Self::EdgeRing,
        Self::Perimeter,
        Self::WholePart,
        Self::SeeThrough,
        Self::SubdivideEdge,
        Self::OffsetLoop,
        Self::ConnectEdges,
        Self::EdgeSplit,
        Self::Rip,
        Self::Dissolve,
        Self::DissolveVertex,
        Self::Unsubdivide,
        Self::TargetWeld,
        Self::Spin,
        Self::Screw,
        Self::GridFill,
        Self::BridgeLoops,
        Self::MarkSharp,
        Self::MarkSeam,
        Self::Crease,
        Self::ClearMark,
        Self::Knife,
        Self::MultiCut,
        Self::Bisect,
        Self::EdgeSlide,
        Self::VertexSlide,
        Self::KeepFront,
        Self::KeepBack,
        Self::FillCut,
        Self::ModArray,
        Self::ModSolidify,
        Self::ModWireframe,
        Self::ModScrew,
        Self::ModDisplace,
        Self::ModWeld,
        Self::ModShrinkwrap,
        Self::ModDecimate,
        Self::Separate,
        Self::JoinParts,
        Self::PickPath,
        Self::PickSimilar,
        Self::SharpEdge,
        Self::PushPull,
        Self::SoftPick,
        Self::Humanoid,
        Self::IkChain,
        Self::Target,
        Self::Film,
        Self::PlayFilled,
        Self::PauseFilled,
        Self::Repeat,
        Self::Wave,
        Self::Ripple,
        Self::Slip,
        Self::CutInTwo,
        Self::Diamond,
        Self::Subtitles,
        Self::Transition,
        Self::Linked,
        Self::PreviousCut,
        Self::NextCut,
        Self::Guides,
        Self::Sliders,
        Self::Kit,
        Self::History,
        Self::Headphones,
        Self::Music,
        Self::FocusPoint,
        Self::Lanes,
        Self::Comp,
        Self::Ratio,
        Self::Order,
    ];

    /// File name inside the `icons/` asset folder.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Pyramid => "pyramid",
            Self::Prism => "prism",
            Self::Helix => "helix",
            Self::PickVertex => "pick-vertex",
            Self::PickEdge => "pick-edge",
            Self::PickFace => "pick-face",
            Self::PickAny => "pick-any",
            Self::InsertLoop => "insert-loop",
            Self::Bridge => "bridge",
            Self::FillHole => "fill-hole",
            Self::MergePoints => "merge-points",
            Self::CollapseEdge => "collapse-edge",
            Self::Chamfer => "chamfer",
            Self::Connect => "connect",
            Self::EvenOut => "even-out",
            Self::Poke => "poke",
            Self::Divide => "divide",
            Self::Triangles => "triangles",
            Self::Extract => "extract",
            Self::ExtrudeEach => "extrude-each",
            Self::GrowPick => "grow-pick",
            Self::ShrinkPick => "shrink-pick",
            Self::EdgeLoop => "edge-loop",
            Self::EdgeRing => "edge-ring",
            Self::Perimeter => "perimeter",
            Self::WholePart => "whole-part",
            Self::SeeThrough => "see-through",
            Self::SubdivideEdge => "subdivide-edge",
            Self::OffsetLoop => "offset-loop",
            Self::ConnectEdges => "connect-edges",
            Self::EdgeSplit => "edge-split",
            Self::Rip => "rip",
            Self::Dissolve => "dissolve",
            Self::DissolveVertex => "dissolve-vertex",
            Self::Unsubdivide => "unsubdivide",
            Self::TargetWeld => "target-weld",
            Self::Spin => "spin",
            Self::Screw => "screw",
            Self::GridFill => "grid-fill",
            Self::BridgeLoops => "bridge-loops",
            Self::MarkSharp => "mark-sharp",
            Self::MarkSeam => "mark-seam",
            Self::Crease => "crease",
            Self::ClearMark => "clear-mark",
            Self::Knife => "knife",
            Self::MultiCut => "multi-cut",
            Self::Bisect => "bisect",
            Self::EdgeSlide => "edge-slide",
            Self::VertexSlide => "vertex-slide",
            Self::KeepFront => "keep-front",
            Self::KeepBack => "keep-back",
            Self::FillCut => "fill-cut",
            Self::ModArray => "array",
            Self::ModSolidify => "solidify",
            Self::ModWireframe => "wireframe-modifier",
            Self::ModScrew => "screw-modifier",
            Self::ModDisplace => "displace",
            Self::ModWeld => "weld",
            Self::ModShrinkwrap => "shrinkwrap",
            Self::ModDecimate => "decimate",
            Self::Separate => "separate",
            Self::JoinParts => "join-parts",
            Self::PickPath => "pick-path",
            Self::PickSimilar => "pick-similar",
            Self::SharpEdge => "sharp-edge",
            Self::PushPull => "push-pull",
            Self::SoftPick => "soft-pick",
            Self::Humanoid => "humanoid",
            Self::IkChain => "ik-chain",
            Self::Target => "target",
            Self::Plus => "plus",
            Self::Search => "search",
            Self::ChevronDown => "chevron-down",
            Self::ChevronUp => "chevron-up",
            Self::ChevronLeft => "chevron-left",
            Self::ChevronRight => "chevron-right",
            Self::Close => "x",
            Self::PanelLeft => "panel-left",
            Self::PanelRight => "panel-right",
            Self::PanelBottom => "panel-bottom",
            Self::FocusView => "focus-view",
            Self::ArrowUp => "arrow-up",
            Self::Stop => "stop",
            Self::Mic => "mic",
            Self::Terminal => "terminal",
            Self::Folder => "folder",
            Self::FolderPlus => "folder-plus",
            Self::Globe => "globe",
            Self::Gauge => "gauge",
            Self::Filter => "filter",
            Self::Ellipsis => "ellipsis",
            Self::Minimize => "minimize",
            Self::Maximize => "maximize",
            Self::Restore => "restore",
            Self::Check => "check",
            Self::Circle => "circle",
            Self::CircleCheck => "circle-check",
            Self::Loader => "loader",
            Self::Columns => "columns",
            Self::Archive => "archive",
            Self::Grid => "grid",
            Self::Message => "message",
            Self::File => "file",
            Self::ListTodo => "list-todo",
            Self::Diff => "diff",
            Self::AlertCircle => "alert-circle",
            Self::Info => "info",
            Self::Switch => "switch",
            Self::Branch => "branch",
            Self::Trash => "trash",
            Self::List => "list",
            Self::Refresh => "refresh",
            Self::FoldVertical => "fold-vertical",
            Self::UnfoldVertical => "unfold-vertical",
            Self::FileCode => "file-code",
            Self::Laptop => "laptop",
            Self::Agent => "agent",
            Self::Plug => "plug",
            Self::ArrowLeft => "arrow-left",
            Self::Eye => "eye",
            Self::EyeOff => "eye-off",
            Self::ExternalLink => "external-link",
            Self::Settings => "settings",
            Self::Palette => "palette",
            Self::Layout => "layout",
            Self::ArrowRight => "arrow-right",
            Self::Code => "code",
            Self::Monitor => "monitor",
            Self::Sun => "sun",
            Self::Moon => "moon",
            Self::Type => "type",
            Self::Square => "square",
            Self::ChevronsLeft => "chevrons-left",
            Self::ChevronsRight => "chevrons-right",
            Self::AlertTriangle => "alert-triangle",
            Self::Upload => "upload",
            Self::Tiles => "tiles",
            Self::Dock => "dock",
            Self::Pencil => "pencil",
            Self::InkArrow => "ink-arrow",
            Self::More => "more",
            Self::Zap => "zap",
            Self::Key => "key",
            Self::Shield => "shield",
            Self::Bell => "bell",
            Self::Keyboard => "keyboard",
            Self::Lock => "lock",
            Self::Return => "return",
            Self::CircleDashed => "circle-dashed",
            Self::ShieldCheck => "shield-check",
            Self::Brain => "brain",
            Self::WrapText => "wrap-text",
            Self::FileText => "file-text",
            Self::FileImage => "file-image",
            Self::Cube => "cube",
            Self::Pause => "pause",
            Self::Wireframe => "wireframe",
            Self::Normals => "normals",
            Self::Checker => "checker",
            Self::Bounds => "bounds",
            Self::Bone => "bone",
            Self::AxisUp => "axis-up",
            Self::Shine => "shine",
            Self::Copy => "copy",
            Self::Rewind => "rewind",
            Self::Fork => "fork",
            Self::ArrowDown => "arrow-down",
            Self::Smartphone => "smartphone",
            Self::Devices => "devices",
            Self::Rotate => "rotate",
            Self::Daylight => "daylight",
            Self::AssetShelf => "asset-shelf",
            Self::InspectFields => "inspect-fields",
            Self::SceneTree => "scene-tree",
            Self::SnapMagnet => "snap-magnet",
            Self::ScaleObject => "scale-object",
            Self::RotateObject => "rotate-object",
            Self::Play => "play",
            Self::Gamepad => "gamepad",
            Self::StepForward => "step-forward",
            Self::Camera => "camera",
            Self::Download => "download",
            Self::VolumeDown => "volume-down",
            Self::VolumeUp => "volume-up",
            Self::VolumeOff => "volume-off",
            Self::Flag => "flag",
            Self::Timer => "timer",
            Self::Power => "power",
            Self::Record => "record",
            Self::FitScreen => "fit-screen",
            Self::NavRecents => "nav-recents",
            Self::NavHome => "nav-home",
            Self::NavBack => "nav-back",
            Self::Star => "star",
            Self::StarFilled => "star-filled",
            Self::Slash => "slash",
            Self::AtSign => "at-sign",
            Self::FolderOpen => "folder-open",
            Self::Compass => "compass",
            Self::Sparkles => "sparkles",
            Self::ZoomIn => "zoom-in",
            Self::ZoomOut => "zoom-out",
            Self::ActualSize => "actual-size",
            Self::FrameBack => "frame-back",
            Self::FrameForward => "frame-forward",
            Self::Layers => "layers",
            Self::Mips => "mips",
            Self::Aperture => "aperture",
            Self::ToneCurve => "tone-curve",
            Self::Nodes => "nodes",
            Self::Undo => "undo",
            Self::Redo => "redo",
            Self::Scissors => "scissors",
            Self::Clipboard => "clipboard",
            Self::Arrange => "arrange",
            Self::Scatter => "scatter",
            Self::Eraser => "eraser",
            Self::Line => "line",
            Self::Bucket => "bucket",
            Self::Pipette => "pipette",
            Self::Move => "move",
            Self::Cylinder => "cylinder",
            Self::Sphere => "sphere",
            Self::Extrude => "extrude",
            Self::Inset => "inset",
            Self::Bevel => "bevel",
            Self::Union => "union",
            Self::Smooth => "smooth",
            Self::Mirror => "mirror",
            Self::Flame => "flame",
            Self::Onion => "onion",
            Self::Shrink => "shrink",
            Self::Expand => "expand",
            Self::ShadeTextured => "shade-textured",
            Self::Cone => "cone",
            Self::Torus => "torus",
            Self::Disc => "disc",
            Self::Pipe => "pipe",
            Self::Capsule => "capsule",
            Self::PlaneMesh => "plane-mesh",
            Self::LightPoint => "light-point",
            Self::LightSpot => "light-spot",
            Self::SelectArrow => "select-arrow",
            Self::QuadView => "quad-view",
            Self::SingleView => "single-view",
            Self::ShadeSolid => "shade-solid",
            Self::XRay => "x-ray",
            Self::WireOnShaded => "wire-on-shaded",
            Self::AxisLocal => "axis-local",
            Self::StandOn => "stand-on",
            Self::Marquee => "marquee",
            Self::Invert => "invert",
            Self::Film => "film",
            Self::PlayFilled => "play-filled",
            Self::PauseFilled => "pause-filled",
            Self::Repeat => "repeat",
            Self::Wave => "wave",
            Self::Ripple => "ripple",
            Self::Slip => "slip",
            Self::CutInTwo => "cut-in-two",
            Self::Diamond => "diamond",
            Self::Subtitles => "subtitles",
            Self::Transition => "transition",
            Self::Linked => "linked",
            Self::PreviousCut => "previous-cut",
            Self::NextCut => "next-cut",
            Self::Guides => "guides",
            Self::Sliders => "sliders",
            Self::Kit => "kit",
            Self::History => "history",
            Self::Headphones => "headphones",
            Self::Music => "music",
            Self::FocusPoint => "focus-point",
            Self::Lanes => "lanes",
            Self::Comp => "comp",
            Self::Ratio => "ratio",
            Self::Order => "order",
        }
    }

    /// The asset path GPUI loads.
    pub fn path(self) -> SharedString {
        format!("icons/{}.svg", self.name()).into()
    }

    /// The drawing, as SVG elements on a 24×24 grid.
    const fn body(self) -> &'static str {
        match self {
            Self::Pyramid => r##"<path d="m12 3 9 14-9 4-9-4Z"/><path d="M12 3v18"/>"##,
            Self::Prism => {
                r##"<path d="M4 8 15 4l5 4v9l-5 3-11-3Z"/><path d="M4 8l11 3 5-3"/><path d="M15 11v9"/>"##
            }
            Self::Helix => {
                r##"<path d="M19 4c0 3-14 2-14 5s14 2 14 5-14 2-14 6"/><path d="M5 4c0 1.4 3 1.9 6 2.4"/>"##
            }
            Self::PickVertex => {
                r##"<path d="m12 3 8 4.5v9L12 21l-8-4.5v-9Z"/><path d="m4 7.5 8 4.5 8-4.5"/><path d="M12 12v9"/><circle cx="12" cy="12" r="1.7" fill="#000" stroke="none"/><circle cx="12" cy="3" r="1.7" fill="#000" stroke="none"/><circle cx="4" cy="7.5" r="1.7" fill="#000" stroke="none"/><circle cx="20" cy="7.5" r="1.7" fill="#000" stroke="none"/>"##
            }
            Self::PickEdge => {
                r##"<path d="m12 3 8 4.5v9L12 21l-8-4.5v-9Z" opacity=".45"/><path d="m4 7.5 8 4.5 8-4.5" opacity=".45"/><path d="M12 12v9" stroke-width="3"/>"##
            }
            Self::PickFace => {
                r##"<path d="m4 7.5 8 4.5v9l-8-4.5Z" fill="#000"/><path d="m12 3 8 4.5v9L12 21"/><path d="M4 7.5 12 3"/><path d="m12 12 8-4.5"/>"##
            }
            Self::PickAny => {
                r##"<path d="m4 7.5 8 4.5v9l-8-4.5Z" fill="#000" fill-opacity=".45"/><path d="m12 3 8 4.5v9L12 21" opacity=".6"/><path d="M4 7.5 12 3"/><path d="m12 12 8-4.5" stroke-width="3"/><circle cx="12" cy="3.4" r="1.7" fill="#000" stroke="none"/>"##
            }
            Self::InsertLoop => {
                r##"<rect x="3" y="4" width="18" height="16" rx="1"/><path d="M3 12h18" opacity=".5"/><path d="M14 2v20" stroke-width="2.6"/>"##
            }
            Self::Bridge => {
                r##"<path d="M4 4v16" stroke-width="2.6"/><path d="M20 4v16" stroke-width="2.6"/><path d="M4 8h16"/><path d="M4 16h16"/>"##
            }
            Self::FillHole => {
                r##"<path d="m8 3 8 0 5 9-5 9H8l-5-9Z"/><path d="M9.5 7.5h5L17 12l-2.5 4.5h-5L7 12Z" fill="#000" stroke="none"/>"##
            }
            Self::MergePoints => {
                r##"<path d="M4 4l4.5 4.5M5.5 8.6h3V5.5"/><path d="m20 4-4.5 4.5M18.5 8.6h-3V5.5"/><path d="m4 20 4.5-4.5M5.5 15.4h3v3"/><path d="m20 20-4.5-4.5M18.5 15.4h-3v3"/><circle cx="12" cy="12" r="1.7" fill="#000" stroke="none"/>"##
            }
            Self::CollapseEdge => {
                r##"<path d="M3 12h5.5M6 9.5 8.5 12 6 14.5"/><path d="M21 12h-5.5M18 9.5 15.5 12l2.5 2.5"/><path d="M12 3v5M12 16v5"/><circle cx="12" cy="12" r="1.7" fill="#000" stroke="none"/>"##
            }
            Self::Chamfer => {
                r##"<path d="M9 4H4v16h16v-5"/><path d="M9 4 20 15"/><circle cx="9" cy="4" r="1.7" fill="#000" stroke="none"/><circle cx="20" cy="15" r="1.7" fill="#000" stroke="none"/>"##
            }
            Self::Connect => {
                r##"<rect x="4" y="4" width="16" height="16" rx="1"/><path d="M4 4 20 20" stroke-width="2.4"/><circle cx="4.5" cy="4.5" r="1.7" fill="#000" stroke="none"/><circle cx="19.5" cy="19.5" r="1.7" fill="#000" stroke="none"/>"##
            }
            Self::EvenOut => {
                r##"<path d="m3 17 4.5-9 4.5 7L16.5 6 21 14" opacity=".45"/><path d="M3 14c5-3.5 13-3.5 18 0" stroke-width="2.4"/>"##
            }
            Self::Poke => {
                r##"<rect x="4" y="4" width="16" height="16" rx="1"/><path d="m4 4 16 16M20 4 4 20"/><circle cx="12" cy="12" r="1.7" fill="#000" stroke="none"/>"##
            }
            Self::Divide => {
                r##"<rect x="4" y="4" width="16" height="16" rx="1"/><path d="M12 4v16M4 12h16"/>"##
            }
            Self::Triangles => {
                r##"<rect x="4" y="4" width="16" height="16" rx="1"/><path d="M4 20 20 4"/>"##
            }
            Self::Extract => {
                r##"<path d="M13 4H4v16h16v-9"/><rect x="13.5" y="3" width="7.5" height="7.5" rx="1" fill="#000" fill-opacity=".35"/>"##
            }
            Self::ExtrudeEach => {
                r##"<path d="M3 20h18"/><path d="M4.5 20v-7h4v7M15.5 20v-7h4v7"/><path d="M6.5 10V4M4.5 6l2-2 2 2M17.5 10V4M15.5 6l2-2 2 2"/>"##
            }
            Self::GrowPick => {
                r##"<rect x="9" y="9" width="6" height="6" rx="1" fill="#000"/><path d="M12 6V2.5M10.5 4 12 2.5 13.5 4M12 18v3.5M10.5 20l1.5 1.5 1.5-1.5M6 12H2.5M4 10.5 2.5 12 4 13.5M18 12h3.5M20 10.5l1.5 1.5-1.5 1.5"/>"##
            }
            Self::ShrinkPick => {
                r##"<rect x="9" y="9" width="6" height="6" rx="1"/><path d="M12 2.5V6M10.5 4.5 12 6l1.5-1.5M12 21.5V18M10.5 19.5 12 18l1.5 1.5M2.5 12H6M4.5 10.5 6 12l-1.5 1.5M21.5 12H18M19.5 10.5 18 12l1.5 1.5"/>"##
            }
            Self::EdgeLoop => {
                r##"<circle cx="12" cy="12" r="9" opacity=".5"/><ellipse cx="12" cy="12" rx="9" ry="3.5" stroke-width="2.4"/>"##
            }
            Self::EdgeRing => {
                r##"<circle cx="12" cy="12" r="9" opacity=".5"/><path d="M6.5 9.5v5M12 8.5v7M17.5 9.5v5" stroke-width="2.4"/>"##
            }
            Self::Perimeter => {
                r##"<path d="M9 3v18M15 3v18M3 9h18M3 15h18" opacity=".4"/><rect x="5" y="5" width="14" height="14" rx="1" stroke-width="2.4"/>"##
            }
            Self::WholePart => {
                r##"<path d="m12 3 8 4.5v9L12 21l-8-4.5v-9Z" fill="#000" fill-opacity=".3"/><path d="m4 7.5 8 4.5 8-4.5"/><path d="M12 12v9"/>"##
            }
            Self::PickPath => {
                r##"<path d="M5 18c4 0 3-6 7-6s3-6 7-6" stroke-dasharray="2.5 2.5"/><circle cx="5" cy="18" r="2.2" fill="#000" stroke-width="2.4"/><circle cx="19" cy="6" r="2.2" fill="#000" stroke-width="2.4"/>"##
            }
            Self::PickSimilar => {
                r##"<rect x="2.5" y="6" width="7" height="12" rx="1" stroke-width="2.4"/><rect x="14.5" y="6" width="7" height="12" rx="1" opacity=".6"/><path d="M11 10.5h2M11 13.5h2"/>"##
            }
            Self::SharpEdge => {
                r##"<path d="M3 18 12 6l9 12" opacity=".5"/><path d="M12 6v12" opacity=".5"/><path d="M8.5 10.7 12 6l3.5 4.7" stroke-width="2.6"/>"##
            }
            Self::PushPull => {
                r##"<circle cx="12" cy="12" r="2.2" fill="#000"/><path d="M12 8V3m0 0-2.5 2.5M12 3l2.5 2.5M12 16v5m0 0-2.5-2.5M12 21l2.5-2.5M8 12H3m0 0 2.5-2.5M3 12l2.5 2.5M16 12h5m0 0-2.5-2.5M21 12l-2.5 2.5"/>"##
            }
            Self::Humanoid => {
                r#"<circle cx="12" cy="4.5" r="2"/><path d="M12 7v7"/><path d="M6 9.5 12 8.5l6 1"/><path d="m9 21 3-7 3 7"/>"#
            }
            Self::IkChain => {
                r#"<circle cx="5" cy="19" r="1.6"/><circle cx="10" cy="8" r="1.6"/><path d="m5.7 17.5 3.6-8"/><path d="m11.4 8.9 5.4 5.2"/><circle cx="18.5" cy="15.5" r="3"/><path d="M18.5 11v1.5M18.5 18.5V20M14 15.5h1.5M21.5 15.5H23"/>"#
            }
            Self::Target => {
                r#"<circle cx="12" cy="12" r="7"/><circle cx="12" cy="12" r="2.5"/><path d="M12 2v4M12 18v4M2 12h4M18 12h4"/>"#
            }
            Self::SoftPick => {
                r##"<circle cx="12" cy="12" r="9" opacity=".3" stroke-dasharray="2.5 2.5"/><circle cx="12" cy="12" r="5.5" opacity=".6"/><circle cx="12" cy="12" r="2.2" fill="#000" stroke-width="2.4"/>"##
            }
            Self::SeeThrough => {
                r##"<rect x="3" y="3" width="11" height="11" rx="1" stroke-dasharray="3 2.4"/><rect x="10" y="10" width="11" height="11" rx="1"/>"##
            }
            Self::SubdivideEdge => {
                r##"<path d="M3 12h18"/><path d="M3 9v6M21 9v6"/><circle cx="9" cy="12" r="1.7" fill="#000" stroke="none"/><circle cx="15" cy="12" r="1.7" fill="#000" stroke="none"/>"##
            }
            Self::OffsetLoop => {
                r##"<path d="M3 12h18" stroke-width="2.6"/><path d="M3 6.5h18M3 17.5h18" stroke-dasharray="3 2.4"/>"##
            }
            Self::ConnectEdges => {
                r##"<rect x="4" y="4" width="16" height="16" rx="1"/><path d="M4 12h16" stroke-width="2.4"/><circle cx="4.5" cy="12" r="1.7" fill="#000" stroke="none"/><circle cx="19.5" cy="12" r="1.7" fill="#000" stroke="none"/>"##
            }
            Self::EdgeSplit => {
                r##"<path d="M10 4H4v16h6"/><path d="M14 4h6v16h-6"/><path d="M10 4v16M14 4v16" stroke-width="2.4"/>"##
            }
            Self::Rip => {
                r##"<path d="M4 4l6.5 8L4 20"/><path d="M20 4l-6.5 8 6.5 8"/><circle cx="10.5" cy="12" r="1.7" fill="#000" stroke="none"/><circle cx="13.5" cy="12" r="1.7" fill="#000" stroke="none"/>"##
            }
            Self::Dissolve => {
                r##"<rect x="4" y="4" width="16" height="16" rx="1"/><path d="M12 4v16" stroke-dasharray="2.2 2.6"/>"##
            }
            Self::DissolveVertex => {
                r##"<rect x="4" y="4" width="16" height="16" rx="1"/><path d="M12 4v5M12 15v5M4 12h5M15 12h5" stroke-dasharray="2 2"/><circle cx="12" cy="12" r="2.2"/>"##
            }
            Self::Unsubdivide => {
                r##"<rect x="3" y="3" width="18" height="18" rx="1" stroke-width="2.4"/><path d="M12 3v18M3 12h18" opacity=".35"/><path d="M8 8l3 3M16 8l-3 3M8 16l3-3M16 16l-3-3"/>"##
            }
            Self::TargetWeld => {
                r##"<circle cx="5" cy="19" r="1.7" fill="#000" stroke="none"/><circle cx="18" cy="6" r="2.6"/><path d="M6.5 17.5 15.5 8.5"/><path d="M10 8h5.5v5.5"/>"##
            }
            Self::Spin => {
                r##"<path d="M20 12a8 8 0 1 1-8-8"/><path d="m11 1.5 2.5 2.5-2.5 2.5"/><path d="M12 9v6" stroke-width="2.4"/><circle cx="12" cy="12" r="1" fill="#000" stroke="none"/>"##
            }
            Self::Screw => {
                r##"<path d="M12 2v20" opacity=".4"/><path d="M5 5.5 19 3M5 10.5l14-2.5M5 15.5 19 13M5 20.5 19 18" stroke-width="2"/>"##
            }
            Self::GridFill => {
                r##"<path d="M8 3h8l5 5v8l-5 5H8l-5-5V8Z" stroke-width="2.2"/><path d="M12 3v18M3 12h18M7.5 3.5v17M16.5 3.5v17" opacity=".45"/>"##
            }
            Self::BridgeLoops => {
                r##"<ellipse cx="5.5" cy="12" rx="2.5" ry="7.5" stroke-width="2.4"/><ellipse cx="18.5" cy="12" rx="2.5" ry="7.5" stroke-width="2.4"/><path d="M5.5 4.5h13M5.5 19.5h13M8 12h8" opacity=".55"/>"##
            }
            Self::MarkSharp => {
                r##"<path d="M3 18 12 6l9 12" stroke-width="2.6"/><path d="M8 20h8" opacity=".45"/>"##
            }
            Self::MarkSeam => {
                r##"<rect x="4" y="4" width="16" height="16" rx="1" opacity=".5"/><path d="M12 4v16" stroke-width="2.4"/><path d="M9.5 8h5M9.5 12h5M9.5 16h5"/>"##
            }
            Self::Crease => {
                r##"<path d="M3 17c4 0 5-7 9-7s5 7 9 7" opacity=".45"/><path d="M3 17 12 7l9 10" stroke-width="2.4"/>"##
            }
            Self::ClearMark => {
                r##"<path d="M4 18 15 5" stroke-width="2.4" opacity=".45"/><path d="m14 14 6 6M20 14l-6 6"/>"##
            }
            Self::Knife => {
                r##"<path d="M4 20 15.5 8.5l3-3a1.4 1.4 0 0 1 2 2l-3 3L8 20Z"/><path d="M3 15h4" opacity=".5"/><path d="M14 21h7" stroke-dasharray="2 2"/>"##
            }
            Self::MultiCut => {
                r##"<rect x="3" y="4" width="18" height="16" rx="1"/><path d="M3 9 12 15 21 11" stroke-width="2.4"/><circle cx="12" cy="15" r="1.7" fill="#000" stroke="none"/>"##
            }
            Self::Bisect => {
                r##"<rect x="6" y="6" width="12" height="12" rx="1"/><path d="M2 14 22 10" stroke-width="2.4"/>"##
            }
            Self::EdgeSlide => {
                r##"<path d="M4 4v16"/><path d="M20 4v16"/><path d="M4 4h16" opacity=".5"/><path d="M4 20h16" opacity=".5"/><path d="M9 4v16" stroke-width="2.6"/><path d="m13 12 4 0M15 10l2 2-2 2"/>"##
            }
            Self::VertexSlide => {
                r##"<path d="M3 19 21 5"/><circle cx="8" cy="15" r="2.2" fill="#000"/><path d="M13 14.5l4-3M15.8 15l1.2-3.5-3.5-.4"/>"##
            }
            Self::KeepFront => {
                r##"<rect x="5" y="4" width="14" height="8" rx="1"/><path d="M5 15h14M5 18h14" stroke-dasharray="2 2" opacity=".5"/><path d="M2 12h20" stroke-width="2.4"/>"##
            }
            Self::KeepBack => {
                r##"<path d="M5 6h14M5 9h14" stroke-dasharray="2 2" opacity=".5"/><rect x="5" y="12" width="14" height="8" rx="1"/><path d="M2 12h20" stroke-width="2.4"/>"##
            }
            Self::FillCut => {
                r##"<path d="M5 20V8a7 4 0 0 1 14 0v12"/><ellipse cx="12" cy="8" rx="7" ry="3" fill="#000" stroke="none" opacity=".35"/><ellipse cx="12" cy="8" rx="7" ry="3"/>"##
            }
            Self::ModArray => {
                r##"<rect x="2" y="8" width="6" height="8" rx="1"/><rect x="9" y="8" width="6" height="8" rx="1"/><rect x="16" y="8" width="6" height="8" rx="1" stroke-dasharray="2 2"/>"##
            }
            Self::ModSolidify => {
                r##"<path d="M3 10 9 5h12l-6 5Z"/><path d="M3 10v5h12v-5"/><path d="M15 15l6-5V5"/>"##
            }
            Self::ModWireframe => {
                r##"<rect x="3" y="3" width="18" height="18" rx="1"/><rect x="8" y="8" width="8" height="8" rx=".5"/><path d="m3 3 5 5M21 3l-5 5M3 21l5-5M21 21l-5-5"/>"##
            }
            Self::ModScrew => {
                r##"<path d="M12 2v20" stroke-dasharray="2 2"/><path d="M6 5c0-2 12-2 12 0s-12 2-12 4.5 12 2 12 4.5-12 2-12 4.5 12 2 12 0"/>"##
            }
            Self::ModDisplace => {
                r##"<path d="M2 18c2.5-6 4.5-6 7 0s4.5 6 7 0 3.5-5 6-2"/><path d="M9 11V4M16 13V7"/><path d="m7 6 2-2 2 2M14 9l2-2 2 2"/>"##
            }
            Self::ModWeld => {
                r##"<circle cx="4.5" cy="12" r="2"/><circle cx="19.5" cy="12" r="2"/><path d="M7.5 12h2.5M14 12h2.5"/><path d="m8.5 9.5 2.5 2.5-2.5 2.5M15.5 9.5 13 12l2.5 2.5"/>"##
            }
            Self::ModShrinkwrap => {
                r##"<rect x="7" y="7" width="10" height="10" rx="1"/><circle cx="12" cy="12" r="10" stroke-dasharray="2.5 2.5"/><path d="m5 5 2 2M19 5l-2 2M5 19l2-2M19 19l-2-2"/>"##
            }
            Self::ModDecimate => {
                r##"<path d="M3 20 12 4l9 16Z"/><path d="M7.5 12h9M12 20l-4.5-8M12 20l4.5-8" stroke-dasharray="2 2"/>"##
            }
            Self::Separate => {
                r##"<path d="M3 9h8v11H3Z"/><path d="M14 3h7v7h-7Z"/><path d="m11 9 3-3" stroke-dasharray="2 2"/>"##
            }
            Self::JoinParts => {
                r##"<path d="M3 3h7v7H3Z"/><path d="M14 14h7v7h-7Z"/><path d="M10 6.5h4.5V14"/><path d="m12.5 12 2 2 2-2"/>"##
            }
            Self::Plus => r#"<path d="M5 12h14"/><path d="M12 5v14"/>"#,
            Self::Search => r#"<circle cx="11" cy="11" r="7"/><path d="m20 20-4-4"/>"#,
            Self::ChevronDown => r#"<path d="m6 9 6 6 6-6"/>"#,
            Self::ChevronUp => r#"<path d="m18 15-6-6-6 6"/>"#,
            Self::ChevronLeft => r#"<path d="m15 18-6-6 6-6"/>"#,
            Self::ChevronRight => r#"<path d="m9 18 6-6-6-6"/>"#,
            Self::Close => r#"<path d="M18 6 6 18"/><path d="m6 6 12 12"/>"#,
            Self::PanelLeft => {
                r#"<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M9 3v18"/>"#
            }
            Self::PanelBottom => {
                r#"<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M3 15h18"/>"#
            }
            Self::FocusView => {
                r#"<path d="M3 8V5a2 2 0 0 1 2-2h3M16 3h3a2 2 0 0 1 2 2v3M21 16v3a2 2 0 0 1-2 2h-3M8 21H5a2 2 0 0 1-2-2v-3"/><rect width="8" height="8" x="8" y="8" rx="1"/>"#
            }
            Self::PanelRight => {
                r#"<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M15 3v18"/>"#
            }
            Self::ArrowUp => r#"<path d="m5 12 7-7 7 7"/><path d="M12 19V5"/>"#,
            Self::Stop => {
                r##"<rect x="6" y="6" width="12" height="12" rx="2" fill="#000" stroke="none"/>"##
            }
            Self::Mic => {
                r#"<rect x="9" y="2" width="6" height="13" rx="3"/><path d="M19 10v2a7 7 0 0 1-14 0v-2"/><path d="M12 19v3"/>"#
            }
            Self::Terminal => {
                r#"<path d="M6 9l3 3-3 3m6 0h5"/><rect x="2" y="4" width="20" height="16" rx="3"/>"#
            }
            Self::Folder => {
                r#"<path d="M2.5 7V6a2 2 0 0 1 2-2H9l3 3h7.5a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-15a2 2 0 0 1-2-2Z"/><path d="M3 10h18"/>"#
            }
            Self::FolderPlus => {
                r#"<path d="M12 10v6"/><path d="M9 13h6"/><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/>"#
            }
            Self::Globe => {
                r#"<circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20"/><path d="M2 12h20"/>"#
            }
            Self::Gauge => r#"<path d="m12 14 4-4"/><path d="M3.34 19a10 10 0 1 1 17.32 0"/>"#,
            Self::Filter => r#"<path d="M3 6h18"/><path d="M7 12h10"/><path d="M10 18h4"/>"#,
            Self::Ellipsis => {
                r##"<circle cx="5" cy="12" r="1.6" fill="#000" stroke="none"/><circle cx="12" cy="12" r="1.6" fill="#000" stroke="none"/><circle cx="19" cy="12" r="1.6" fill="#000" stroke="none"/>"##
            }
            Self::Minimize => r#"<path d="M6 12h12"/>"#,
            Self::Maximize => r#"<rect width="12" height="12" x="6" y="6" rx="1.5"/>"#,
            Self::Restore => {
                r#"<rect width="10" height="10" x="5" y="9" rx="1.5"/><path d="M9 6.5V6a1 1 0 0 1 1-1h7.5A1.5 1.5 0 0 1 19 6.5V14a1 1 0 0 1-1 1h-.5"/>"#
            }
            Self::Check => r#"<path d="M20 6 9 17l-5-5"/>"#,
            Self::Circle => r#"<circle cx="12" cy="12" r="9"/>"#,
            Self::CircleCheck => {
                r#"<circle cx="12" cy="12" r="9"/><path d="m8.5 12 2.5 2.5 4.5-5"/>"#
            }
            Self::Loader => r#"<path d="M21 12a9 9 0 1 1-6.2-8.56"/>"#,
            Self::Columns => {
                r#"<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M12 3v18"/>"#
            }
            Self::Archive => {
                r#"<rect width="20" height="5" x="2" y="3" rx="1"/><path d="M4 8v11a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8"/><path d="M10 12h4"/>"#
            }
            Self::Grid => {
                r#"<rect width="7" height="7" x="3" y="3" rx="1"/><rect width="7" height="7" x="14" y="3" rx="1"/><rect width="7" height="7" x="14" y="14" rx="1"/><rect width="7" height="7" x="3" y="14" rx="1"/>"#
            }
            Self::Message => {
                r#"<path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/>"#
            }
            Self::File => {
                r#"<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/>"#
            }
            Self::ListTodo => {
                r#"<rect x="3" y="5" width="6" height="6" rx="1"/><path d="m3 17 2 2 4-4"/><path d="M13 6h8"/><path d="M13 12h8"/><path d="M13 18h8"/>"#
            }
            Self::Diff => r#"<path d="M12 3v12"/><path d="M6 9h12"/><path d="M6 20h12"/>"#,
            Self::AlertCircle => {
                r#"<circle cx="12" cy="12" r="9"/><path d="M12 8v4"/><path d="M12 16h.01"/>"#
            }
            Self::Info => {
                r#"<circle cx="12" cy="12" r="9"/><path d="M12 16v-4"/><path d="M12 8h.01"/>"#
            }
            Self::Switch => {
                r#"<path d="M8 3 4 7l4 4"/><path d="M4 7h16"/><path d="m16 21 4-4-4-4"/><path d="M20 17H4"/>"#
            }
            Self::Branch => {
                r#"<path d="M6 3v12"/><circle cx="18" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="M18 9a9 9 0 0 1-9 9"/>"#
            }
            Self::Trash => {
                r#"<path d="M3 6h18"/><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6"/><path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/>"#
            }
            Self::List => {
                r#"<path d="M8 6h13"/><path d="M8 12h13"/><path d="M8 18h13"/><path d="M3 6h.01"/><path d="M3 12h.01"/><path d="M3 18h.01"/>"#
            }
            Self::Refresh => {
                r#"<path d="M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/>"#
            }
            Self::FoldVertical => r#"<path d="m7 20 5-5 5 5"/><path d="m7 4 5 5 5-5"/>"#,
            Self::UnfoldVertical => r#"<path d="m7 15 5 5 5-5"/><path d="m7 9 5-5 5 5"/>"#,
            Self::Laptop => {
                r#"<rect x="4" y="4" width="16" height="12" rx="2"/><path d="M2 18.5h20l-1.5 1.5h-17Z"/>"#
            }
            // A diamond, as Claude marks its subagents.
            Self::Agent => {
                r#"<path d="M12 3 21 12 12 21 3 12Z"/><path d="M12 8 16 12 12 16 8 12Z"/>"#
            }
            Self::Plug => {
                r#"<path d="M9 2v6"/><path d="M15 2v6"/><path d="M6 8h12v4a6 6 0 0 1-12 0Z"/><path d="M12 18v4"/>"#
            }
            Self::ArrowLeft => r#"<path d="m12 19-7-7 7-7"/><path d="M19 12H5"/>"#,
            Self::Eye => {
                r#"<path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12z"/><circle cx="12" cy="12" r="3"/>"#
            }
            Self::EyeOff => {
                r#"<path d="M9.9 5.2A10 10 0 0 1 12 5c6.5 0 10 7 10 7a17 17 0 0 1-2.3 3.2"/><path d="M6.6 6.6C3.7 8.4 2 12 2 12s3.5 7 10 7a9.6 9.6 0 0 0 5.4-1.6"/><path d="M9.9 9.9a3 3 0 0 0 4.2 4.2"/><path d="m2 2 20 20"/>"#
            }
            Self::ExternalLink => {
                r#"<path d="M15 3h6v6"/><path d="M10 14 21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/>"#
            }
            Self::Settings => {
                r#"<path d="M10 2.5h4l.6 2.4 2 .9 2.2-1.2 2.7 3-1.3 2 .6 2.4 1.2 1.2-1.6 3.7-2.5-.1-1.7 1.6-.3 2.4-4 .8-1.3-2-2.2-.7-2.2 1-2.8-3 1.2-2.2-.6-2.2L2 11l1.4-3.8 2.5.1L8 5.6Z"/><circle cx="12" cy="12" r="3.2"/>"#
            }
            Self::Palette => {
                r##"<path d="M12 3a9 9 0 0 0 0 18c1 0 1.7-.7 1.7-1.6 0-.5-.2-.9-.5-1.2a1.7 1.7 0 0 1 1.3-2.9H17a4 4 0 0 0 4-4c0-4.6-4-8.3-9-8.3Z"/><circle cx="7.5" cy="11" r="1.2" fill="#000" stroke="none"/><circle cx="10" cy="7" r="1.2" fill="#000" stroke="none"/><circle cx="14.5" cy="7" r="1.2" fill="#000" stroke="none"/>"##
            }
            Self::Layout => {
                r#"<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M3 10h18"/><path d="M10 10v11"/>"#
            }
            Self::ArrowRight => r#"<path d="m12 5 7 7-7 7"/><path d="M5 12h14"/>"#,
            Self::Code => {
                r#"<path d="m8 7-5 5 5 5"/><path d="m16 7 5 5-5 5"/><path d="m14 4-4 16"/>"#
            }
            Self::Monitor => {
                r#"<rect width="18" height="12" x="3" y="4" rx="2"/><path d="M8 20h8"/><path d="M12 16v4"/>"#
            }
            Self::Sun => {
                r#"<circle cx="12" cy="12" r="4"/><path d="M12 2v2"/><path d="M12 20v2"/><path d="M2 12h2"/><path d="M20 12h2"/><path d="m4.9 4.9 1.4 1.4"/><path d="m17.7 17.7 1.4 1.4"/><path d="m4.9 19.1 1.4-1.4"/><path d="m17.7 6.3 1.4-1.4"/>"#
            }
            Self::Moon => r#"<path d="M20 14.5A8.5 8.5 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5Z"/>"#,
            Self::Type => r#"<path d="M4 7V5h16v2"/><path d="M12 5v14"/><path d="M9 19h6"/>"#,
            Self::Square => r#"<rect width="18" height="18" x="3" y="3" rx="2"/>"#,
            Self::ChevronsLeft => r#"<path d="m11 17-5-5 5-5"/><path d="m18 17-5-5 5-5"/>"#,
            Self::ChevronsRight => r#"<path d="m6 17 5-5-5-5"/><path d="m13 17 5-5-5-5"/>"#,
            Self::AlertTriangle => {
                r#"<path d="M10.3 3.9 2.4 17.6A2 2 0 0 0 4.1 20.6h15.8a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0Z"/><path d="M12 9.5v4"/><path d="M12 17h.01"/>"#
            }
            Self::Upload => {
                r#"<path d="M12 15V3.5M7 8.5l5-5 5 5M3 15v3a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-3"/>"#
            }
            Self::Tiles => {
                r#"<rect width="8" height="18" x="3" y="3" rx="1.5"/><rect width="8" height="7.5" x="13" y="3" rx="1.5"/><rect width="8" height="7.5" x="13" y="13.5" rx="1.5"/>"#
            }
            Self::Dock => {
                r#"<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M14 10h-4V6"/><path d="m10 10 7-7"/><path d="M3 15h18"/>"#
            }
            Self::More => {
                r#"<circle cx="5" cy="12" r="1.2"/><circle cx="12" cy="12" r="1.2"/><circle cx="19" cy="12" r="1.2"/>"#
            }
            Self::Pencil => {
                r#"<path d="M16.9 3.6a2.1 2.1 0 0 1 3 3L8.5 18 4 19.5 5.5 15Z"/><path d="m14.5 6 3 3"/>"#
            }
            Self::InkArrow => r#"<path d="M5 19 19 5"/><path d="M10 5h9v9"/>"#,
            Self::Zap => r#"<path d="M13 2 4 14h7l-1 8 9-12h-7Z"/>"#,
            Self::Key => {
                r#"<circle cx="7.5" cy="15.5" r="4.5"/><path d="m10.7 12.3 9.3-9.3"/><path d="m16 7 3 3"/><path d="m18.5 4.5 2 2"/>"#
            }
            Self::Shield => {
                r#"<path d="M12 3 4.5 6v5.5c0 4.6 3.1 8.2 7.5 9.5 4.4-1.3 7.5-4.9 7.5-9.5V6Z"/>"#
            }
            Self::Bell => {
                r#"<path d="M6 9a6 6 0 0 1 12 0c0 6 2.5 7.5 2.5 7.5h-17S6 15 6 9Z"/><path d="M10.3 20a2 2 0 0 0 3.4 0"/>"#
            }
            Self::Keyboard => {
                r#"<rect width="20" height="14" x="2" y="5" rx="2"/><path d="M6 9h.01"/><path d="M10 9h.01"/><path d="M14 9h.01"/><path d="M18 9h.01"/><path d="M8 15h8"/>"#
            }
            Self::Lock => {
                r#"<rect width="16" height="11" x="4" y="10" rx="2"/><path d="M8 10V7a4 4 0 0 1 8 0v3"/>"#
            }
            Self::Return => r#"<path d="m9 10-5 5 5 5"/><path d="M20 4v7a4 4 0 0 1-4 4H4"/>"#,
            // Eight short arcs on the r=9 ring.
            Self::CircleDashed => {
                r#"<path d="M10.4 3.14a9 9 0 0 1 3.2 0"/><path d="M17.1 4.6a9 9 0 0 1 2.3 2.3"/><path d="M20.86 10.4a9 9 0 0 1 0 3.2"/><path d="M19.4 17.1a9 9 0 0 1-2.3 2.3"/><path d="M13.6 20.86a9 9 0 0 1-3.2 0"/><path d="M6.9 19.4a9 9 0 0 1-2.3-2.3"/><path d="M3.14 13.6a9 9 0 0 1 0-3.2"/><path d="M4.6 6.9a9 9 0 0 1 2.3-2.3"/>"#
            }
            Self::ShieldCheck => {
                r#"<path d="M12 3 4.5 6v5.5c0 4.6 3.1 8.2 7.5 9.5 4.4-1.3 7.5-4.9 7.5-9.5V6Z"/><path d="m9 12 2 2 4-4"/>"#
            }
            Self::Brain => {
                r#"<path d="M12 5.5a3 3 0 0 0-5.4-1.8A3 3 0 0 0 4 8.2a3.2 3.2 0 0 0 .3 5.3A3.4 3.4 0 0 0 8 19a3 3 0 0 0 4-.8Z"/><path d="M12 5.5a3 3 0 0 1 5.4-1.8A3 3 0 0 1 20 8.2a3.2 3.2 0 0 1-.3 5.3A3.4 3.4 0 0 1 16 19a3 3 0 0 1-4-.8Z"/><path d="M12 5.5v12.7"/><path d="M8 10.5a2 2 0 0 1 2 2"/><path d="M16 10.5a2 2 0 0 0-2 2"/>"#
            }
            Self::WrapText => {
                r#"<path d="M3 6h18"/><path d="M3 12h15a3 3 0 1 1 0 6h-4"/><path d="m16 16-2 2 2 2"/><path d="M3 18h7"/>"#
            }
            Self::Copy => {
                r#"<rect width="13" height="13" x="8" y="8" rx="2"/><path d="M4 16a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2"/>"#
            }
            Self::Rewind => {
                r#"<path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/>"#
            }
            Self::Fork => {
                r#"<circle cx="6" cy="5" r="2.5"/><circle cx="18" cy="5" r="2.5"/><circle cx="12" cy="19" r="2.5"/><path d="M6 7.5v1a3 3 0 0 0 3 3h6a3 3 0 0 0 3-3v-1"/><path d="M12 11.5v5"/>"#
            }
            Self::ArrowDown => r#"<path d="M12 5v14"/><path d="m19 12-7 7-7-7"/>"#,
            Self::FileCode => {
                r#"<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="m10 13-2 2 2 2"/><path d="m14 17 2-2-2-2"/>"#
            }
            Self::FileText => {
                r#"<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="M8 13h8"/><path d="M8 17h5"/>"#
            }
            Self::Pause => {
                r#"<rect x="6" y="4" width="4" height="16" rx="1"/><rect x="14" y="4" width="4" height="16" rx="1"/>"#
            }
            Self::Wireframe => {
                r#"<path d="M3 20 12 4l9 16Z"/><path d="M7.5 12h9"/><path d="M12 20 7.5 12"/><path d="m12 20 4.5-8"/>"#
            }
            Self::Normals => {
                r#"<path d="M3 20h18"/><path d="M7 20V9"/><path d="m4.5 11.5 2.5-2.5 2.5 2.5"/><path d="M17 20V6"/><path d="m14.5 8.5 2.5-2.5 2.5 2.5"/>"#
            }
            Self::Checker => {
                r#"<rect x="3" y="3" width="18" height="18" rx="2"/><path d="M3 9h6V3"/><path d="M9 9h6v6H9z"/><path d="M15 15h6"/><path d="M15 21v-6"/><path d="M15 3v6h6"/><path d="M3 15h6v6"/>"#
            }
            Self::Bounds => {
                r#"<path d="M3 8V5a2 2 0 0 1 2-2h3"/><path d="M16 3h3a2 2 0 0 1 2 2v3"/><path d="M21 16v3a2 2 0 0 1-2 2h-3"/><path d="M8 21H5a2 2 0 0 1-2-2v-3"/><rect x="8" y="8" width="8" height="8" rx="1"/>"#
            }
            Self::Bone => {
                r#"<circle cx="12" cy="4.5" r="2"/><circle cx="6" cy="12" r="2"/><circle cx="18" cy="12" r="2"/><circle cx="12" cy="19.5" r="2"/><path d="M10.6 6 7.4 10.5"/><path d="m13.4 6 3.2 4.5"/><path d="M12 6.5v11"/>"#
            }
            Self::AxisUp => {
                r#"<path d="M12 3v9"/><path d="m8.5 6.5 3.5-3.5 3.5 3.5"/><path d="M8 15h8l-8 6h8"/>"#
            }
            Self::Shine => {
                r#"<circle cx="12" cy="12" r="9"/><path d="M8 9.5a4.5 4.5 0 0 1 3-2.5"/><circle cx="8.6" cy="7.9" r="0.6" fill="currentColor"/>"#
            }
            Self::Cube => {
                r#"<path d="M21 8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16Z"/><path d="m3.3 7 8.7 5 8.7-5"/><path d="M12 22V12"/>"#
            }
            Self::FileImage => {
                r#"<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><circle cx="10" cy="12" r="1.5"/><path d="m20 17-3.1-3.1a2 2 0 0 0-2.8 0L7 21"/>"#
            }
            Self::Smartphone => {
                r#"<rect width="12" height="20" x="6" y="2" rx="2.5"/><path d="M11 18h2"/>"#
            }
            Self::Devices => {
                r#"<path d="M8 5V4.5A1.5 1.5 0 0 1 9.5 3h10A1.5 1.5 0 0 1 21 4.5v13a1.5 1.5 0 0 1-1.5 1.5H14"/><rect width="8" height="13" x="3" y="8" rx="1.8"/><path d="M6.5 18h1"/>"#
            }
            Self::Play => r#"<path d="M7 4.5v15l12-7.5z"/>"#,
            Self::Gamepad => {
                r#"<path d="M6 11h4"/><path d="M8 9v4"/><path d="M15 12h.01"/><path d="M18 10h.01"/><path d="M17.32 5H6.68a4 4 0 0 0-3.98 3.59l-.9 7.2A2.6 2.6 0 0 0 4.4 18.7c.9 0 1.73-.48 2.18-1.26L7.6 15.7a2 2 0 0 1 1.73-1h5.34a2 2 0 0 1 1.73 1l1.02 1.74a2.52 2.52 0 0 0 2.18 1.26 2.6 2.6 0 0 0 2.6-2.91l-.9-7.2A4 4 0 0 0 17.32 5z"/>"#
            }
            Self::StepForward => r#"<path d="M6 5v14l9-7z"/><path d="M18 5v14"/>"#,
            Self::NavBack => r#"<path d="M15.5 5.8 7 12l8.5 6.2z"/>"#,
            Self::NavHome => r#"<circle cx="12" cy="12" r="6.5"/>"#,
            Self::NavRecents => r#"<rect width="12" height="12" x="6" y="6" rx="2.6"/>"#,
            Self::FitScreen => {
                r#"<path d="M4 9V6.5A2.5 2.5 0 0 1 6.5 4H9"/><path d="M15 4h2.5A2.5 2.5 0 0 1 20 6.5V9"/><path d="M20 15v2.5a2.5 2.5 0 0 1-2.5 2.5H15"/><path d="M9 20H6.5A2.5 2.5 0 0 1 4 17.5V15"/>"#
            }
            Self::Record => {
                r##"<circle cx="12" cy="12" r="8.5"/><circle cx="12" cy="12" r="3.6" fill="#000"/>"##
            }
            Self::Power => r#"<path d="M12 3.5v8"/><path d="M7 6.6a7.5 7.5 0 1 0 10 0"/>"#,
            Self::VolumeUp => {
                r#"<path d="M4 9.5v5h3.5L12 18.5v-13L7.5 9.5z"/><path d="M15.5 9a4.2 4.2 0 0 1 0 6"/><path d="M18 6.5a7.8 7.8 0 0 1 0 11"/>"#
            }
            Self::VolumeOff => {
                r#"<path d="M4 9.5v5h3.5L12 18.5v-13L7.5 9.5z"/><path d="m16 9.5 5 5"/><path d="m21 9.5-5 5"/>"#
            }
            Self::Flag => r#"<path d="M5 21V4"/><path d="M5 4.5h11l-2.5 4 2.5 4H5"/>"#,
            Self::Timer => {
                r#"<circle cx="12" cy="13.5" r="7.5"/><path d="M12 13.5V10"/><path d="M10 2.5h4"/><path d="m18.5 7 1.5-1.5"/>"#
            }
            Self::VolumeDown => {
                r#"<path d="M5.5 9.5v5H9l4.5 4v-13L9 9.5z"/><path d="M17 9a4.2 4.2 0 0 1 0 6"/>"#
            }
            Self::Download => {
                r#"<path d="M12 4v11"/><path d="m7.5 10.5 4.5 4.5 4.5-4.5"/><path d="M4.5 16v2.5A1.5 1.5 0 0 0 6 20h12a1.5 1.5 0 0 0 1.5-1.5V16"/>"#
            }
            Self::Camera => {
                r#"<path d="M4 8.5A1.5 1.5 0 0 1 5.5 7h2l1.5-2.5h6L16.5 7h2A1.5 1.5 0 0 1 20 8.5v9a1.5 1.5 0 0 1-1.5 1.5h-13A1.5 1.5 0 0 1 4 17.5z"/><circle cx="12" cy="13" r="3.2"/>"#
            }
            Self::RotateObject => {
                r#"<path d="M4 10a8 8 0 1 1 2 8M4 5v5h5"/><circle cx="12" cy="12" r="2"/>"#
            }
            Self::ScaleObject => {
                r#"<rect x="3" y="12" width="9" height="9" rx="1.5"/><path d="M11 3h10v10M21 3 9 15M3 8V4a1 1 0 0 1 1-1h3m9 18h4a1 1 0 0 0 1-1v-3"/>"#
            }
            Self::SnapMagnet => {
                r#"<path d="M4 4h5v10a3 3 0 0 0 6 0V4h5v10a8 8 0 0 1-16 0zM4 9h5m6 0h5"/>"#
            }
            Self::SceneTree => {
                r#"<rect x="3" y="3" width="7" height="5" rx="1.5"/><rect x="13" y="10" width="8" height="4" rx="1"/><rect x="13" y="17" width="8" height="4" rx="1"/><path d="M6 8v9a2 2 0 0 0 2 2h5m-7-7h7"/>"#
            }
            Self::InspectFields => {
                r#"<path d="M3 6h3m4 0h11M3 12h11m4 0h3M3 18h5m4 0h9"/><circle cx="8" cy="6" r="2"/><circle cx="16" cy="12" r="2"/><circle cx="10" cy="18" r="2"/>"#
            }
            Self::AssetShelf => {
                r#"<path d="m4 7 8-4 8 4-8 4zM4 7v8l8 4 8-4V7m-8 4v8M2 17v3a1 1 0 0 0 1 1h18a1 1 0 0 0 1-1v-3"/>"#
            }
            Self::Daylight => {
                r#"<path d="M2 16h20M5 20h14M6 16a6 6 0 0 1 12 0M12 3v3M4 6l2 2m14-2-2 2M2 11l1.5.5M22 11l-1.5.5"/>"#
            }
            Self::Rotate => {
                r#"<rect width="8" height="13" x="8" y="5.5" rx="2"/><path d="M4 13.5A8.5 8.5 0 0 0 9 20"/><path d="M5.6 19.6 9 20l.4-3.4"/><path d="M20 10.5A8.5 8.5 0 0 0 15 4"/><path d="M18.4 4.4 15 4l-.4 3.4"/>"#
            }
            Self::Star => {
                r#"<path d="M12 2.5l2.9 5.9 6.5.9-4.7 4.6 1.1 6.5L12 17.3l-5.8 3.1 1.1-6.5L2.6 9.3l6.5-.9z"/>"#
            }
            Self::StarFilled => {
                r##"<path d="M12 2.5l2.9 5.9 6.5.9-4.7 4.6 1.1 6.5L12 17.3l-5.8 3.1 1.1-6.5L2.6 9.3l6.5-.9z" fill="#000"/>"##
            }
            Self::Slash => r#"<path d="M15.5 4 8.5 20"/>"#,
            Self::AtSign => {
                r#"<circle cx="12" cy="12" r="4"/><path d="M16 8v5a3 3 0 0 0 6 0v-1a10 10 0 1 0-4 8"/>"#
            }
            Self::FolderOpen => {
                r#"<path d="m6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2"/>"#
            }
            Self::Compass => {
                r#"<circle cx="12" cy="12" r="10"/><path d="m16.24 7.76-1.8 5.4a2 2 0 0 1-1.28 1.28l-5.4 1.8 1.8-5.4a2 2 0 0 1 1.28-1.28z"/>"#
            }
            Self::Sparkles => {
                r#"<path d="M9.94 15.5A2 2 0 0 0 8.5 14.06l-6.13-1.58a.5.5 0 0 1 0-.96L8.5 9.94A2 2 0 0 0 9.94 8.5l1.58-6.13a.5.5 0 0 1 .96 0L14.06 8.5A2 2 0 0 0 15.5 9.94l6.13 1.58a.5.5 0 0 1 0 .96L15.5 14.06a2 2 0 0 0-1.44 1.44l-1.58 6.13a.5.5 0 0 1-.96 0z"/><path d="M20 3v4"/><path d="M22 5h-4"/>"#
            }
            Self::ZoomIn => {
                r#"<circle cx="11" cy="11" r="7"/><path d="m20 20-4-4"/><path d="M11 8v6"/><path d="M8 11h6"/>"#
            }
            Self::ZoomOut => {
                r#"<circle cx="11" cy="11" r="7"/><path d="m20 20-4-4"/><path d="M8 11h6"/>"#
            }
            Self::ActualSize => {
                r#"<rect x="3" y="5" width="18" height="14" rx="2"/><path d="M8 10v5"/><path d="M7 10.5 8 10"/><path d="M16 10v5"/><path d="M15 10.5l1-.5"/><path d="M12 10.5v.01"/><path d="M12 14.5v.01"/>"#
            }
            Self::FrameBack => r#"<path d="M6 5v14"/><path d="M18 5.5v13L9 12z"/>"#,
            Self::FrameForward => r#"<path d="M18 5v14"/><path d="M6 5.5v13L15 12z"/>"#,
            Self::Layers => r#"<path d="m12 3 9 5-9 5-9-5z"/><path d="m3 13 9 5 9-5"/>"#,
            Self::Mips => {
                r#"<rect x="3" y="3" width="10" height="10" rx="1"/><rect x="15" y="9" width="6" height="6" rx="1"/><rect x="15" y="17" width="4" height="4" rx="1"/><rect x="9" y="16" width="5" height="5" rx="1"/>"#
            }
            Self::Aperture => {
                r#"<circle cx="12" cy="12" r="9"/><path d="m14.3 3.3-2.6 8.8"/><path d="m20.6 9.4-8 3.3"/><path d="m17.4 19-5-6.6"/><path d="m8.5 20.3 3.2-8"/><path d="M3.3 12.6l8.6-.4"/><path d="M6.6 4.8l5.2 7.4"/>"#
            }
            Self::ToneCurve => {
                r#"<path d="M4 20h16"/><path d="M4 4v16"/><path d="M4 20c6 0 6-15 16-15"/>"#
            }
            Self::Nodes => {
                r#"<rect x="3" y="4" width="7" height="6" rx="1.5"/><rect x="3" y="14" width="7" height="6" rx="1.5"/><rect x="15" y="9" width="6" height="6" rx="1.5"/><path d="M10 7c3 0 2 5 5 5"/><path d="M10 17c3 0 2-5 5-5"/>"#
            }
            Self::Undo => r#"<path d="M9 14 4 9l5-5"/><path d="M4 9h10.5a5.5 5.5 0 0 1 0 11H11"/>"#,
            Self::Redo => {
                r#"<path d="m15 14 5-5-5-5"/><path d="M20 9H9.5a5.5 5.5 0 0 0 0 11H13"/>"#
            }
            Self::Scissors => {
                r#"<circle cx="6" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="M20 4 8.1 15.9"/><path d="M14.5 14.5 20 20"/><path d="M8.1 8.1 12 12"/>"#
            }
            Self::Clipboard => {
                r#"<rect x="8" y="2" width="8" height="4" rx="1"/><path d="M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2"/>"#
            }
            Self::Arrange => {
                r#"<rect x="3" y="4" width="7" height="5" rx="1"/><rect x="3" y="15" width="7" height="5" rx="1"/><rect x="14" y="4" width="7" height="5" rx="1"/><rect x="14" y="15" width="7" height="5" rx="1"/>"#
            }
            Self::Eraser => {
                r#"<path d="m7 20-3.6-3.6a2 2 0 0 1 0-2.8L13 4a2 2 0 0 1 2.8 0l4.6 4.6a2 2 0 0 1 0 2.8L11.8 20"/><path d="M7 20h13"/><path d="m8.5 8.5 7.5 7.5"/>"#
            }
            Self::Line => r#"<path d="M5 19 19 5"/>"#,
            Self::Bucket => {
                r#"<path d="m18.5 11-7.8-7.8-7.4 7.4a2 2 0 0 0 0 2.8l5 5a2 2 0 0 0 2.8 0Z"/><path d="m5 2 5 5"/><path d="M2.8 12.5H17"/><path d="M21.5 19a1.9 1.9 0 1 1-3.8 0c0-1.5 1.9-3.5 1.9-3.5s1.9 2 1.9 3.5Z"/>"#
            }
            Self::Pipette => {
                r#"<path d="m3 21 1-1h3l9-9"/><path d="M4 20v-3l9-9"/><path d="m14.5 6 3.2-3.2a2.2 2.2 0 0 1 3.5 3.5L18 9.5l.5.5a1.8 1.8 0 0 1-3 2.5L11.5 9A1.8 1.8 0 0 1 14 6Z"/>"#
            }
            Self::Move => {
                r#"<path d="M12 3v18"/><path d="M3 12h18"/><path d="m9 6 3-3 3 3"/><path d="m9 18 3 3 3-3"/><path d="m6 9-3 3 3 3"/><path d="m18 9 3 3-3 3"/>"#
            }
            Self::Cylinder => {
                r#"<ellipse cx="12" cy="5" rx="7" ry="2.5"/><path d="M5 5v14c0 1.4 3.1 2.5 7 2.5s7-1.1 7-2.5V5"/>"#
            }
            Self::Sphere => {
                r#"<circle cx="12" cy="12" r="9"/><path d="M3 12c0 1.7 4 3 9 3s9-1.3 9-3"/><path d="M12 3c-1.7 0-3 4-3 9s1.3 9 3 9"/>"#
            }
            Self::Extrude => {
                r#"<path d="M4 14h16v6H4Z"/><path d="M8 14V9h8v5"/><path d="M12 6V2"/><path d="m10 4 2-2 2 2"/>"#
            }
            Self::Inset => {
                r#"<rect x="3" y="3" width="18" height="18" rx="1"/><rect x="8" y="8" width="8" height="8"/><path d="m3.5 3.5 4.5 4.5"/><path d="m20.5 3.5-4.5 4.5"/><path d="m3.5 20.5 4.5-4.5"/><path d="m20.5 20.5-4.5-4.5"/>"#
            }
            Self::Bevel => r#"<path d="M4 20V4h9l7 7v9Z"/><path d="M8 20V8h3.5l4.5 4.5V20"/>"#,
            Self::Union => r#"<path d="M4 4h10v5h6v11H10v-5H4Z"/>"#,
            Self::Smooth => {
                r#"<path d="M3 3h18v18H3Z" stroke-dasharray="2 3"/><circle cx="12" cy="12" r="7"/>"#
            }
            Self::Mirror => {
                r#"<path d="M12 3v18" stroke-dasharray="2 3"/><path d="M9 6v12H3Z"/><path d="M15 6v12h6Z"/>"#
            }
            Self::Flame => {
                r#"<path d="M12 3c1 4 5 5.5 5 10.5a5 5 0 0 1-10 0c0-2 1-3 2-4 .3 1.500 1 2.200 1.800 2.500C10.500 9 10.500 6 12 3Z"/>"#
            }
            Self::Onion => r#"<circle cx="9" cy="12" r="6"/><circle cx="15" cy="12" r="6"/>"#,
            Self::Shrink => {
                r##"<path d="M20 4l-6 6"/><path d="M14 5v5h5"/><path d="m4 20 6-6"/><path d="M10 19v-5H5"/>"##
            }
            Self::Expand => {
                r##"<path d="m14 10 6-6"/><path d="M15 4h5v5"/><path d="m10 14-6 6"/><path d="M9 20H4v-5"/>"##
            }
            Self::ShadeTextured => {
                r##"<circle cx="12" cy="12" r="9"/><path d="M12 3a9 9 0 0 1 9 9h-9Z" fill="#000"/><path d="M12 21a9 9 0 0 1-9-9h9Z" fill="#000"/>"##
            }
            Self::Cone => {
                r#"<path d="M12 3 4.5 18"/><path d="m12 3 7.5 15"/><ellipse cx="12" cy="18" rx="7.5" ry="2.8"/>"#
            }
            Self::Torus => {
                r#"<ellipse cx="12" cy="12" rx="9.5" ry="6"/><path d="M8 11.300c1 1.3 2.4 1.9 4 1.900s3-.6 4-1.9"/><path d="M9.2 12.400c.7-.7 1.7-1.1 2.8-1.100s2.1.4 2.8 1.1"/>"#
            }
            Self::Disc => {
                r#"<ellipse cx="12" cy="12" rx="9.5" ry="4.5"/><path d="M12 12h9.5"/><path d="M12 12 5.5 8.8"/><path d="M12 12l-4 4"/>"#
            }
            Self::Pipe => {
                r#"<ellipse cx="12" cy="6" rx="7.5" ry="3"/><ellipse cx="12" cy="6" rx="3.5" ry="1.3"/><path d="M4.5 6v12c0 1.7 3.4 3 7.5 3s7.5-1.3 7.5-3V6"/>"#
            }
            Self::Capsule => {
                r#"<path d="M7 8a5 5 0 0 1 10 0v8a5 5 0 0 1-10 0Z"/><path d="M7 8c0 1.1 2.2 2 5 2s5-.9 5-2"/>"#
            }
            Self::PlaneMesh => {
                r#"<path d="m12 6 9.5 6-9.5 6-9.5-6Z"/><path d="m7.2 9 9.6 6"/><path d="m16.8 9-9.6 6"/>"#
            }
            Self::LightPoint => {
                r#"<path d="M9 17.500c0-2-2.5-3.2-2.5-6.800a5.5 5.5 0 0 1 11 0c0 3.6-2.5 4.8-2.5 6.800Z"/><path d="M9.5 21h5"/>"#
            }
            Self::LightSpot => {
                r#"<path d="M9 3h6l1 5H8Z"/><path d="M8 8 4 19"/><path d="m16 8 4 11"/><ellipse cx="12" cy="19" rx="8" ry="2.2"/>"#
            }
            Self::SelectArrow => r#"<path d="m5 3 14 8.5-6.2 1.300L9.5 19Z"/>"#,
            Self::QuadView => {
                r#"<rect x="3" y="3" width="18" height="18" rx="2"/><path d="M12 3v18"/><path d="M3 12h18"/>"#
            }
            Self::SingleView => {
                r#"<rect x="3" y="3" width="18" height="18" rx="2"/><path d="m8 16 4-9 4 9"/><path d="M9.5 13h5"/>"#
            }
            Self::ShadeSolid => {
                r##"<circle cx="12" cy="12" r="9"/><path d="M12 3a9 9 0 0 1 0 18c3.5-4.5 3.5-13.5 0-18Z" fill="#000"/>"##
            }
            Self::XRay => {
                r#"<rect x="3" y="7" width="14" height="14" rx="1.5" stroke-dasharray="2.5 2.5"/><rect x="7" y="3" width="14" height="14" rx="1.5"/>"#
            }
            Self::WireOnShaded => {
                r#"<circle cx="12" cy="12" r="9"/><path d="M3 12h18"/><path d="M12 3c-5 4.5-5 13.5 0 18"/><path d="M12 3c5 4.5 5 13.5 0 18"/>"#
            }
            Self::AxisLocal => {
                r#"<path d="M9 15V4"/><path d="m6.5 6.5 2.5-2.5 2.5 2.5"/><path d="M9 15h11"/><path d="m17.5 12.5 2.5 2.5-2.5 2.5"/><path d="m9 15-5 5"/><circle cx="9" cy="15" r="1.5"/>"#
            }
            Self::StandOn => {
                r#"<path d="M7 4h10v9H7Z"/><path d="M3 20h18"/><path d="M12 13v5"/><path d="m9.8 16 2.2 2.2 2.2-2.2"/>"#
            }
            Self::Marquee => {
                r#"<path d="M4 4h16v16H4Z" stroke-dasharray="3 2.7"/><path d="m10 9 6 3.6-2.7.6-1.3 2.500Z"/>"#
            }
            Self::Invert => {
                r##"<rect x="3" y="3" width="18" height="18" rx="2"/><path d="M21 3 3 21h16a2 2 0 0 0 2-2Z" fill="#000"/>"##
            }
            Self::Scatter => {
                r#"<circle cx="6" cy="17" r="1.5"/><circle cx="11" cy="10" r="1.5"/><circle cx="18" cy="14" r="1.5"/><circle cx="16" cy="5" r="1.5"/><circle cx="5" cy="6" r="1.5"/><circle cx="13" cy="19" r="1.5"/>"#
            }
            Self::Film => {
                r##"<rect width="18" height="16" x="3" y="4" rx="2.5"/><path d="M7.5 4v16M16.5 4v16M3 9.3h4.5M3 14.7h4.5M16.5 9.3H21M16.5 14.7H21"/>"##
            }
            Self::PlayFilled => {
                r##"<path d="M7.4 4.9v14.2a1 1 0 0 0 1.53.85l11.2-7.1a1 1 0 0 0 0-1.7L8.93 4.05A1 1 0 0 0 7.4 4.900Z" fill="#000" stroke-width="1"/>"##
            }
            Self::PauseFilled => {
                r##"<rect x="5.6" y="4" width="4.4" height="16" rx="1.4" fill="#000" stroke="none"/><rect x="14" y="4" width="4.4" height="16" rx="1.4" fill="#000" stroke="none"/>"##
            }
            Self::Repeat => {
                r##"<path d="m17 2.5 3.5 3.5L17 9.5"/><path d="M3.5 11.5V10a4 4 0 0 1 4-4h13"/><path d="M7 21.5 3.5 18 7 14.5"/><path d="M20.5 12.5V14a4 4 0 0 1-4 4h-13"/>"##
            }
            Self::Wave => r##"<path d="M3 10.5v3M7.5 7.5v9M12 4v16M16.5 8v8M21 10.5v3"/>"##,
            Self::Ripple => {
                r##"<path d="M4.500 5v14"/><path d="M9 12h11"/><path d="m16 8 4 4-4 4"/>"##
            }
            Self::Slip => {
                r##"<path d="M4 5v14M20 5v14"/><path d="M8 12h8"/><path d="M10.5 9.5 8 12l2.5 2.5M13.5 9.5 16 12l-2.5 2.5"/>"##
            }
            Self::CutInTwo => {
                r##"<path d="M12 3v18"/><path d="M8.5 7H5a2 2 0 0 0-2 2v6a2 2 0 0 0 2 2h3.5M15.5 7H19a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2h-3.5"/>"##
            }
            Self::Diamond => r##"<path d="M12 3.8 20.2 12 12 20.2 3.8 12Z"/>"##,
            Self::Subtitles => {
                r##"<rect width="18" height="14" x="3" y="5" rx="2.5"/><path d="M7 15h5M15 15h2M7 11.2h2M12 11.2h5"/>"##
            }
            Self::Transition => {
                r##"<rect width="18" height="14" x="3" y="5" rx="2.5"/><path d="M3.8 18.2 20.2 5.8"/><path d="M4 14.5 16 5.5M8 19l12.5-9.4" opacity=".45"/>"##
            }
            Self::Linked => {
                r##"<path d="M9 17H7A5 5 0 0 1 7 7h2"/><path d="M15 7h2a5 5 0 0 1 0 10h-2"/><path d="M8 12h8"/>"##
            }
            Self::PreviousCut => r##"<path d="M6 6v12"/><path d="m17 17-5.5-5L17 7"/>"##,
            Self::NextCut => r##"<path d="M18 6v12"/><path d="m7 17 5.5-5L7 7"/>"##,
            Self::Guides => {
                r##"<rect width="18" height="18" x="3" y="3" rx="2.5"/><path d="M9 3v18M15 3v18M3 9h18M3 15h18" opacity=".6"/>"##
            }
            Self::Sliders => {
                r##"<path d="M4 7h9M18 7h2M4 17h2M11 17h9"/><circle cx="15.5" cy="7" r="2.5"/><circle cx="8.5" cy="17" r="2.5"/>"##
            }
            Self::Kit => {
                r##"<rect width="18" height="12" x="3" y="8" rx="2.5"/><path d="M8.5 8V6.5A2.5 2.5 0 0 1 11 4h2a2.5 2.5 0 0 1 2.5 2.5V8M3 13.5h18M12 12v3"/>"##
            }
            Self::History => {
                r##"<circle cx="6" cy="5.5" r="2.2"/><circle cx="6" cy="18.5" r="2.2"/><circle cx="17" cy="9.5" r="2.2"/><path d="M6 7.7v8.600M17 11.7c0 3.3-5 2.6-9.3 5.2"/>"##
            }
            Self::Headphones => {
                r##"<path d="M4 14v-2a8 8 0 0 1 16 0v2"/><rect x="3" y="14" width="4.5" height="6" rx="1.5"/><rect x="16.5" y="14" width="4.5" height="6" rx="1.5"/>"##
            }
            Self::Music => {
                r##"<path d="M9 17.5v-12l11-2v12"/><circle cx="6.5" cy="17.5" r="2.5"/><circle cx="17.5" cy="15.5" r="2.5"/>"##
            }
            Self::FocusPoint => {
                r##"<circle cx="12" cy="12" r="7.5"/><circle cx="12" cy="12" r="1.6" fill="#000" stroke="none"/><path d="M12 2.5v3M12 18.5v3M2.5 12h3M18.5 12h3"/>"##
            }
            Self::Lanes => {
                r##"<path d="M3 6.5h9M7 12h12M4 17.5h7M15 17.5h5" stroke-width="2.6"/>"##
            }
            Self::Comp => {
                r##"<rect width="18" height="18" x="3" y="3" rx="3"/><path d="M7.5 8.5h9M7.5 12h9M7.5 15.5h5"/>"##
            }
            Self::Ratio => {
                r##"<path d="M6.500 16H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2h12a2 2 0 0 1 2 2v1.500"/><rect x="10" y="11.5" width="11" height="8" rx="1.8"/>"##
            }
            Self::Order => {
                r#"<path d="m3 16 4 4 4-4"/><path d="M7 20V4"/><path d="M12 5h9"/><path d="M12 11h6.500"/><path d="M12 17h4"/>"#
            }
        }
    }

    /// The whole SVG document.
    pub fn svg_source(self) -> String {
        wrap(self.body())
    }
}

fn wrap(body: &str) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">{body}</svg>"##
    )
}

/// A 16 px icon. Set its colour with `.text_color(...)`; it draws nothing without one.
pub fn icon(icon: Icon) -> Svg {
    svg().path(icon.path()).flex_none().size(px(16.))
}

/// Path of a progress ring filled to `percent` (0–100), drawn as an arc.
/// Pair it with [`ring_track_path`] in a fainter colour underneath.
pub fn ring_path(percent: u8) -> SharedString {
    format!("icons/ring-{}.svg", percent.min(100)).into()
}

/// The full circle behind a progress ring.
pub fn ring_track_path() -> SharedString {
    "icons/ring-track.svg".into()
}

fn ring_source(percent: u8) -> String {
    let p = f32::from(percent.min(100)) / 100.;
    let (cx, cy, r) = (12., 12., 8.);
    let body = if p >= 0.999 {
        format!(r#"<circle cx="{cx}" cy="{cy}" r="{r}" stroke-width="3"/>"#)
    } else if p <= 0.0 {
        String::new()
    } else {
        let angle = p * std::f32::consts::TAU;
        let x = cx + r * angle.sin();
        let y = cy - r * angle.cos();
        let large = u8::from(p > 0.5);
        format!(
            r#"<path d="M{cx} {top} A{r} {r} 0 {large} 1 {x:.3} {y:.3}" stroke-width="3" stroke-linecap="butt"/>"#,
            top = cy - r
        )
    };
    wrap(&body)
}

/// Serves `icons/<name>.svg` and the progress rings.
pub struct Assets;

impl gpui::AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(svg) = crate::avatars::load(path).or_else(|| crate::logos::load(path)) {
            return Ok(Some(Cow::Borrowed(svg)));
        }
        let Some(name) = path.strip_prefix("icons/").and_then(|p| p.strip_suffix(".svg")) else {
            return Ok(None);
        };
        if name == "ring-track" {
            let body = r#"<circle cx="12" cy="12" r="8" stroke-width="3"/>"#;
            return Ok(Some(Cow::Owned(wrap(body).into_bytes())));
        }
        if let Some(percent) = name.strip_prefix("ring-").and_then(|p| p.parse::<u8>().ok()) {
            return Ok(Some(Cow::Owned(ring_source(percent).into_bytes())));
        }
        Ok(Icon::ALL
            .iter()
            .find(|icon| icon.name() == name)
            .map(|icon| Cow::Owned(icon.svg_source().into_bytes())))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        if path.trim_end_matches('/') == "icons" || path.is_empty() {
            Ok(Icon::ALL.iter().map(|icon| icon.path()).collect())
        } else {
            Ok(Vec::new())
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::AssetSource;

    use super::*;

    #[test]
    fn every_icon_is_served_and_named_uniquely() {
        let mut names: Vec<&str> = Icon::ALL.iter().map(|icon| icon.name()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), Icon::ALL.len());
        for icon in Icon::ALL {
            let bytes = Assets.load(&icon.path()).expect("load").expect("icon");
            let text = String::from_utf8(bytes.into_owned()).expect("utf8");
            assert!(text.starts_with("<svg") && text.ends_with("</svg>"), "{}", icon.name());
        }
        assert!(Assets.load("icons/nope.svg").expect("load").is_none());
        assert!(Assets.load("other/plus.svg").expect("load").is_none());
    }

    #[test]
    fn rings_are_generated() {
        assert!(Assets.load(&ring_path(42)).expect("load").is_some());
        assert!(Assets.load(&ring_path(100)).expect("load").is_some());
        assert!(Assets.load(&ring_track_path()).expect("load").is_some());
        assert_eq!(ring_path(250), SharedString::from("icons/ring-100.svg"));
        assert!(ring_source(75).contains(" 1 1 "), "large arc past half");
    }
}
