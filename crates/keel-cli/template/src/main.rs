//! {{name}}, a Keel game. Instructions for agents are in AGENTS.md.

mod sim;
mod view;

fn main() {
    keel_app::launch::<view::View>(keel_app::Config::new("{{name}}"));
}
