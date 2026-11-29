use std::error::Error;
use std::fs;
use std::path::PathBuf;

use blocks::site::{self, Head, Look, Site};
use blocks::theme::PerMode;
use blocks::{Built, guard};

const HERO: &str = include_str!("../../site/hero.json");
const LIGHT: &str = include_str!("../../../../web/theme/light.json");
const DARK: &str = include_str!("../../../../web/theme/dark.json");
const STYLE: &str = include_str!("../../../../web/theme/style.json");

fn main() -> Result<(), Box<dyn Error>> {
    let out = std::env::args()
        .nth(1)
        .map_or_else(|| PathBuf::from("target/site"), PathBuf::from);
    let screen = Built::new(serde_json::from_str(HERO)?);
    let seen = guard::lint(&screen, &[]);
    if !seen.is_empty() {
        return Err(format!("the hero page fails the Blocks guard: {seen:?}").into());
    }
    let look = Look {
        schemes: PerMode {
            light: serde_json::from_str(LIGHT)?,
            dark: serde_json::from_str(DARK)?,
        },
        style: serde_json::from_str(STYLE)?,
    };
    let page = site::page(
        &screen,
        &Site {
            head: Head {
                title: "openbooks: open double-entry accounting",
                description: "Open double-entry accounting: books, receivables, payables and projects. Try the demo or run your own.",
                canonical: "https://jirathip-dev.github.io/openbooks/",
                image: None,
                lang: "en",
            },
            look: &look,
            css: &["blocks.css"],
            action: "",
            live: None,
        },
    );
    fs::create_dir_all(&out)?;
    fs::write(out.join("index.html"), page + "\n")?;
    fs::write(out.join("blocks.css"), blocks::web::CSS)?;
    Ok(())
}
