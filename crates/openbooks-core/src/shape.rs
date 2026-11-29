use std::time::SystemTime;

/// The shape of a value on the wire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Schema {
    Nothing,
    Scalar(Scalar),
    Words(Vec<&'static str>),
    Object(Vec<Field>),
    Maybe(Box<Schema>),
    Page(Box<Schema>),
    Never(Box<Schema>),
}

/// One value as JSON Schema says it: its type, and the format, least value and decimal scale it has, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scalar {
    pub json: JsonType,
    pub format: Option<&'static str>,
    pub minimum: Option<i64>,
    pub scale: Option<i64>,
}

/// The JSON type a scalar is written as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsonType {
    String,
    Integer,
    Boolean,
}

impl Scalar {
    pub const TEXT: Self = Self::of(JsonType::String);
    pub const FLAG: Self = Self::of(JsonType::Boolean);
    pub const WHOLE: Self = Self::integer("int32", 0);
    pub const ID: Self = Self::integer("int64", 1);
    pub const INSTANT: Self = Self::text("date-time");

    const fn of(json: JsonType) -> Self {
        Self {
            json,
            format: None,
            minimum: None,
            scale: None,
        }
    }

    /// A string in this format.
    pub const fn text(format: &'static str) -> Self {
        Self {
            format: Some(format),
            ..Self::of(JsonType::String)
        }
    }

    /// A whole number in this format, from `minimum` up.
    pub const fn integer(format: &'static str, minimum: i64) -> Self {
        Self {
            format: Some(format),
            minimum: Some(minimum),
            ..Self::of(JsonType::Integer)
        }
    }

    /// The same number read with `scale` decimal places.
    #[must_use]
    pub const fn scaled(self, scale: i64) -> Self {
        Self {
            scale: Some(scale),
            ..self
        }
    }
}

/// A named field of an object with what it means.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub name: &'static str,
    pub about: &'static str,
    pub schema: Schema,
}

/// A type that says its own shape on the wire.
pub trait Shape {
    fn schema() -> Schema;
}

/// One page of a list, with the cursor to pass as `after` for the next page while there is one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next: Option<String>,
}

/// A value of the never tier: a person may see it, a tool's answer never carries it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Never<T>(pub T);

impl Shape for () {
    fn schema() -> Schema {
        Schema::Nothing
    }
}

impl Shape for String {
    fn schema() -> Schema {
        Schema::Scalar(Scalar::TEXT)
    }
}

impl Shape for bool {
    fn schema() -> Schema {
        Schema::Scalar(Scalar::FLAG)
    }
}

impl Shape for u16 {
    fn schema() -> Schema {
        Schema::Scalar(Scalar::WHOLE)
    }
}

impl Shape for i64 {
    fn schema() -> Schema {
        Schema::Scalar(Scalar::ID)
    }
}

impl Shape for SystemTime {
    fn schema() -> Schema {
        Schema::Scalar(Scalar::INSTANT)
    }
}

impl<T: Shape> Shape for Option<T> {
    fn schema() -> Schema {
        Schema::Maybe(Box::new(T::schema()))
    }
}

impl<T: Shape> Shape for Page<T> {
    fn schema() -> Schema {
        Schema::Page(Box::new(T::schema()))
    }
}

impl<T: Shape> Shape for Never<T> {
    fn schema() -> Schema {
        Schema::Never(Box::new(T::schema()))
    }
}
