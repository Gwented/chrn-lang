//! # document
//!
//! Provides static documentation tables and the [`Document`] type for hover content.
//!
//! Five tables are exposed as `pub static` arrays:
//!
//! | Constant              | Indexed by                  | Length |
//! |-----------------------|-----------------------------|--------|
//! | [`KEYWORD_DOCS`]      | `Keyword as usize`          | 17     |
//! | [`BUILTIN_TYPE_DOCS`] | `BuiltinTypeKind as usize`  | 27     |
//! | [`FUNC_DOCS`]         | `BuiltinFuncKind as usize`  | 16     |
//! | [`DIRECTIVE_DOCS`]    | preloaded [`InternedIdUTF8`]     | 3      |
//! | [`CONFIG_OPTION_DOCS`]| preloaded [`InternedIdUTF8`]     | 3      |
//!
//! ## Alignment invariant
//!
//! **The entries in each enum-indexed table MUST remain aligned with the discriminant
//! values of their respective enum.**  Adding a new keyword, builtin type, or intrinsic
//! function requires inserting the corresponding [`Document`] entry at the correct index
//! and updating the length in this comment.
//!
//! Accessor methods on [`Document`] (`keyword_docs`, `builtin_type_docs`, `func_docs`)
//! index directly into these arrays; an out-of-bounds index will panic at runtime.

#[cfg(test)]
use chrn_utils::{
    id_types::InternedId,
    intern::{self, Intern, UTF8Tag},
};
use chrn_utils::{
    id_types::InternedIdUTF8,
    intern::{
        INTERNED_CASES, INTERNED_DEFAULT_VAL, INTERNED_IDENTS, INTERNED_IGNORE,
        INTERNED_MAX_NUMERIC_BITS, INTERNED_WARN_ON_ERR,
    },
};
use compilation::semantic::hir::hir_symbols::BuiltinFuncKind;
use lang::keywords::{KEYWORDS_ARRAY, Keyword};
use lang::types::builtins::BuiltinTypeKind;

/// Separator between a hover description and its supporting Markdown.
pub static HOVER_DASHES: &str = "------------------------------------------------------------";

/// A structured documentation entry for a language construct.
/// Separates the name and description from the rendered presentation,
/// enabling both direct lookup by key and formatted hover output.
pub struct Document {
    /// The name of the construct (e.g., "struct", "bigint", "i32")
    pub key: &'static str,
    /// A brief description of the construct
    pub description: &'static str,
    /// Optional supporting Markdown shown in hover popups. A bare fenced code
    /// block is rendered under an `Example` heading; richer entries may supply
    /// prose and multiple labeled examples directly.
    pub example: Option<&'static str>,
}

impl Document {
    /// Composes a markdown hover string from the document's fields.
    pub fn compose(&self) -> String {
        self.compose_with_header(format!("**{}** — {}", self.key, self.description))
    }

    pub(crate) fn compose_with_signature(&self, signature: &str) -> String {
        format!("```chrn\n{signature}\n```\n\n{}", self.compose_description())
    }

    pub(crate) fn compose_description(&self) -> String {
        self.compose_with_header(self.description.to_string())
    }

    fn compose_with_header(&self, header: String) -> String {
        match self.example {
            Some(example) if example.trim_start().starts_with("```") => format!(
                "{}\n\n{}\n\n**Example:**\n{}",
                header, HOVER_DASHES, example
            ),
            Some(supporting_markdown) => {
                format!("{}\n\n{}\n\n{}", header, HOVER_DASHES, supporting_markdown)
            }
            None => header,
        }
    }

    /// Returns the document for a given keyword variant.
    pub const fn keyword_docs(kw: Keyword) -> &'static Document {
        &KEYWORD_DOCS[kw as usize]
    }

    /// Returns the document for a given builtin type kind.
    pub const fn builtin_type_docs(kind: BuiltinTypeKind) -> &'static Document {
        &BUILTIN_TYPE_DOCS[kind as usize]
    }

    /// Returns the document for a given intrinsic function kind.
    pub const fn func_docs(kind: BuiltinFuncKind) -> &'static Document {
        &FUNC_DOCS[kind as usize]
    }

    /// Returns the document for a directive by interned id, or `None` if unknown.
    pub const fn directive_docs(name_id: InternedIdUTF8) -> Option<&'static Document> {
        match name_id {
            INTERNED_WARN_ON_ERR => Some(&DIRECTIVE_DOCS[0]),
            INTERNED_IGNORE => Some(&DIRECTIVE_DOCS[1]),
            INTERNED_MAX_NUMERIC_BITS => Some(&DIRECTIVE_DOCS[2]),
            _ => None,
        }
    }

    /// Returns the document for a config option by interned id, or `None` if unknown.
    pub const fn config_option_docs(name_id: InternedIdUTF8) -> Option<&'static Document> {
        match name_id {
            INTERNED_CASES => Some(&CONFIG_OPTION_DOCS[0]),
            INTERNED_IDENTS => Some(&CONFIG_OPTION_DOCS[1]),
            INTERNED_DEFAULT_VAL => Some(&CONFIG_OPTION_DOCS[2]),
            _ => None,
        }
    }
}

