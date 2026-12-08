mod assistant;
mod audit;
mod books;
mod chart;
mod contacts;
mod documents;
mod entries;
mod items;
mod members;
mod periods;
mod reports;

pub use audit::*;
pub use books::*;
pub use chart::*;
pub use contacts::*;
pub use documents::*;
pub use entries::*;
pub use items::*;
pub use members::*;
pub use periods::*;
pub use reports::*;

use crate::Mount;

/// Every area's operations, mounted under `books`.
#[rustfmt::skip]
pub const BOOKS: Mount = Mount {
    key: "books",
    areas: &[
        assistant::AREA.named("assistant"),
        audit::AREA.named("audit"),
        books::AREA.named("books"),
        chart::AREA.named("chart"),
        contacts::AREA.named("contacts"),
        documents::AREA.named("documents"),
        entries::AREA.named("entries"),
        items::AREA.named("items"),
        members::AREA.named("members"),
        periods::AREA.named("periods"),
        reports::AREA.named("reports"),
    ],
};
