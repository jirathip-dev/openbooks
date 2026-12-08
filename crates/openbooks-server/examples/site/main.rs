use std::error::Error;
use std::path::PathBuf;

mod page;

fn main() -> Result<(), Box<dyn Error>> {
    let out = std::env::args()
        .nth(1)
        .map_or_else(|| PathBuf::from("target/site"), PathBuf::from);
    page::write(&out)
}