//  Keywords

// ── Keywords ─────────────────────────────────────────────────────────────────
//
// Indexed by `Keyword as usize`.  Variants must appear in the same order as the
// `Keyword` enum definition in `lang::keywords`.
//FIX: Key should be the interned id, or maybe a mixture of both depending on DECISIONS
/// Hover documentation for each Chern language keyword.
///
/// Indexed by [`Keyword`] discriminant via [`Document::keyword_docs`].
pub static KEYWORD_DOCS: [Document; KEYWORDS_ARRAY.len()] = [
    Document {
        key: "struct",
        description: "Declares a type with named fields in `nest->`",
        example: Some(
            r#"Fields require a type. Commas between fields are optional.

**Fields and nested types:**
```chrn
nest->
struct Address { city: str }
struct Person {
    name: str
    address: Address
}
```

**Field and struct directive syntax (analysis unfinished):**
```chrn
nest->
struct Person {
    name: str
    age: u8 #ignore
} #warn
```
A directive after the closing brace applies to the whole struct."#,
        ),
    },
    Document {
        key: "enum",
        description: "Declares a type with named variants in `nest->`",
        example: Some(
            r#"Variants may have a type or no associated data. Commas between variants are optional.

**Variants with and without data:**
```chrn
nest->
enum Color {
    Default
    Named: str
    Rgb: Tuple<u8, u8, u8>
}
```

**Variant and enum directive syntax (analysis unfinished):**
```chrn
nest->
enum Status {
    Pending
    Complete: u32 #ignore
} #warn
```
A directive after the closing brace applies to the whole enum."#,
        ),
    },
    Document {
        key: "import",
        description: "Imports a `.chrn` module so its exported declarations can be used",
        example: Some(
            r#"Relative import paths are resolved from the working directory.

**`definitions.chrn`:**
```chrn
export let LIMIT = 10
nest->
export struct Item { name: str }
```

**Direct import — `main.chrn`:**
```chrn
import "definitions.chrn"
let limit = definitions::LIMIT
front->
    item: definitions::Item
```
Without `as`, the file name before its first extension is the local module name.

**Aliased import — `main.chrn`:**
```chrn
import "definitions.chrn" as defs
let limit = defs::LIMIT
front->
    item: defs::Item
```
Use `::` to access exported declarations."#,
        ),
    },
    Document {
        key: "export",
        description: "Makes a declaration available to modules that import this file",
        example: Some(
            r#"Use `export` on `let`, `alias`, `struct`, or `enum`.

**Values and aliases (alias analysis unfinished):**
```chrn
export let LIMIT = 42
export alias NonEmpty() = [!is_empty]
```

**Structs and enums:**
```chrn
nest->
export struct Item { name: str }
export enum Status { Ready Pending }
```
Import the file and use `module_name::declaration_name` to access an export."#,
        ),
    },
    Document {
        key: "bind",
        description: "Associates a standalone chrn configuration with a serialized-data file",
        example: Some(
            r#"Declare `bind` in the neutral section, before any section keyword. The serialized-data file must exist. Relative paths are resolved from the working directory.

**Standalone configuration:**
```chrn
bind "data.json"
front->
    name: str
```

**Chrn embedding:**
```chrn
@def
front->
    name: str
@end
{"name": "Ada"}
```
An embedding describes the serialized data after `@end` and does not need `bind`."#,
        ),
    },
    Document {
        key: "alias",
        description: "Names a reusable group of conditions, directives, or both",
        example: Some(
            r#"Alias constraint analysis and calls with arguments are not implemented.

Declare aliases in the neutral section and call them inside a condition block. Parameters require a concrete type or a type boundary.

**Reusable predicates:**
```chrn
alias NonBlank() = [!is_empty, !is_whitespace]
front->
    name: str [NonBlank()]
```

**Conditions with a directive:**
```chrn
alias WarnIfEmpty() = [!is_empty] #warn
front->
    tag: str [WarnIfEmpty()]
```
The condition requires a nonempty value; `#warn` selects a warning if it fails.

**Directive only:**
```chrn
alias WarnOnly() = #warn
front->
    name: str [WarnOnly()]
```

**Typed parameters:**
```chrn
alias Enabled(enabled: bool) = [enabled]
front->
    name: str [Enabled(true)]
```

**Boundary parameters:**
```chrn
alias Ordered(min: Integer, max: Integer) = [min < max]
front->
    name: str [Ordered(1, 10)]
```
Typed and boundary parameters let aliases constrain their arguments."#,
        ),
    },
    Document {
        key: "let",
        description: "Binds a name to a value with an inferred type",
        example: Some(
            r#"Declare top-level values in the neutral section, before any section keyword.

**Values and expressions:**
```chrn
let base = 10
let doubled = base * 2
```"#,
        ),
    },
    Document {
        key: "change",
        description: "Maps chrn types to an extern type inside a language override",
        example: Some(
            r#"Use `change` inside the override's `types` block. The right-hand side must be an extern type for that language.

**One source type:**
```chrn
complex->
override JAVA=>types {
    change bool = java::boolean
}
```

**Several source types:**
```chrn
complex->
override JAVA=>types {
    change i8, i16 = java::int
}
```

**Infer the current member's type:**
```chrn
nest->
struct Person { age: u8 }
complex->
for Person {
    age {
        override RUST=>types { change = rust::u32 }
    }
}
```
Omitting the left-hand type uses the configured member's type.

**Explicit member type:**
```chrn
nest->
struct Person { age: u8 }
complex->
for Person {
    age {
        override RUST=>types { change u8 = rust::u32 }
    }
}
```
In a member override, an explicit source type must match that member."#,
        ),
    },
    Document {
        key: "as",
        description: "Chooses the local name used to access an imported module",
        example: Some(
            r#"Relative import paths are resolved from the working directory.

**`definitions.chrn`:**
```chrn
export let LIMIT = 10
nest->
export struct Item { name: str }
```

**Direct import — `main.chrn`:**
```chrn
import "definitions.chrn"
let limit = definitions::LIMIT
front->
    item: definitions::Item
```
Without `as`, the file name before its first extension is the local module name.

**Aliased import — `main.chrn`:**
```chrn
import "definitions.chrn" as defs
let limit = defs::LIMIT
front->
    item: defs::Item
```
Use `::` to access exported declarations."#,
        ),
    },
    Document {
        key: "front->",
        description: "Starts the section declaring front-facing serialized values",
        example: Some(
            r#"Each declaration has a name and a type. This section searches `nest->`, then the neutral section, for definitions.

**Values and structural types:**
```chrn
front->
    name: str
    address: Address
nest->
struct Address { city: str }
```

**Conditions and directives (condition analysis unfinished):**
```chrn
front->
    name: str [!is_empty]
    separator: str [is_whitespace] #warn
```
Conditions constrain serialized data. Directives select diagnostic or serialization behavior."#,
        ),
    },
    Document {
        key: "nest->",
        description: "Starts the section declaring struct and enum types",
        example: Some(
            r#"Declarations here can refer to definitions in `front->`, `nest->`, and the neutral section, in that search order.

**Struct used by a front-facing value:**
```chrn
front->
    address: Address
nest->
struct Address { city: str zip: u32 }
```

**Enum used by a front-facing value:**
```chrn
front->
    color: Color
nest->
enum Color { Red Green Blue }
```"#,
        ),
    },
    Document {
        key: "complex->",
        description: "Starts the section configuring existing types, members, and language mappings",
        example: Some(
            r#"Use `for` to configure types and their fields or variants. Use `override` for language-specific type mappings.

**Type and member options:**
```chrn
nest->
struct Person { name: str age: i32 }
complex->
for Person {
    cases = ["snake_case", "UpperSnakeCase"]
    age { default_val = 0 }
}
```
A normal config allows a root and one level of member blocks. Override blocks can nest more deeply.

**Language mappings:**
```chrn
complex->
override JAVA=>types {
    change i8, i16 = java::int
}
```
`=>types` shortens the nested form `{ types { ... } }`."#,
        ),
    },
    Document {
        key: "override",
        description: "Sets language-specific type mappings globally or within a type configuration",
        example: Some(
            r#"Use a language name such as `JAVA` or `RUST`, then a `types` block containing `change` assignments. An override inside `for` has priority over a global override for the same language.

**Root override:**
```chrn
complex->
override JAVA {
    types {
        change i8, i16 = java::int
    }
}
```
This sets mappings throughout the configuration for Java. `override JAVA=>types { ... }` is the shortened form.

**Override inside `for`:**
```chrn
nest->
struct Person { age: u8 score: i16 }
complex->
for Person {
    override JAVA=>types { change i16 = java::int }
}
```
This Java mapping is local to `Person`.

**Override inside a member:**
```chrn
nest->
struct Person { age: u8 }
complex->
for Person {
    age {
        override RUST=>types { change = rust::u32 }
    }
}
```
This Rust mapping is local to `age`."#,
        ),
    },
    Document {
        key: "in",
        description: "Reserved keyword; not implemented",
        example: None,
    },
    Document {
        key: "for",
        description: "Selects an existing type or front-facing value to configure in `complex->`",
        example: Some(
            r#"Assign options directly in the `for` block to configure the selected type. Use a block named after a field or variant to configure that member.

**Type and member options:**
```chrn
nest->
struct Person { name: str age: i32 }
complex->
for Person {
    idents = ["Human"]
    age { default_val = 0 }
}
```

**Select a section explicitly:**
```chrn
front->
    Person: Person
nest->
struct Person { name: str }
complex->
for front Person {}
for nest Person { idents = ["Human"] }
```
`front` selects the front-facing declaration; `nest` selects the structural type.

**Shortened member block:**
```chrn
nest->
struct Person { name: str }
complex->
for Person=>name { idents = ["display_name"] }
```
`=>name` selects `name` without an extra pair of braces.

**Imported type:**
`definitions.chrn` exports the type:
```chrn
nest->
export struct Item { name: str }
```
`main.chrn` imports and configures it:
```chrn
import "definitions.chrn"
complex->
for definitions::Item { idents = ["Product"] }
```
The importing module's configuration takes priority over configuration for that type in the imported module."#,
        ),
    },
    Document {
        key: "virtual",
        description: "Selects a named in-memory source for an import or bind",
        example: Some(
            r#"Place `virtual` between `import` or `bind` and the quoted source name. The application running chrn must supply that source in memory before analysis. Names must be valid UTF-8 and match the registered name exactly.

**Direct import:**
The application supplies a source named `definitions` containing:
```chrn
export let LIMIT = 10
```
Import it from the entry configuration:
```chrn
import virtual "definitions"
let limit = definitions::LIMIT
```
Without `as`, the registered name is the local module name. Use `::` to access its exported declarations.

**Aliased import:**
Given the same registered `definitions` source:
```chrn
import virtual "definitions" as defs
let limit = defs::LIMIT
```
Use an alias when the registered name cannot be written as a chrn identifier.

**Mixing in-memory and file imports:**
The application supplies `definitions` as above, and `settings.chrn` on disk contains:
```chrn
export let EXTRA = 2
```
The entry configuration can import both:
```chrn
import virtual "definitions" as defs
import "settings.chrn" as settings
let total = defs::LIMIT + settings::EXTRA
```
The file path is resolved from the working directory.

**Binding in-memory serialized data:**
The application supplies a source named `payload` containing `{"name": "Ada"}`. Select it in the neutral section, before any section keyword:
```chrn
bind virtual "payload"
front->
    name: str
```

**Invalid: unregistered source:**
```chrn
import virtual "missing"
```
If `missing` was not supplied in memory, chrn reports that it could not find the module in memory, even if a file with that name exists."#,
        ),
    },
    Document {
        key: "self",
        description: "Refers to the implicit input of a condition, supplied at runtime",
        example: None,
    },
];

