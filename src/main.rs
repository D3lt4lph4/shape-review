//! The `shape` program: its command line is in `cli`.

mod cli;

fn main() -> anyhow::Result<()> {
    cli::run()
}
