use std::error::Error;
use std::fs;
use std::path::Path;
use std::process::Command;

#[test]
fn the_site_example_writes_the_hero_page_with_no_script() -> Result<(), Box<dyn Error>> {
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("site");
    let status = Command::new(env!("CARGO"))
        .args(["run", "-q", "--locked", "--example", "site", "--manifest-path"])
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"))
        .arg("--")
        .arg(&out)
        .status()?;
    assert!(status.success(), "{status}");
    let html = fs::read_to_string(out.join("index.html"))?;
    assert!(!html.contains("<script"), "{html}");
    for want in [
        "href=\"https://openbooks-demo.fly.dev\"",
        "Try it",
        "href=\"https://openbooks-preview.fly.dev\"",
        "Preview next release",
        "Self-host",
        "That server is not ready yet",
        "href=\"https://github.com/jirathip-dev/openbooks/releases\"",
        "<link rel=\"stylesheet\" href=\"blocks.css\">",
        "#f4efe4",
        "#24497a",
        "#1a1814",
    ] {
        assert!(html.contains(want), "{want} not in {html}");
    }
    for gone in ["DATABASE_URL", "cargo install openbooks-server"] {
        assert!(!html.contains(gone), "{gone} in {html}");
    }
    let css = fs::read_to_string(out.join("blocks.css"))?;
    assert_eq!(css, blocks::web::CSS);
    Ok(())
}