// ── Builtin types ─────────────────────────────────────────────────────────────
//
// Indexed by `BuiltinTypeKind as usize`.  Variants must appear in the same order
// as the `BuiltinTypeKind` enum definition in `lang::types::builtins`.
/// Hover documentation for each Chern builtin type.
///
/// Indexed by [`BuiltinTypeKind`] discriminant via [`Document::builtin_type_docs`].
pub static BUILTIN_TYPE_DOCS: [Document; 28] = [
    Document {
        key: "i8",
        description: "8-bit signed integer",
        example: None,
    },
    Document {
        key: "u8",
        description: "8-bit unsigned integer",
        example: None,
    },
    Document {
        key: "i16",
        description: "16-bit signed integer",
        example: None,
    },
    Document {
        key: "u16",
        description: "16-bit unsigned integer",
        example: None,
    },
    Document {
        key: "f16",
        description: "16-bit floating point",
        example: None,
    },
    Document {
        key: "i32",
        description: "32-bit signed integer",
        example: None,
    },
    Document {
        key: "u32",
        description: "32-bit unsigned integer",
        example: None,
    },
    Document {
        key: "f32",
        description: "32-bit floating point",
        example: None,
    },
    Document {
        key: "i64",
        description: "64-bit signed integer",
        example: None,
    },
    Document {
        key: "u64",
        description: "64-bit unsigned integer",
        example: None,
    },
    Document {
        key: "f64",
        description: "64-bit floating point",
        example: None,
    },
    Document {
        key: "i128",
        description: "128-bit signed integer",
        example: None,
    },
    Document {
        key: "u128",
        description: "128-bit unsigned integer",
        example: None,
    },
    Document {
        key: "f128",
        description: "128-bit floating point",
        example: None,
    },
    Document {
        key: "iptr",
        description: "Pointer-sized signed integer",
        example: None,
    },
    Document {
        key: "uptr",
        description: "Pointer-sized unsigned integer",
        example: None,
    },
    Document {
        key: "str",
        description: "UTF-8 encoded string",
        example: None,
    },
    Document {
        key: "char",
        description: "A single Unicode character",
        example: None,
    },
    Document {
        key: "nil",
        description: "Generic nil/null value that adapts to the target language when possible",
        example: None,
    },
    Document {
        key: "bool",
        description: "Boolean value (`true` or `false`)",
        example: None,
    },
    Document {
        key: "bigint",
        description: "Integer represented as an unbounded string",
        example: None,
    },
    Document {
        key: "ubigint",
        description: "Unsigned integer represented as an unbounded string",
        example: None,
    },
    Document {
        key: "bigfloat",
        description: "Floating point type represented as an unbounded string",
        example: None,
    },
    Document {
        key: "List",
        description: "Ordered collection with one element type",
        example: Some("```chrn\nfront->\n    names: List<str>\n```"),
    },
    Document {
        key: "Set",
        description: "Collection of unique values with one element type",
        example: Some("```chrn\nfront->\n    tags: Set<str>\n```"),
    },
    Document {
        key: "Map",
        description: "Key-value collection with key and value types",
        example: Some("```chrn\nfront->\n    scores: Map<str, i32>\n```"),
    },
    Document {
        key: "Tuple",
        description: "Fixed-position collection with any number of element types",
        example: Some("```chrn\nfront->\n    coordinate: Tuple<f64, f64>\n```"),
    },
    Document {
        key: "Runtime",
        description: "Defers the value's type to runtime",
        example: Some("```chrn\nfront->\n    payload: Runtime\n```"),
    },
];

