// What is a drop? I am new to thinking i have never thought before what is RAII
// is that a gui framework
// Maybe named, global table, program table

use std::{collections::HashMap, ops::Range};

use chrn_utils::{
    arena::Arena,
    id_types::{ModuleId, TypeId},
    intern::Intern,
    loop_abort,
};
use lang::{
    chrn_classifier::{ChrnClassifiable, ChrnClassified},
    types::{
        boundaries::TypeBoundaryFlags,
        builtins::{self, BuiltinType, BuiltinTypeKind},
    },
};

use crate::{
    script_compiler::ScriptCompiler,
    semantic::{
        hir::hir_symbols::{AliasDef, EnumDef, FuncDef, StructDef, TypeDef},
        values::Value,
    },
    walk_type_id_deferred,
};

use chrn_utils::id_types::{AstId, InternedIdUTF8, SymbolId, VariableId};

// Who is this?
#[derive(Debug)]
pub struct Table {
    pub(crate) ast_to_sym: HashMap<AstId, SymbolId>,
    pub(crate) interned_to_sym: HashMap<InternedIdUTF8, SymbolId>,
}

impl Table {
    pub fn new() -> Self {
        Self {
            ast_to_sym: HashMap::new(),
            interned_to_sym: HashMap::new(),
        }
    }
    pub fn with_capacities(ast_to_sym_cap: usize, interned_to_sym_cap: usize) -> Self {
        Table {
            ast_to_sym: HashMap::with_capacity(ast_to_sym_cap),
            interned_to_sym: HashMap::with_capacity(interned_to_sym_cap),
        }
    }

    /// Iterates every `(name, symbol)` pair registered under an interned
    /// identifier. Read-only view for consumers outside this crate, such as the
    /// LSP, which enumerate scope contents without mutating them.
    pub fn iter_interned(&self) -> impl Iterator<Item = (InternedIdUTF8, SymbolId)> + '_ {
        self.interned_to_sym.iter().map(|(name, sym)| (*name, *sym))
    }
}

//TODO: Should this hold it's type id?
#[derive(Debug)]
pub struct TypeInfo {
    pub ty: Type,
    pub owner: ModuleId,
}

impl TypeInfo {
    pub fn new(ty: Type, owner: ModuleId) -> TypeInfo {
        TypeInfo { ty, owner }
    }
}

/// Canonical representation of a chrn construct
#[derive(Debug, Clone)]
pub struct CanonicalRepre {
    pub repre: String,
}

impl CanonicalRepre {
    pub fn new(repre: String) -> Self {
        Self { repre }
    }
}

#[derive(Debug, Default, Clone)]
pub struct CanonicalRepreOptions {
    ident_opt: IdentOption,
    general_ident_opt: GeneralIdentOption,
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

//TEST: Typedef usage sites may want it's actual identifier or type name
#[derive(Debug, Default, Clone, Copy)]
pub enum IdentOption {
    // Hi
    Outer,
    #[default]
    Inner,
}

//TEST: Depending on the scenario the identifier may need to be the specific type
#[derive(Debug, Default, Clone, Copy)]
pub enum GeneralIdentOption {
    // Hi
    #[default]
    General,
    Internal,
}

impl std::fmt::Display for CanonicalRepre {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.repre)
    }
}

// Types are not given spans directly since it would over-complicate storing and add a net 12 byte
// increase to all spans. Also, type spanning is entity symbol dependent anyways so it's likely the
// better choice.
//NOTE: Should be in lang?
#[derive(Debug)]
pub enum Type {
    BuiltinTypeInfo(BuiltinTypeInfo),
    Struct(StructDef),
    Enum(EnumDef),
    Func(FuncDef),
    Alias(AliasDef),
    TypeDef(TypeDef),
    Boundaries(TypeBoundaryFlags),
    /// Preserved stable handle so that anything defined before a type was defined can still point
    /// to the correct type which prevents duplicating different definitions.
    Deferred(TypeId),
    Unknown,
}

impl Type {
    pub fn canonical_repre(
        compiler: &ScriptCompiler,
        interner: &Intern,
        type_id: TypeId,
    ) -> CanonicalRepre {
        CanonicalRepre::new(Self::canonical_repre_str(
            compiler,
            interner,
            type_id,
            &CanonicalRepreOptions::default(),
        ))
    }

