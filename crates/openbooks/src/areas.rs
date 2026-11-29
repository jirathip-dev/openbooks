mod assistant;
mod audit;
mod books;
mod chart;
mod entries;
mod items;
mod members;

pub use audit::*;
pub use books::*;
pub use chart::*;
pub use entries::*;
pub use items::*;
pub use members::*;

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
        entries::AREA.named("entries"),
        items::AREA.named("items"),
        members::AREA.named("members"),
    ],
};