// ── Intrinsic functions ───────────────────────────────────────────────────────
//
// Indexed by `BuiltinFuncKind as usize`.  Variants must appear in the same order as the
// `BuiltinFuncKind` enum definition in `compilation::semantic::hir`.
/// Hover documentation for each Chern intrinsic (built-in) function.
///
/// Indexed by [`BuiltinFuncKind`] discriminant via [`Document::func_docs`].
pub static FUNC_DOCS: [Document; 16] = [
    Document {
        key: "is_empty",
        description: "Checks whether a string or collection has length zero",
        example: Some(
            r#"Condition analysis is unfinished. Use this predicate without parentheses. Prefix it with `!` to require a nonempty value.

**String:**
```chrn
front->
    placeholder: str [is_empty]
    name: str [!is_empty]
```

**Collections:**
```chrn
front->
    names: List<str> [!is_empty]
    tags: Set<str> [!is_empty]
    scores: Map<str, i32> [!is_empty]
    coordinate: Tuple<i32, i32> [!is_empty]
```"#,
        ),
    },
    Document {
        key: "is_whitespace",
        description: "Checks whether a string contains only Unicode whitespace",
        example: Some(
            r#"Condition analysis is unfinished. Use this predicate without parentheses. `!is_whitespace` requires at least one non-whitespace character.

**Whitespace-only string:**
```chrn
front->
    separator: str [is_whitespace]
```

**Nonblank string:**
```chrn
front->
    name: str [!is_empty, !is_whitespace]
```"#,
        ),
    },
    Document {
        key: "contains",
        description: "Planned predicate for checking whether a value contains an argument; not implemented",
        example: Some(
            "**Planned syntax:**\n```chrn\nfront->\n    project: str [contains(\"chrn\")]\n```",
        ),
    },
    Document {
        key: "range",
        description: "Planned predicate for checking a value or length against a range; not implemented",
        example: Some(
            "The lower bound is inclusive; the upper bound is exclusive. Numbers use their value; strings and collections use their length.\n\n**Planned number check:**\n```chrn\nfront->\n    percentage: f64 [range(0.0, 100.0)]\n```\n\n**Planned string length check:**\n```chrn\nfront->\n    username: str [range(1, 25)]\n```",
        ),
    },
    Document {
        key: "starts_w",
        description: "Planned predicate for checking a value's prefix; not implemented",
        example: Some(
            "**Planned syntax:**\n```chrn\nfront->\n    resource: str [starts_w(\"chrn:\")]\n```",
        ),
    },
    Document {
        key: "ends_w",
        description: "Planned predicate for checking a value's suffix; not implemented",
        example: Some(
            "**Planned syntax:**\n```chrn\nfront->\n    config_file: str [ends_w(\".chrn\")]\n```",
        ),
    },
    Document {
        key: "equals",
        description: "Planned predicate for equality with an argument; not implemented",
        example: Some(
            "**Planned syntax:**\n```chrn\nlet required_version = 2\nfront->\n    version: u32 [equals(required_version)]\n```",
        ),
    },
    Document {
        key: "add",
        description: "Planned intrinsic for addition",
        example: None,
    },
    Document {
        key: "sub",
        description: "Planned intrinsic for subtraction",
        example: None,
    },
    Document {
        key: "mult",
        description: "Planned intrinsic for multiplication",
        example: None,
    },
    Document {
        key: "div",
        description: "Planned intrinsic for division",
        example: None,
    },
    Document {
        key: "log",
        description: "Planned intrinsic for floating-point logarithms",
        example: None,
    },
    Document {
        key: "ilog",
        description: "Planned intrinsic for integer logarithms",
        example: None,
    },
    Document {
        key: "abs",
        description: "Returns the absolute value of a number",
        example: Some("```chrn\nlet magnitude = abs(-3)\n```"),
    },
    Document {
        key: "static_assert",
        description: "Checks a Boolean condition at compile time and reports an error if it is false",
        example: None,
    },
    Document {
        key: "assert",
        description: "Checks a Boolean condition and reports an error if it is false",
        example: None,
    },
];

