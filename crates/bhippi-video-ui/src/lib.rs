//! What is seen of videos (`docs/video-plan.md` §14): the viewer for a
//! finished file, the wall of all videos of a project, later the timeline.
//!
//! - [`film_view`]: one film, with everything to look at it closely;
//! - [`wall`]: all videos of a folder side by side;
//! - [`cut`]: a video that is open, shared by all who show or change it;
//! - [`line`]: its timeline;
//! - [`desk`]: the pane around it, with the picture, the buttons and the comps;
//! - [`library`]: what can be put into a video, beside its picture;
//! - [`thing`]: what each of these does when it is clicked or let go;
//! - [`settings`]: how that is changed which is chosen;
//! - [`studio`]: wall, desk and film in one pane, as the app shows them;
//! - [`text`]: the video as text, in the place of its timeline;
//! - [`sheet`]: the window for exports, [`exports`]: those that are made, and
//!   [`jobs`]: how far they are, on cards;
//! - [`stage`]: the player's process and its pictures;
//! - [`copies`]: looks and editing copies, made in the background;
//! - [`words`]: times, sizes and shapes as people read them.
//!
//! The player and the maker of copies are this same program, started once
//! more: its `main` calls [`run_if_asked`] before anything else.

pub mod agents;
mod comes;
pub mod copies;
pub mod cut;
pub mod desk;
mod dust;
pub mod exports;
mod eyes;
pub mod film_view;
mod jobs;
pub mod library;
pub mod line;
mod little;
mod loud;
mod parts;
pub mod settings;
mod sheet;
pub mod stage;
mod strip;
pub mod studio;
pub mod text;
pub mod thing;
mod tiles;
pub mod wall;
mod who;
pub mod words;

pub use bhippi_film::reader::{SOUNDS, is_sound};
pub use desk::{Desk, DeskEvent};
pub use film_view::{FilmEvent, FilmView};
pub use loud::{loudness, set_loudness};
pub use stage::set_limit;
pub use studio::{Studio, StudioEvent};
pub use wall::{FILMS, Wall, WallEvent, is_film};

/// Plays, or makes copies, if this process was started for that. What comes
/// back is what it ends with.
pub fn run_if_asked() -> Option<i32> {
    let mut args = std::env::args().skip(1);
    match args.next()?.as_str() {
        stage::PLAY => Some(match stage::play(&args.next()?) {
            Ok(()) => 0,
            Err(why) => {
                eprintln!("{why}");
                1
            }
        }),
        copies::COPY => {
            copies::make();
            Some(0)
        }
        exports::EXPORT => {
            exports::make();
            Some(0)
        }
        agents::LOOK => {
            agents::look();
            Some(0)
        }
        _ => None,
    }
}
