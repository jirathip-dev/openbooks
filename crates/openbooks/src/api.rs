pub use openbooks_core::{Field, JsonType, Never, Page, Scalar, Schema, Shape};
use openbooks_core::{OrgId, Word};
use sqlx::PgConnection;

use crate::{Ask, Error, Pack, Reply, Serve, Work};

/// How an operation reaches its callers: a read or a write offered as a tool, a read or a write closed to tools, or the closed route that calls a tool, whose audit row is the tool's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Read,
    Write,
    ClosedRead,
    Closed,
    Call,
}

/// One route, made only by `read!`, `write!`, `closed_read!`, `closed!` or `call!`, with the word it needs and the shapes it takes and answers.
#[doc = "```compile_fail,E0451"]
#[doc = "use openbooks::{Kind, Operation, Schema};"]
#[doc = "let undeclared = Operation { kind: Kind::Read, name: \"x\", word: openbooks_core::Word::Read, about: \"x\", input: Vec::new, output: || Schema::Nothing, creates: false };"]
#[doc = "```"]
#[derive(Debug, Clone, Copy)]
pub struct Operation {
    kind: Kind,
    name: &'static str,
    word: Word,
    about: &'static str,
    input: fn() -> Vec<Field>,
    output: fn() -> Schema,
    creates: bool,
}

impl Operation {
    #[doc(hidden)]
    pub const fn declared(
        kind: Kind,
        name: &'static str,
        word: Word,
        about: &'static str,
        input: fn() -> Vec<Field>,
        output: fn() -> Schema,
    ) -> Self {
        Self {
            kind,
            name,
            word,
            about,
            input,
            output,
            creates: false,
        }
    }

    /// Marks a write that makes something: it takes an `Idempotency-Key`, and the same key and body answer once.
    #[must_use]
    pub const fn creates(self) -> Self {
        Self { creates: true, ..self }
    }

    pub fn is_create(&self) -> bool {
        self.creates
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    pub fn name(&self) -> &'static str {
        self.name
    }

    pub fn word(&self) -> Word {
        self.word
    }

    pub fn about(&self) -> &'static str {
        self.about
    }

    pub fn input(&self) -> Vec<Field> {
        (self.input)()
    }

    pub fn output(&self) -> Schema {
        (self.output)()
    }

    pub fn is_tool(&self) -> bool {
        matches!(self.kind, Kind::Read | Kind::Write)
    }

    pub fn is_read(&self) -> bool {
        matches!(self.kind, Kind::Read | Kind::ClosedRead)
    }

    pub fn is_write(&self) -> bool {
        matches!(self.kind, Kind::Write | Kind::Closed)
    }
}

/// One area of a mount: its operations, the function that answers its tools and what it sets up when a company opens.
#[derive(Debug, Clone, Copy)]
pub struct Area {
    name: &'static str,
    operations: &'static [Operation],
    serve: Serve,
    open: Option<Open>,
}

/// What an area sets up for a new company, in the transaction that opens it.
pub type Open = for<'c> fn(&'c mut PgConnection, OrgId, &'c dyn Pack) -> Work<'c, ()>;

impl Area {
    /// An area with these operations, no tool to answer and nothing to set up.
    pub const fn of(operations: &'static [Operation]) -> Self {
        Self {
            name: "",
            operations,
            serve: no_tool,
            open: None,
        }
    }

    #[must_use]
    pub const fn open(self, open: Open) -> Self {
        Self {
            open: Some(open),
            ..self
        }
    }

    #[must_use]
    pub const fn serve(self, serve: Serve) -> Self {
        Self { serve, ..self }
    }

    #[must_use]
    pub const fn named(self, name: &'static str) -> Self {
        Self { name, ..self }
    }

    pub fn name(&self) -> &'static str {
        self.name
    }

    pub fn operations(&self) -> &'static [Operation] {
        self.operations
    }

    pub(crate) fn answers(&self) -> Serve {
        self.serve
    }

    pub(crate) async fn open_for(&self, db: &mut PgConnection, org: OrgId, pack: &dyn Pack) -> Result<(), Error> {
        match self.open {
            Some(open) => open(db, org, pack).await,
            None => Ok(()),
        }
    }
}

fn no_tool(Ask { tool, .. }: Ask<'_>) -> Work<'_, Reply> {
    Box::pin(async move { Err(Error::NoSuchTool(tool.to_owned())) })
}

/// The areas a host mounts under one key; `openapi` writes their document.
#[derive(Debug, Clone, Copy)]
pub struct Mount {
    pub key: &'static str,
    pub areas: &'static [Area],
}

impl Mount {
    pub fn operations(&self) -> impl Iterator<Item = &'static Operation> {
        self.areas.iter().flat_map(Area::operations)
    }
}

#[doc(hidden)]
#[macro_export]
macro_rules! operation {
    ($kind:ident, $name:literal, $word:expr, $about:literal, { $($field:ident: $ty:ty = $doc:literal),* $(,)? } -> $out:ty) => {
        $crate::Operation::declared(
            $crate::Kind::$kind,
            $name,
            $word,
            $about,
            || vec![$($crate::Field { name: stringify!($field), about: $doc, schema: <$ty as $crate::Shape>::schema() }),*],
            <$out as $crate::Shape>::schema,
        )
    };
}

#[macro_export]
macro_rules! read {
    ($($t:tt)*) => { $crate::operation!(Read, $($t)*) };
}

#[macro_export]
macro_rules! write {
    ($($t:tt)*) => { $crate::operation!(Write, $($t)*) };
}

#[macro_export]
macro_rules! closed_read {
    ($($t:tt)*) => { $crate::operation!(ClosedRead, $($t)*) };
}

#[macro_export]
macro_rules! closed {
    ($($t:tt)*) => { $crate::operation!(Closed, $($t)*) };
}

#[macro_export]
macro_rules! call {
    ($($t:tt)*) => { $crate::operation!(Call, $($t)*) };
}