    //TODO: Maybe this should be required since call sites are using invisible options
    pub fn canonical_repre_with_opts(
        compiler: &ScriptCompiler,
        interner: &Intern,
        type_id: TypeId,
        opts: CanonicalRepreOptions,
    ) -> CanonicalRepre {
        CanonicalRepre::new(Self::canonical_repre_str(
            compiler, interner, type_id, &opts,
        ))
    }

    pub fn canonical_repre_builtin(
        compiler: &ScriptCompiler,
        interner: &Intern,
        builtin: &BuiltinType,
    ) -> CanonicalRepre {
        CanonicalRepre::new(Self::canonical_repre_builtin_str(
            compiler,
            interner,
            builtin,
            &CanonicalRepreOptions::default(),
        ))
    }

    pub fn canonical_repre_builtin_with_opts(
        compiler: &ScriptCompiler,
        interner: &Intern,
        builtin: &BuiltinType,
        opts: &CanonicalRepreOptions,
    ) -> CanonicalRepre {
        CanonicalRepre::new(Self::canonical_repre_builtin_str(
            compiler, interner, builtin, opts,
        ))
    }

    /// `TypeDef` has it's identifier used rather than it's inner type
    fn canonical_repre_str(
        compiler: &ScriptCompiler,
        interner: &Intern,
        mut type_id: TypeId,
        //TODO: Maybe an option also for if general identifiers should be used orr not?
        opts: &CanonicalRepreOptions,
    ) -> String {
        let checked = walk_type_id_deferred!(&compiler.types, type_id);

        let sym_id = match &compiler.types[checked.inner].ty {
            Type::Struct(struct_def) => struct_def.self_id.inner(),
            Type::Enum(enum_def) => enum_def.self_id.inner(),
            Type::Alias(alias_def) => alias_def.self_id.inner(),
            Type::Func(func_def) => func_def.self_id.inner(),
            Type::TypeDef(type_def) => match opts.ident_opt {
                IdentOption::Outer => type_def.self_id.inner(),
                IdentOption::Inner => {
                    return Self::canonical_repre_str(compiler, interner, type_def.type_id, opts);
                }
            },
            Type::BuiltinTypeInfo(info) => {
                return Self::canonical_repre_builtin_str(compiler, interner, &info.ty, opts);
            }
            Type::Unknown => return "Unknown".to_string(),
            Type::Boundaries(boundaries) => return boundaries.to_string(),
            Type::Deferred(_) => unreachable!(),
        };

        let name_id = compiler.syms[sym_id].name_id;
        interner.extract_utf8_str(name_id).to_string()
    }

    fn canonical_repre_builtin_str(
        compiler: &ScriptCompiler,
        interner: &Intern,
        builtin: &BuiltinType,
        opts: &CanonicalRepreOptions,
    ) -> String {
        let mut needs_close = false;
        let mut s = String::new();

        match builtin {
            BuiltinType::I8
            | BuiltinType::U8
            | BuiltinType::I16
            | BuiltinType::U16
            | BuiltinType::F16
            | BuiltinType::I32
            | BuiltinType::U32
            | BuiltinType::I64
            | BuiltinType::U64
            | BuiltinType::I128
            | BuiltinType::U128
            | BuiltinType::BigInt => {
                let name = match opts.general_ident_opt {
                    GeneralIdentOption::General => builtins::GENERAL_INTEGER_NAME,
                    GeneralIdentOption::Internal => builtin.kind().name_str(),
                };
                s.push_str(name)
            }
            BuiltinType::F32 | BuiltinType::F64 | BuiltinType::F128 | BuiltinType::BigFloat => {
                let name = match opts.general_ident_opt {
                    GeneralIdentOption::General => builtins::GENERAL_FLOAT_NAME,
                    GeneralIdentOption::Internal => builtin.kind().name_str(),
                };
                s.push_str(name)
            }
            BuiltinType::IPtr
            | BuiltinType::UPtr
            | BuiltinType::Bool
            | BuiltinType::Nil
            | BuiltinType::Char
            | BuiltinType::Str => s.push_str(builtin.kind().name_str()),
            BuiltinType::List(type_id) | BuiltinType::Set(type_id) => {
                needs_close = true;
                let prefix = if let BuiltinType::List(_) = builtin {
                    "List<"
                } else {
                    "Set<"
                };
                s.push_str(prefix);
                s.push_str(&Self::canonical_repre_str(
                    compiler, interner, *type_id, opts,
                ));
            }
            BuiltinType::Map(k, v) => {
                needs_close = true;
                s.push_str("Map<");
                s.push_str(&Self::canonical_repre_str(compiler, interner, *k, opts));
                s.push(',');
                s.push_str(&Self::canonical_repre_str(compiler, interner, *v, opts));
            }
            BuiltinType::Tuple(type_ids) => {
                needs_close = true;
                for (i, type_id) in type_ids.iter().enumerate() {
                    s.push_str(&Self::canonical_repre_str(
                        compiler, interner, *type_id, opts,
                    ));
                    if i + 1 < type_ids.len() {
                        s.push(',');
                    }
                }
            }
            BuiltinType::Runtime => s.push_str(BuiltinTypeKind::Runtime.name_str()),
        }
        if needs_close {
            s.push('>');
        }

        s
    }