// ── Directives ────────────────────────────────────────────────────────────────
//
// The accessor explicitly maps each preloaded id to its local table index.
/// Hover documentation for each Chern directive.
///
/// Indexed by preloaded [`InternedIdUTF8`] via [`Document::directive_docs`].
pub static DIRECTIVE_DOCS: [Document; 3] = [
    Document {
        key: "warn_on_err",
        description: "Selects a warning instead of an error for failed serialized-data constraints",
        example: Some(
            r#"**One value:**
```chrn
front->
    name: str [!is_empty] #warn_on_err
```

**Whole struct (analysis unfinished):**
```chrn
nest->
struct Pair { first: str second: str } #warn_on_err
```
Put the directive after the closing brace to apply it throughout the declared type.

**Whole enum (analysis unfinished):**
```chrn
nest->
enum Choice { First: str Second: str } #warn_on_err
```

**Reusable directive (alias analysis unfinished):**
```chrn
alias ApplyDirective() = #warn_on_err
front->
    name: str [!is_empty, ApplyDirective()]
```"#,
        ),
    },
    Document {
        key: "ignore",
        description: "Suppresses serialized-data errors for the value or type it is applied to",
        example: Some(
            r#"**One value:**
```chrn
front->
    payload: Runtime #ignore
```

**Whole struct (analysis unfinished):**
```chrn
nest->
struct Pair { first: str second: str } #ignore
```
Put the directive after the closing brace to apply it throughout the declared type.

**Whole enum (analysis unfinished):**
```chrn
nest->
enum Choice { First: str Second: str } #ignore
```

**Reusable directive (alias analysis unfinished):**
```chrn
alias ApplyDirective() = #ignore
front->
    payload: Runtime [ApplyDirective()]
```"#,
        ),
    },
    Document {
        key: "max_numeric_bits",
        description: "Sets the compiler's numeric bit limit",
        example: Some(
            r#"Limits numeric literals and computed numeric values. Accepts one integer literal representable as `u32`, not a `let` name or an arithmetic expression.

Only the entry module can change this setting; imported modules use the entry module's limit.

**Within an 8-bit limit:**
```chrn
#max_numeric_bits(8)
let value = 255
let product = 15 * 17
```
Both values are `255`, whose magnitude fits in eight bits.

**Literal exceeds the limit (error):**
```chrn
#max_numeric_bits(8)
let value = 256
```
`256` needs nine bits, so the compiler rejects it.

**Computed result exceeds the limit (error):**
```chrn
#max_numeric_bits(8)
let product = 16 * 16
```
Each operand fits in eight bits, but the result is `256` and needs nine. The compiler rejects the multiplication."#,
        ),
    },
];

