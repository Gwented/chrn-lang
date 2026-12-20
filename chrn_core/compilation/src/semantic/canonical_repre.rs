/// Canonical representation of a chrn construct
#[derive(Debug, Clone)]
pub struct CanonicalTypeRepre {
    pub repre: String,
}

impl CanonicalTypeRepre {
    pub fn new(repre: String) -> Self {
        Self { repre }
    }
}

impl std::fmt::Display for CanonicalTypeRepre {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.repre)
    }
}

// May be type-specific rename if so
/// Options for formatting a canonical representation
#[derive(Debug, Default, Clone)]
pub struct CanonicalRepreOptions {
    pub ident_opt: IdentOption,
    pub general_ident_opt: GeneralIdentOption,
}

impl CanonicalRepreOptions {
    pub const fn new(ident_opt: IdentOption, general_ident_opt: GeneralIdentOption) -> Self {
        Self {
            ident_opt,
            general_ident_opt,
        }
    }
    pub fn only_ident_opt(ident_opt: IdentOption) -> Self {
        Self::new(ident_opt, GeneralIdentOption::default())
    }
    pub fn only_general_ident_opt(general_ident_opt: GeneralIdentOption) -> Self {
        Self::new(IdentOption::default(), general_ident_opt)
    }
}

//TODO: I REALLY do not think this should use any defaults ever and should always require params.
// It takes more effort to constantly have to go back to remember what the defaults are before
// opting for using the default than just typing it with opts by default.
/// Represents what part of a construct to use the identifier of
///
/// For example, `front->` defined types have an outer identifier and inner type identifier.
/// In `capacity: uptr`, `capacity` is outer, `uptr` is inner.
#[derive(Debug, Default, Clone, Copy)]
pub enum IdentOption {
    // Hi
    Outer,
    #[default]
    Inner,
}

//TEST: Depending on the scenario the identifier may need to be the specific type
/// Represents what level of specificity should be used as the identifier of a construct
///
/// For example, `i32` and `i64` would be an internal representation, `ArbitraryInteger` would be a
/// general naming for any integer.
#[derive(Debug, Default, Clone, Copy)]
pub enum GeneralIdentOption {
    // Hi
    #[default]
    General,
    Internal,
}

// May move
#[derive(Debug)]
pub struct CanonicalValueRepre {
    pub repre: String,
}

impl std::fmt::Display for CanonicalValueRepre {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.repre)
    }
}