    //TEST: The idea behind this is that oftentimes `TypeDef` is the odd one where it WANTS to be
    //treated like it's held `TypeId` but since it needs an explicit next step which may or may not
    //be wanted it's not as straightforwad and usually forces recursion.
    //This is to remove that issue and possibly others that spawn.
    /// Goes into semantically expected intermediate types as far as needed.
    /// Impossible types: `TypeDef`, `Deferred`
    pub fn grind_type(types: &Arena<TypeInfo, TypeId>, mut type_id: TypeId) -> TypeId {
        let checked = walk_type_id_deferred!(types, type_id);
        match &types[checked.inner].ty {
            Type::BuiltinTypeInfo(_)
            | Type::Struct(_)
            | Type::Enum(_)
            | Type::Func(_)
            | Type::Alias(_)
            | Type::Boundaries(_)
            | Type::Unknown => checked.inner,
            Type::TypeDef(typedef) => typedef.type_id,
            Type::Deferred(_) => unreachable!(),
        }
    }

    /// Uses compiler env to form the `TypeKind` of `Self`
    pub fn to_kind(compiler: &ScriptCompiler, mut type_id: TypeId) -> TypeKind {
        let checked = walk_type_id_deferred!(compiler.types, type_id);
        match &compiler.types[checked.inner].ty {
            Type::BuiltinTypeInfo(builtin_ty) => TypeKind::BuiltinType(builtin_ty.ty.kind()),
            Type::Struct(_) => TypeKind::Struct,
            Type::Enum(_) => TypeKind::Enum,
            Type::Func(_) => TypeKind::Func,
            Type::Alias(_) => TypeKind::Alias,
            Type::TypeDef(_) => TypeKind::TypeDef,
            // This is the only issue since it's not a single Formatted.
            // The next obvious decision should be to do, "Formatted::NumericIntegerRanged", etc.,
            // where we have 4000 variants which
            Type::Boundaries(flags) => TypeKind::Boundaries(*flags),
            Type::Unknown => TypeKind::Unknown,
            Type::Deferred(_) => unreachable!(),
        }
    }

    /// Gets the `TypeBoundaryFlags` associated with the given `TypeId`
    pub fn boundaries(compiler: &ScriptCompiler, mut type_id: TypeId) -> Option<TypeBoundaryFlags> {
        // Doesn't use walk deferred since typedef itself actually needs to go into it's inner type
        // for it's boundaries
        for _ in 0..chrn_utils::MAX_LOOPS {
            match &compiler.types[type_id].ty {
                Type::BuiltinTypeInfo(builtin_ty) => {
                    return Some(builtin_ty.ty.kind().boundaries());
                }
                Type::Struct(_)
                | Type::Enum(_)
                | Type::Func(_)
                | Type::Alias(_)
                | Type::Unknown => return None,
                Type::Boundaries(boundaries) => return Some(*boundaries),
                Type::TypeDef(type_def) => type_id = type_def.type_id,
                Type::Deferred(inner) => type_id = *inner,
            }
        }
        loop_abort!()
    }