// ── Config Options ────────────────────────────────────────────────────────────
//
/// Hover documentation for schema config options used in `complex->`.
///
/// Indexed by preloaded [`InternedIdUTF8`] via [`Document::config_option_docs`].
pub static CONFIG_OPTION_DOCS: [Document; 3] = [
    Document {
        key: "cases",
        description: "Sets letter-case conventions accepted for serialized identifiers",
        example: Some(
            r#"Use this option on a struct, enum, or member. Assign a list of strings, even for a single convention.

**One convention on a type:**
```chrn
nest->
struct Person { displayName: str }
complex->
for Person { cases = ["snake_case"] }
```

**Several conventions on a type:**
```chrn
nest->
enum Status { InProgress Complete }
complex->
for Status { cases = ["snake_case", "UpperSnakeCase"] }
```

**Member convention:**
```chrn
nest->
struct Person { displayName: str }
complex->
for Person {
    displayName { cases = ["snake_case"] }
}
```"#,
        ),
    },
    Document {
        key: "idents",
        description: "Sets alternative identifiers accepted from serialized data",
        example: Some(
            r#"Assign a list of strings, even for a single identifier. On a config root, this option names the configured type. On a config member, it names the field or variant. Use the original declared names in chrn code.

**Type identifier:**
```chrn
nest->
struct Person { name: str }
complex->
for Person { idents = ["Human"] }
```

**Field identifiers:**
```chrn
nest->
struct Person { name: str }
complex->
for Person {
    name { idents = ["display_name", "full_name"] }
}
```

**Enum and variant identifiers:**
```chrn
nest->
enum Status { Ready Pending }
complex->
for Status {
    idents = ["State", "Status"]
    Ready { idents = ["ready"] }
}
```"#,
        ),
    },
    Document {
        key: "default_val",
        description: "Sets a member default for null/None data where the target language supports it",
        example: Some(
            r#"Set this option in a member's config block. The value must match the member's type.

**Literal default:**
```chrn
nest->
struct Person { age: i32 }
complex->
for Person {
    age { default_val = 0 }
}
```

**Default from a named value:**
```chrn
let default_name = "Guest"
nest->
struct Person { name: str }
complex->
for Person {
    name { default_val = default_name }
}
```"#,
        ),
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_keyword_docs_match_keyword_spellings() {
        let interner = Intern::init();
        for name in KEYWORDS_ARRAY {
            let id = interner.get_interned_id_from_str(name).unwrap();
            let keyword = Keyword::try_from_interned_id(id).unwrap();
            let key = Document::keyword_docs(keyword).key;
            assert_eq!(key.trim_end_matches("->"), name);
        }
    }

    #[test]
    fn test_builtin_type_docs_len() {
        assert_eq!(
            BUILTIN_TYPE_DOCS.len(),
            28,
            "BUILTIN_TYPE_DOCS must have one entry per BuiltinTypeKind variant"
        );
    }

    #[test]
    fn test_func_docs_len() {
        assert_eq!(
            FUNC_DOCS.len(),
            BuiltinFuncKind::Assert as usize + 1,
            "FUNC_DOCS must have one entry per BuiltinFuncKind variant"
        );
    }

    #[test]
    fn directive_docs_map_preloaded_ids_to_their_documents() {
        let expected = [
            (INTERNED_WARN_ON_ERR, "warn_on_err"),
            (INTERNED_IGNORE, "ignore"),
            (INTERNED_MAX_NUMERIC_BITS, "max_numeric_bits"),
        ];

        for (id, key) in expected {
            assert_eq!(
                Document::directive_docs(id).map(|document| document.key),
                Some(key),
                "directive id {} should resolve to {key} documentation",
                id.inner().id
            );
        }
    }

    #[test]
    fn config_option_docs_map_preloaded_ids_to_their_documents() {
        let expected = [
            (INTERNED_CASES, "cases"),
            (INTERNED_IDENTS, "idents"),
            (INTERNED_DEFAULT_VAL, "default_val"),
        ];

        for (id, key) in expected {
            assert_eq!(
                Document::config_option_docs(id).map(|document| document.key),
                Some(key),
                "config option id {} should resolve to {key} documentation",
                id.inner().id
            );
        }
    }

    #[test]
    fn interned_document_lookups_reject_unknown_ids() {
        for id in [
            intern::INTERNED_SCIENT,
            intern::INTERNED_HEX,
            intern::INTERNED_BIN,
            intern::INTERNED_OCTAL,
            intern::INTERNED_UNICODE,
        ] {
            assert!(
                Document::directive_docs(id).is_none(),
                "serialization option value at interned ID {} must have no directive documentation",
                id.inner().id
            );
        }
        assert!(Document::directive_docs(INTERNED_CASES).is_none());
        assert!(
            Document::directive_docs(InternedId::new(u32::MAX).into_tagged::<UTF8Tag>()).is_none()
        );

        assert!(Document::config_option_docs(INTERNED_WARN_ON_ERR).is_none());
        assert!(
            Document::config_option_docs(InternedId::new(u32::MAX).into_tagged::<UTF8Tag>())
                .is_none()
        );
    }

    #[test]
    fn compose_labels_a_single_fenced_example() {
        let document = Document {
            key: "sample",
            description: "Demonstrates the compact documentation form",
            example: Some("```chrn\nlet answer = 42\n```"),
        };

        assert_eq!(
            document.compose(),
            format!(
                "**sample** — Demonstrates the compact documentation form\n\n{HOVER_DASHES}\n\n**Example:**\n```chrn\nlet answer = 42\n```"
            )
        );
    }

    #[test]
    fn compose_preserves_rich_markdown_without_an_extra_example_label() {
        let rich_markdown = "Use the first form at a config root.\n\n**Root form:**\n```chrn\noverride JAVA {}\n```\n\nUse the second form inside a type config.\n\n**Embedded form:**\n```chrn\nfor Person { override RUST {} }\n```";
        let document = Document {
            key: "sample",
            description: "Demonstrates multiple forms",
            example: Some(rich_markdown),
        };

        assert_eq!(
            document.compose(),
            format!(
                "**sample** — Demonstrates multiple forms\n\n{HOVER_DASHES}\n\n{rich_markdown}"
            )
        );
        assert!(!document.compose().contains("**Example:**"));
    }

    #[test]
    fn override_docs_explain_global_and_embedded_forms() {
        let markdown = Document::keyword_docs(Keyword::Override).compose();

        let root_heading = markdown
            .find("Root override")
            .expect("override documentation should identify the root form");
        let inside_for_heading = markdown
            .find("Override inside `for`")
            .expect("override documentation should identify the form inside `for`");

        assert!(
            root_heading < inside_for_heading,
            "the root form should be introduced before the form inside `for`"
        );
        assert!(
            markdown[root_heading..inside_for_heading].contains("override JAVA"),
            "the root section should show an override config root"
        );
        assert!(
            markdown[inside_for_heading..].contains("for Person"),
            "the inside section should show the surrounding type config"
        );
        assert!(
            markdown[inside_for_heading..].contains("override RUST"),
            "the inside section should show a local language override"
        );
        assert!(
            markdown.contains("priority"),
            "the documentation should explain embedded precedence over a global override"
        );
        assert_eq!(
            markdown.matches("```chrn").count(),
            3,
            "each override form should have its own chrn example"
        );
        assert_eq!(
            markdown.matches("```").count(),
            6,
            "all override examples should have closed Markdown fences"
        );
    }
}
