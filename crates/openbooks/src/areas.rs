mod assistant;
mod audit;
mod books;
mod chart;
mod contacts;
mod documents;
mod entries;
mod files;
mod items;
mod members;
mod periods;
mod reports;
mod sales;
mod years;

pub use audit::*;
pub use books::*;
pub use chart::*;
pub use contacts::*;
pub use documents::*;
pub use entries::*;
pub use files::*;
pub use items::*;
pub use members::*;
pub use periods::*;
pub use reports::*;
pub use sales::*;
pub use years::*;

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
        files::AREA.named("files"),
        items::AREA.named("items"),
        members::AREA.named("members"),
        periods::AREA.named("periods"),
        reports::AREA.named("reports"),
        sales::AREA.named("sales"),
        years::AREA.named("years"),
    ],
};