    /// Converts `Self` into respective `ChrnClassified`
    pub fn to_classified(types: &Arena<TypeInfo, TypeId>, mut type_id: TypeId) -> ChrnClassified {
        let checked = walk_type_id_deferred!(&types, type_id);
        match &types[checked.inner].ty {
            Type::BuiltinTypeInfo(builtin_type) => builtin_type.ty.kind().to_classified(),
            Type::Struct(struct_def) => struct_def.to_classified(),
            Type::Enum(enum_def) => enum_def.to_classified(),
            Type::Func(func_def) => func_def.to_classified(),
            Type::Alias(alias_def) => alias_def.to_classified(),
            Type::TypeDef(type_def) => type_def.to_classified(),
            // This is the only issue since it's not a single Formatted.
            // The next obvious decision should be to do, "Formatted::NumericIntegerRanged", etc.,
            // where we have 4000 variants which
            Type::Boundaries(flags) => ChrnClassified::Boundaries(*flags),
            Type::Unknown => ChrnClassified::Unknown,
            Type::Deferred(_) => unreachable!(),
        }
    }
}

// WE LOST
/// Flat variation of `Type`
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum TypeKind {
    BuiltinType(BuiltinTypeKind),
    Struct,
    TypeDef,
    Boundaries(TypeBoundaryFlags),
    Enum,
    Func,
    Alias,
    Unknown,
}

impl ChrnClassifiable for TypeKind {
    fn to_classified(&self) -> ChrnClassified {
        match self {
            TypeKind::BuiltinType(kind) => kind.to_classified(),
            TypeKind::Struct => ChrnClassified::Struct,
            TypeKind::TypeDef => ChrnClassified::TypeDef,
            TypeKind::Boundaries(flags) => ChrnClassified::Boundaries(*flags),
            TypeKind::Enum => ChrnClassified::Enum,
            TypeKind::Func => ChrnClassified::Func,
            TypeKind::Alias => ChrnClassified::Alias,
            TypeKind::Unknown => ChrnClassified::Unknown,
        }
    }
}

/// Required metadata for compiler built-in types
#[derive(Debug)]
pub struct BuiltinTypeInfo {
    pub ty: BuiltinType,
}

impl BuiltinTypeInfo {
    pub fn new(ty: BuiltinType) -> BuiltinTypeInfo {
        BuiltinTypeInfo { ty }
    }
}

// No idea where to put this.
/// Range that may be arbitrary or operate off of set bit sizes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IntegerRangeKind {
    RangeI64(Range<i64>),
    RangeU64(Range<u64>),
    U8,
    U16,
    U32,
    U64,
    I8,
    I16,
    I32,
    I64,
}

impl IntegerRangeKind {
    // I don't think I like this.
    /// Returns range (inclusive, exclusive)
    pub fn range(&self) -> Range<i128> {
        match self {
            Self::RangeI64(range) => i128::from(range.start)..i128::from(range.end),
            Self::RangeU64(range) => i128::from(range.start)..i128::from(range.end),
            Self::U8 => 0..i128::from(u8::MAX) + 1,
            Self::U16 => 0..i128::from(u16::MAX) + 1,
            Self::U32 => 0..i128::from(u32::MAX) + 1,
            Self::U64 => 0..i128::from(u64::MAX) + 1,
            Self::I8 => i128::from(i8::MIN)..i128::from(i8::MAX) + 1,
            Self::I16 => i128::from(i16::MIN)..i128::from(i16::MAX) + 1,
            Self::I32 => i128::from(i32::MIN)..i128::from(i32::MAX) + 1,
            Self::I64 => i128::from(i64::MIN)..i128::from(i64::MAX) + 1,
        }
    }
}

impl std::fmt::Display for IntegerRangeKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RangeI64(range) => write!(f, "{}..{}", range.start, range.end),
            Self::RangeU64(range) => write!(f, "{}..{}", range.start, range.end),
            Self::U8 => f.write_str("u8"),
            Self::U16 => f.write_str("u16"),
            Self::U32 => f.write_str("u32"),
            Self::U64 => f.write_str("u64"),
            Self::I8 => f.write_str("i8"),
            Self::I16 => f.write_str("i16"),
            Self::I32 => f.write_str("i32"),
            Self::I64 => f.write_str("i64"),
        }
    }
}
