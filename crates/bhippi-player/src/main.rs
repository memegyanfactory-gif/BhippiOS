//! `bhippi-player`: the player as its own program (tests, exported games).

fn main() {
    bhippi_player::run(std::env::args().skip(1).collect());
}
