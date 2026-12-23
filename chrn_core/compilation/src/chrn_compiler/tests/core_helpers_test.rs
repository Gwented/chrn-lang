use chrn_utils::{
    arena::Arena,
    id_types::{InternedIdUTF8, ScopeId, SourceRegionId, TypeId, VariableId},
    intern::{self, Intern},
    source_utils::source_span::SourceSpan,
    utils::containers::SpannedContainer,
};
use chrn_utils::{id_types::InternedId, intern::UTF8Tag};
use dashu_int::IBig;
use lang::chrn_classified::{ChrnClassifiable, ChrnClassified};
use lang::types::{
    boundaries::TypeBoundaryFlags,
    builtins::{BuiltinType, BuiltinTypeKind},
    externs::{ExternPlatformType, java_types::JavaTypeKind, rust_types::RustTypeKind},
};

use crate::{
    lookup::scopes::scopes_concepts::{AssociatedScopeKind, ScopeType},
    module::module_concepts::{
        Import, ImportKind, Module, ModuleFlagMetadata, ModuleKind, UserModuleMetadata,
    },
    resolvers::typechecker::typechecker_concepts::ExpectedKindType,
    chrn_compiler::{
        ChrnCompiler,
        compiler_consts::{CORE_UNKNOWN, builtin_ty_to_id},
        helpers::{
            compiler_helpers::UNPARAMETERIZED_DIRECTIVES_DATASET,
            core_helpers::core_helpers_dataset::{
                BOUNDARIES_RANGE, BUILTIN_TYPES_RANGE, CORE_NAMESPACE, FUNCS_NAMESPACE,
                MATH_NAMESPACE, TYPES_NAMESPACE, core_instantiation_reservations,
                count_instantiation_bases,
            },
            instantiation_symbols::{
                InstantiationFunc, InstantiationNamespace, InstantiationSymbolBase,
                InstantiationSymbolKind, InstantiationSymbolOrigin, InstantiationType,
                InstantiationTypeKind, InstantiationValueKind, InstantiationVar,
            },
        },
    },
    semantic::arbitraries::{ArbitraryFloatKind, ArbitraryIntKind},
    semantic::hir::{
        hir_concepts::{Type, TypeInfo, TypeKind},
        hir_exprs::{ExprHir, ResolvedExpr, ResolvedExprMetadata},
        hir_impls::FuncSpecificType,
        hir_symbols::{
            BuiltinFuncKind, FuncDefFlags, RetTypeBehavior, Symbol, SymbolKind, SymbolOrigin,
            VarDef, VariableMetadata, VariableState,
            hir_funcs::{FuncArgTypeConstraint, HigherFuncArgConstraint},
        },
    },
    semantic::values::{Value, ValueInfo},
};

const BUILTIN_SYMBOL_EXPECTED: &str = "builtin symbol id in repository";
const IEEE_FLOAT_EXPECTED: &str = "IEEE float type should be present in the core dataset";

/// Builds the core module the same way `ChrnCompiler::init` does, with no user modules
fn core_only_compiler() -> ChrnCompiler {
    ChrnCompiler::init(Arena::new())
}

/// Finds the exported namespace and checks its ownership and complete type surface.
fn core_types_scope(compiler: &ChrnCompiler) -> ScopeId {
    let core_mod_id = compiler.intrinsic_registry.core_mod_id;
    let core_scope_id = compiler.extract_scope_id(ScopeType::Core, core_mod_id);
    let name_id = intern::INTERNED_TYPES_LOWER.into_tagged::<UTF8Tag>();
    let sym_id = compiler.scopes[core_scope_id].scope.table.interned_to_sym[&name_id];
    let sym = &compiler.syms[sym_id];
    assert!(matches!(sym.kind, SymbolKind::Namespace));
    assert!(matches!(sym.sym_origin, SymbolOrigin::Module(id) if id == core_mod_id));
    assert!(compiler.mods[core_mod_id].exports.contains(&sym_id));
    let Some(AssociatedScopeKind::Scope(scope_id)) = sym.associated_scope else {
        panic!("core::types must own a scope");
    };
    let scope_info = &compiler.scopes[scope_id];
    assert_eq!(scope_info.sym_owner, Some(sym_id));
    assert_eq!(scope_info.mod_owner, core_mod_id);
    assert_eq!(scope_info.scope.scope_type, ScopeType::Core);
    assert_eq!(
        scope_info.scope.table.interned_to_sym.len(),
        TYPES_NAMESPACE.len()
    );
    scope_id
}

fn builtin_type_entry(
    base: &InstantiationSymbolBase,
) -> (u32, BuiltinType, &'static [InstantiationSymbolBase]) {
    let InstantiationSymbolKind::Type(ty) = &base.kind else {
        unreachable!("expected a built-in type descriptor");
    };
    let InstantiationTypeKind::BuiltinType(builtin_ty) = &ty.kind else {
        unreachable!("expected a built-in type descriptor");
    };
    (
        base.name_id.inner().id,
        builtin_ty.clone(),
        base.ns.as_ref().map(|ns| ns.ns).unwrap_or(&[]),
    )
}

#[test]
fn complex_scope_instantiates_extern_type_namespaces() {
    let mut compiler = core_only_compiler();
    let core_mod_id = compiler.intrinsic_registry.core_mod_id;
    compiler.push_scope(ScopeType::Complex, core_mod_id);
    let complex_scope_id = compiler
        .intrinsic_registry
        .complex_scope_id
        .expect("pushing a complex scope should create its intrinsic scope");

    let descend_namespace = |scope_id: ScopeId, name_id: InternedId| {
        let sym_id = compiler.scopes[scope_id]
            .scope
            .table
            .interned_to_sym
            .get(&name_id.into_tagged::<UTF8Tag>())
            .copied()
            .expect("namespace should be instantiated");
        let sym = &compiler.syms[sym_id];
        assert!(matches!(sym.kind, SymbolKind::Namespace));
        let Some(AssociatedScopeKind::Scope(child_scope_id)) = sym.associated_scope else {
            panic!("namespace should own a scope");
        };
        child_scope_id
    };

    let rust_upper_scope = descend_namespace(complex_scope_id, intern::INTERNED_RUST_UPPER);
    let types_scope = descend_namespace(rust_upper_scope, intern::INTERNED_TYPES_LOWER);
    let rust_lower_scope = descend_namespace(types_scope, intern::INTERNED_RUST_LOWER);

    assert_eq!(
        compiler.scopes[rust_upper_scope]
            .scope
            .table
            .interned_to_sym
            .len(),
        1
    );
    assert_eq!(
        compiler.scopes[types_scope]
            .scope
            .table
            .interned_to_sym
            .len(),
        1
    );

    let expected = [
        (intern::INTERNED_U8, RustTypeKind::U8),
        (intern::INTERNED_I8, RustTypeKind::I8),
        (intern::INTERNED_U16, RustTypeKind::U16),
        (intern::INTERNED_I16, RustTypeKind::I16),
        (intern::INTERNED_U32, RustTypeKind::U32),
        (intern::INTERNED_I32, RustTypeKind::I32),
        (intern::INTERNED_F32, RustTypeKind::F32),
        (intern::INTERNED_U64, RustTypeKind::U64),
        (intern::INTERNED_I64, RustTypeKind::I64),
        (intern::INTERNED_F64, RustTypeKind::F64),
        (intern::INTERNED_I128, RustTypeKind::I128),
        (intern::INTERNED_U128, RustTypeKind::U128),
        (intern::INTERNED_F128, RustTypeKind::F128),
        (intern::INTERNED_USIZE, RustTypeKind::Usize),
        (intern::INTERNED_ISIZE, RustTypeKind::Isize),
        (intern::INTERNED_BOOL, RustTypeKind::Bool),
        (intern::INTERNED_CHAR, RustTypeKind::Char),
        (intern::INTERNED_STR, RustTypeKind::Str),
        (intern::INTERNED_STRING, RustTypeKind::String),
    ];
    let rust_table = &compiler.scopes[rust_lower_scope]
        .scope
        .table
        .interned_to_sym;

    assert_eq!(rust_table.len(), expected.len());
    for (name_id, rust_kind) in expected {
        let sym_id = rust_table
            .get(&name_id.into_tagged::<UTF8Tag>())
            .copied()
            .expect("Rust extern type should be instantiated");
        assert!(
            matches!(
                compiler.syms[sym_id].kind,
                SymbolKind::ExternType(ExternPlatformType::Rust(found)) if found == rust_kind
            ),
            "Rust extern symbol for interned id {} has the wrong type",
            name_id.id
        );
    }

    let java_upper_scope = descend_namespace(complex_scope_id, intern::INTERNED_JAVA_UPPER);
    let types_scope = descend_namespace(java_upper_scope, intern::INTERNED_TYPES_LOWER);
    let java_lower_scope = descend_namespace(types_scope, intern::INTERNED_JAVA_LOWER);

    assert_eq!(
        compiler.scopes[java_upper_scope]
            .scope
            .table
            .interned_to_sym
            .len(),
        1
    );
    assert_eq!(
        compiler.scopes[types_scope]
            .scope
            .table
            .interned_to_sym
            .len(),
        1
    );

    let expected = [
        (intern::INTERNED_LONG, JavaTypeKind::Long),
        (intern::INTERNED_INT, JavaTypeKind::Int),
        (intern::INTERNED_SHORT, JavaTypeKind::Short),
        (intern::INTERNED_BYTE, JavaTypeKind::Byte),
        (intern::INTERNED_FLOAT_LOWER, JavaTypeKind::Float),
        (intern::INTERNED_DOUBLE, JavaTypeKind::Double),
        (intern::INTERNED_BOOLEAN, JavaTypeKind::Boolean),
        (intern::INTERNED_CHAR, JavaTypeKind::Char),
        (intern::INTERNED_STRING, JavaTypeKind::String),
    ];
    let java_table = &compiler.scopes[java_lower_scope]
        .scope
        .table
        .interned_to_sym;

    assert_eq!(java_table.len(), expected.len());
    for (name_id, java_kind) in expected {
        let sym_id = java_table
            .get(&name_id.into_tagged::<UTF8Tag>())
            .copied()
            .expect("Java extern type should be instantiated");
        assert!(
            matches!(
                compiler.syms[sym_id].kind,
                SymbolKind::ExternType(ExternPlatformType::Java(found)) if found == java_kind
            ),
            "Java extern symbol for interned id {} has the wrong type",
            name_id.id
        );
    }
}

#[test]
fn core_builtin_type_id_alignment() {
    let compiler = core_only_compiler();
    let interner = Intern::init();
    let types_scope_id = core_types_scope(&compiler);

    for (idx, (interned, builtin_ty, _ns)) in TYPES_NAMESPACE[BUILTIN_TYPES_RANGE]
        .iter()
        .map(builtin_type_entry)
        .enumerate()
    {
        // The dataset is loaded sequentially, so an entry's index is the `TypeId` it gets, and the
        // `CORE_*` constant behind `builtin_ty_to_id` must name that same id
        let core_id = TypeId::new(idx as u32);
        assert_eq!(
            builtin_ty_to_id(builtin_ty.kind()),
            core_id,
            "CORE constant for {:?} does not match its position in the table",
            builtin_ty.kind()
        );

        let type_info: &TypeInfo = &compiler.types[core_id];

        let Type::BuiltinTypeInfo(info) = &type_info.ty else {
            panic!(
                "expected builtin type at {core_id:?}, got {:?}",
                type_info.ty
            );
        };

        assert_eq!(
            info.ty.kind(),
            builtin_ty.kind(),
            "builtin at {core_id:?} does not match the table entry"
        );

        let sym_id = compiler
            .intrinsic_registry
            .builtin_repo
            .as_ref()
            .and_then(|repo| repo.get(info.ty.kind()))
            .expect(BUILTIN_SYMBOL_EXPECTED);
        let name_id = InternedId::new(interned).into_tagged::<UTF8Tag>();
        assert_eq!(
            compiler.scopes[types_scope_id].scope.table.interned_to_sym[&name_id], sym_id,
            "built-in repository must reference the types namespace symbol"
        );
        assert_eq!(
            compiler.intrinsic_registry.glob_implicit_idents[&name_id], sym_id,
            "implicit built-in identifier must reuse the types namespace symbol"
        );
        let sym = &compiler.syms[sym_id];
        assert!(matches!(sym.kind, SymbolKind::Type(id) if id == core_id));
        assert_eq!(
            sym.name_id,
            InternedId::new(interned).into_tagged::<UTF8Tag>(),
            "symbol name for {} does not match its interned id",
            interner.extract_utf8_str(InternedId::new(interned).into_tagged::<UTF8Tag>())
        );
    }
}

#[test]
fn core_unknown_type_id_alignment() {
    let compiler = core_only_compiler();
    let type_info = &compiler.types[CORE_UNKNOWN];

    assert!(
        matches!(type_info.ty, Type::Unknown),
        "expected Type::Unknown at CORE_UNKNOWN, got {:?}",
        type_info.ty
    );
}

#[test]
fn core_boundaries_follow_builtins() {
    let compiler = core_only_compiler();

    // Boundaries are pushed directly after the unknown type
    let first = CORE_UNKNOWN.id + 1;

    let types_scope_id = core_types_scope(&compiler);
    for (idx, base) in TYPES_NAMESPACE[BOUNDARIES_RANGE].iter().enumerate() {
        let InstantiationSymbolKind::Type(ty) = &base.kind else {
            unreachable!()
        };
        let InstantiationTypeKind::Boundary(flags) = ty.kind else {
            unreachable!()
        };
        let type_id = TypeId::new(first + idx as u32);
        let type_info = &compiler.types[type_id];

        let Type::Boundaries(found) = type_info.ty else {
            panic!(
                "expected boundary type at {type_id:?}, got {:?}",
                type_info.ty
            );
        };

        assert_eq!(found, flags, "boundary at {type_id:?} does not match");

        let sym_id = compiler.scopes[types_scope_id].scope.table.interned_to_sym[&base.name_id];
        assert_eq!(
            compiler.intrinsic_registry.glob_implicit_idents[&base.name_id], sym_id,
            "implicit boundary identifier must reuse the types namespace symbol"
        );
        let sym = &compiler.syms[sym_id];
        assert!(
            matches!(sym.sym_origin, SymbolOrigin::Module(id) if id == compiler.intrinsic_registry.core_mod_id)
        );
        assert!(
            matches!(sym.kind, SymbolKind::Type(id) if id == type_id),
            "boundary symbol does not point at its type"
        );
    }
}

/// `TypeId` of the first core function, which is pushed after the builtins, the unknown type and
/// the boundaries
fn first_core_func_type_id() -> u32 {
    CORE_UNKNOWN.id + 1 + BOUNDARIES_RANGE.len() as u32
}

fn expect_core_func(base: &InstantiationSymbolBase) -> &InstantiationFunc {
    let InstantiationSymbolKind::Type(InstantiationType {
        kind: InstantiationTypeKind::Func(func),
    }) = &base.kind
    else {
        panic!("expected core function, got {:?}", base.kind);
    };
    func
}

#[test]
fn core_funcs_follow_boundaries() {
    let compiler = core_only_compiler();
    let first = first_core_func_type_id();

    for (idx, base) in FUNCS_NAMESPACE.iter().enumerate() {
        let core_func = expect_core_func(base);
        let type_id = TypeId::new(first + idx as u32);
        let type_info = &compiler.types[type_id];

        let Type::Func(func_def) = &type_info.ty else {
            panic!("expected func type at {type_id:?}, got {:?}", type_info.ty);
        };

        assert_eq!(func_def.builtin_kind, core_func.kind, "kind at {type_id:?}");
        assert_eq!(func_def.name_id, base.name_id, "name at {type_id:?}");
        assert_eq!(
            func_def.builtin_kind.form().is_callable(),
            core_func.kind.form().is_callable(),
            "is_callable at {type_id:?}"
        );
        assert_eq!(func_def.flags, core_func.flags, "flags at {type_id:?}");
        let is_assertion = matches!(
            core_func.kind,
            BuiltinFuncKind::StaticAssert | BuiltinFuncKind::Assert
        );
        assert_eq!(
            func_def.flags.affects_type_constraint(),
            !is_assertion,
            "affects_type_constraint at {type_id:?}"
        );
        assert_eq!(
            func_def.flags.needs_const_eval(),
            core_func.kind == BuiltinFuncKind::StaticAssert,
            "needs_const_eval at {type_id:?}"
        );
        assert_eq!(
            func_def.type_constraints, core_func.type_constraints,
            "type_constraints at {type_id:?}"
        );
        let layout = &func_def.arg_layout;
        let core_layout = &core_func.arg_layout;
        assert_eq!(
            layout.higher_arg_constraints, core_layout.higher_arg_constraints,
            "higher argument constraints at {type_id:?}"
        );
        assert_eq!(
            layout.args.len(),
            core_layout.args.len(),
            "argument count at {type_id:?}"
        );
        for (arg_idx, (arg, core_arg)) in layout.args.iter().zip(core_layout.args).enumerate() {
            assert_eq!(
                arg.ty_constraints, core_arg.ty_constraints,
                "constraints for argument {arg_idx} at {type_id:?}"
            );
        }
        assert!(
            func_def.instances.is_empty(),
            "expected no instances at startup for {:?}",
            core_func.kind
        );
    }
}

#[test]
fn core_funcs_are_symbols_in_funcs_namespace() {
    let compiler = core_only_compiler();
    let first = first_core_func_type_id();

    let core_mod_id = compiler.intrinsic_registry.core_mod_id;
    let core_scope_id = compiler.extract_scope_id(ScopeType::Core, core_mod_id);
    let funcs_name_id = intern::INTERNED_FUNCS.into_tagged::<UTF8Tag>();
    let funcs_sym_id = compiler.scopes[core_scope_id].scope.table.interned_to_sym[&funcs_name_id];
    let funcs_sym = &compiler.syms[funcs_sym_id];
    assert!(matches!(funcs_sym.kind, SymbolKind::Namespace));
    assert!(matches!(funcs_sym.sym_origin, SymbolOrigin::Module(id) if id == core_mod_id));
    assert!(compiler.mods[core_mod_id].exports.contains(&funcs_sym_id));
    let Some(AssociatedScopeKind::Scope(funcs_scope_id)) = funcs_sym.associated_scope else {
        panic!("core::funcs must own a scope");
    };
    let funcs_scope = &compiler.scopes[funcs_scope_id];
    assert_eq!(funcs_scope.sym_owner, Some(funcs_sym_id));
    assert_eq!(funcs_scope.mod_owner, core_mod_id);
    assert_eq!(funcs_scope.scope.scope_type, ScopeType::Core);
    let table = &funcs_scope.scope.table;
    assert_eq!(table.interned_to_sym.len(), FUNCS_NAMESPACE.len());

    for (idx, base) in FUNCS_NAMESPACE.iter().enumerate() {
        let core_func = expect_core_func(base);
        let type_id = TypeId::new(first + idx as u32);
        let name_id = base.name_id;

        let sym_id = *table
            .interned_to_sym
            .get(&name_id)
            .unwrap_or_else(|| panic!("core func {:?} is not in core::funcs", core_func.kind));

        let sym = &compiler.syms[sym_id];

        assert_eq!(
            compiler.intrinsic_registry.glob_implicit_idents[&name_id], sym_id,
            "implicit symbol for {:?}",
            core_func.kind
        );
        assert_eq!(sym.name_id, name_id, "symbol name for {:?}", core_func.kind);
        assert!(
            matches!(sym.kind, SymbolKind::Type(id) if id == type_id),
            "symbol for {:?} does not point at {type_id:?}",
            core_func.kind
        );

        let Type::Func(func_def) = &compiler.types[type_id].ty else {
            panic!("expected func type at {type_id:?}");
        };

        assert_eq!(
            func_def.self_id.inner(),
            sym_id,
            "func def for {:?} does not point back at its symbol",
            core_func.kind
        );
    }
}

#[test]
fn core_predicates_have_fixed_bool_return_types() {
    let compiler = core_only_compiler();
    let first = first_core_func_type_id();

    for idx in 0..FUNCS_NAMESPACE.len() {
        let type_id = TypeId::new(first + idx as u32);
        let Type::Func(func_def) = &compiler.types[type_id].ty else {
            panic!("expected func type at {type_id:?}");
        };

        assert!(
            matches!(
                func_def.builtin_kind.ret_type_behavior(),
                RetTypeBehavior::Only(FuncSpecificType::Bool)
            ),
            "expected a fixed bool return type for {:?}",
            func_def.builtin_kind
        );
    }
}

#[test]
fn core_math_funcs_use_operator_boundaries_and_derive_return_types() {
    let compiler = core_only_compiler();
    let core_mod_id = compiler.intrinsic_registry.core_mod_id;
    let core_scope_id = compiler.extract_scope_id(ScopeType::Core, core_mod_id);
    let math_name_id = intern::INTERNED_MATH.into_tagged::<UTF8Tag>();
    let math_sym_id = compiler.scopes[core_scope_id].scope.table.interned_to_sym[&math_name_id];
    let Some(AssociatedScopeKind::Scope(math_scope_id)) =
        compiler.syms[math_sym_id].associated_scope
    else {
        panic!("core::math must own a scope");
    };

    let cases = [
        (
            intern::INTERNED_ADD,
            BuiltinFuncKind::Add,
            TypeBoundaryFlags::ADD,
            ChrnClassified::Plus,
        ),
        (
            intern::INTERNED_SUB,
            BuiltinFuncKind::Sub,
            TypeBoundaryFlags::SUB,
            ChrnClassified::Hyphen,
        ),
        (
            intern::INTERNED_MULT,
            BuiltinFuncKind::Mult,
            TypeBoundaryFlags::MULT,
            ChrnClassified::Asterisk,
        ),
        (
            intern::INTERNED_DIV,
            BuiltinFuncKind::Div,
            TypeBoundaryFlags::DIV,
            ChrnClassified::Slash,
        ),
    ];

    for (name_id, kind, boundary, operator) in cases {
        let name_id = name_id.into_tagged::<UTF8Tag>();
        let sym_id = compiler.scopes[math_scope_id].scope.table.interned_to_sym[&name_id];
        let SymbolKind::Type(type_id) = compiler.syms[sym_id].kind else {
            panic!("expected {kind:?} to point to a type");
        };
        let Type::Func(func_def) = &compiler.types[type_id].ty else {
            panic!("expected func type at {type_id:?}");
        };

        assert_eq!(func_def.builtin_kind, kind);
        assert_eq!(func_def.flags, FuncDefFlags::NONE, "{kind:?}");
        assert_eq!(kind.to_classified(), operator, "{kind:?}");
        assert_eq!(kind.name_id(), name_id, "{kind:?}");
        assert!(func_def.builtin_kind.form().is_callable(), "{kind:?}");
        assert!(func_def.instances.is_empty(), "{kind:?}");
        let layout = &func_def.arg_layout;
        assert_eq!(layout.args.len(), 2, "{kind:?}");
        let constraint = FuncArgTypeConstraint::ExpectedType(ExpectedKindType::Kind(
            TypeKind::Boundaries(boundary),
        ));
        for arg in &layout.args {
            assert_eq!(
                arg.ty_constraints,
                std::slice::from_ref(&constraint),
                "{kind:?}"
            );
        }
        assert_eq!(
            layout.higher_arg_constraints,
            [HigherFuncArgConstraint::AllSameFuncType],
            "{kind:?}"
        );
        for param_type in [FuncSpecificType::Integer, FuncSpecificType::Float] {
            assert_eq!(
                FuncSpecificType::from_builtin_func_kind(func_def.builtin_kind, &[param_type; 2]),
                param_type,
                "{kind:?} should return the same type as its arguments for {param_type:?}"
            );
        }
    }
}

#[test]
fn startup_reservations_match_loaded_data() {
    let compiler = core_only_compiler();
    let ns_counts = core_instantiation_reservations();

    let expected_type_count =
        TYPES_NAMESPACE.len() + FUNCS_NAMESPACE.len() + MATH_NAMESPACE.len() + 1;
    assert_eq!(compiler.types.len(), expected_type_count);
    assert_eq!(compiler.types.capacity(), expected_type_count);

    // A module binds its own name plus one identifier per import -- the alias when given, the file
    // name otherwise. An identifier already bound in the module's scope is filtered out, which is
    // what happens to the implicit `core` import inside the `core` module itself.
    let expected_module_symbol_count: usize = compiler
        .mods
        .iter()
        .map(|module| {
            let mut idents: Vec<InternedIdUTF8> = vec![module.name_id];
            for import in &module.imports {
                let ident = import
                    .sp_alias_id
                    .as_ref()
                    .map(|alias| alias.inner)
                    .unwrap_or(import.name_id);
                if !idents.contains(&ident) {
                    idents.push(ident);
                }
            }
            idents.len()
        })
        .sum();
    let expected_symbol_count = TYPES_NAMESPACE.len()
        + FUNCS_NAMESPACE.len()
        + MATH_NAMESPACE.len()
        + expected_module_symbol_count
        + ns_counts.symbols;
    assert_eq!(compiler.syms.len(), expected_symbol_count);
    assert_eq!(compiler.syms.capacity(), expected_symbol_count);

    assert_eq!(
        compiler.directives.len(),
        UNPARAMETERIZED_DIRECTIVES_DATASET.len()
    );
    assert_eq!(
        compiler.directives.capacity(),
        UNPARAMETERIZED_DIRECTIVES_DATASET.len()
    );

    // `load_core` creates the core, types, funcs, and math scopes plus built-in intrinsic namespaces;
    // module-symbol registration creates one compiler scope per module, including core.
    let expected_scope_count = compiler.mods.len() + 1 + ns_counts.scopes;
    assert_eq!(compiler.scopes.len(), expected_scope_count);
    assert_eq!(compiler.scopes.capacity(), expected_scope_count);

    let core_mod = &compiler.mods[compiler.intrinsic_registry.core_mod_id];
    let expected_core_exports = CORE_NAMESPACE.len();
    assert_eq!(core_mod.exports.len(), expected_core_exports);
    assert_eq!(core_mod.exports.capacity(), expected_core_exports);
}

#[test]
fn startup_reservations_include_user_module_symbols() {
    let import = Import::new(
        InternedId::new(0).into_tagged::<UTF8Tag>(),
        ImportKind::Core(Default::default()),
        Some(SpannedContainer::new(
            InternedId::new(1).into_tagged::<UTF8Tag>(),
            SourceSpan::default(),
        )),
    );
    let module = Module::new(
        InternedId::new(2).into_tagged::<UTF8Tag>(),
        Default::default(),
        ModuleFlagMetadata::none(),
        Default::default(),
        None,
        vec![import],
        ModuleKind::User(UserModuleMetadata::new(SourceRegionId::new(0))),
    );
    let compiler = ChrnCompiler::init(Arena::from(vec![module]));
    let ns_counts = core_instantiation_reservations();

    // A module binds its own name plus one identifier per import -- the alias when given, the file
    // name otherwise. An identifier already bound in the module's scope is filtered out, which is
    // what happens to the implicit `core` import inside the `core` module itself.
    let expected_module_symbol_count: usize = compiler
        .mods
        .iter()
        .map(|module| {
            let mut idents: Vec<InternedIdUTF8> = vec![module.name_id];
            for import in &module.imports {
                let ident = import
                    .sp_alias_id
                    .as_ref()
                    .map(|alias| alias.inner)
                    .unwrap_or(import.name_id);
                if !idents.contains(&ident) {
                    idents.push(ident);
                }
            }
            idents.len()
        })
        .sum();
    let expected_symbol_count = TYPES_NAMESPACE.len()
        + FUNCS_NAMESPACE.len()
        + MATH_NAMESPACE.len()
        + expected_module_symbol_count
        + ns_counts.symbols;

    assert_eq!(compiler.syms.len(), expected_symbol_count);
    assert_eq!(compiler.syms.capacity(), expected_symbol_count);
    let expected_scope_count = compiler.mods.len() + 1 + ns_counts.scopes;
    assert_eq!(compiler.scopes.len(), expected_scope_count);
    assert_eq!(compiler.scopes.capacity(), expected_scope_count);
}

// -- Intrinsic namespaces --

/// Both halves of a `MAX`/`MIN` pair, as they appear in the compiler after `load_core`.
struct RegisteredConstant<'a> {
    sym: &'a Symbol,
    var: &'a VarDef,
    val: &'a ValueInfo,
    expr: &'a ResolvedExpr,
}

/// Looks up `name_id` in the scope a namespaced built-in owns and gathers everything
/// `register_instantiation_var` pushed for it.
fn registered_constant<'a>(
    compiler: &'a ChrnCompiler,
    scope_id: ScopeId,
    name_id: InternedIdUTF8,
) -> RegisteredConstant<'a> {
    let sym_id = compiler.get_scope(scope_id).scope.table.interned_to_sym[&name_id];
    let sym = &compiler.syms[sym_id];

    let SymbolKind::Variable(var_id) = sym.kind else {
        panic!(
            "`{name_id:?}` in {scope_id:?} is not a variable, got {:?}",
            sym.kind
        );
    };

    let var = &compiler.vars[var_id];

    let VariableState::ValueInfo(val_info_id) = var.state else {
        panic!("`{name_id:?}` in {scope_id:?} has no known value");
    };

    let val = &compiler.val_infos[val_info_id];
    let expr = &compiler.exprs[val.expr_id];

    RegisteredConstant {
        sym,
        var,
        val,
        expr,
    }
}

/// The scope a namespaced built-in owns, or `None` when the entry declares no namespace.
/// Panics when the two disagree, since `register_builtin` derives one from the other.
fn builtin_ns_scope(
    compiler: &ChrnCompiler,
    type_id: TypeId,
    ns: &[InstantiationSymbolBase],
) -> Option<ScopeId> {
    let Type::BuiltinTypeInfo(info) = &compiler.types[type_id].ty else {
        panic!(
            "expected a builtin at {type_id:?}, got {:?}",
            compiler.types[type_id].ty
        );
    };

    let sym_id = compiler
        .intrinsic_registry
        .builtin_repo
        .as_ref()
        .and_then(|repo| repo.get(info.ty.kind()))
        .expect(BUILTIN_SYMBOL_EXPECTED);

    match compiler.syms[sym_id].associated_scope {
        Some(AssociatedScopeKind::Scope(scope_id)) => {
            assert!(
                !ns.is_empty(),
                "builtin at {type_id:?} declares no namespace but owns {scope_id:?}"
            );
            Some(scope_id)
        }
        None => {
            assert!(
                ns.is_empty(),
                "builtin at {type_id:?} declares a namespace but owns no scope"
            );
            None
        }
        other => panic!("builtin at {type_id:?} has a non-scope association: {other:?}"),
    }
}

/// `Value` has no `PartialEq`, and only the variants `InstantiationValueKind` can produce are compared.
fn same_value(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::ArbitraryInt(l), Value::ArbitraryInt(r)) => l == r,
        // Bit equality rather than `==` so a bound that lost precision on the way in fails
        (Value::ArbitraryFloat(l), Value::ArbitraryFloat(r)) => l.to_bits() == r.to_bits(),
        (Value::Bool(l), Value::Bool(r)) => l == r,
        (Value::Char(l), Value::Char(r)) => l == r,
        (Value::InternedStr(l), Value::InternedStr(r)) => l == r,
        _ => false,
    }
}

#[test]
fn core_namespaced_builtins_own_a_core_scope() {
    let compiler = core_only_compiler();
    let core_mod_id = compiler.intrinsic_registry.core_mod_id;

    for (idx, (_, builtin_ty, ns)) in TYPES_NAMESPACE[BUILTIN_TYPES_RANGE]
        .iter()
        .map(builtin_type_entry)
        .enumerate()
    {
        let type_id = TypeId::new(idx as u32);
        let Some(scope_id) = builtin_ns_scope(&compiler, type_id, ns) else {
            continue;
        };

        let Type::BuiltinTypeInfo(info) = &compiler.types[type_id].ty else {
            unreachable!("checked by `builtin_ns_scope`");
        };
        let scope_info = compiler.get_scope(scope_id);

        let sym_id = compiler
            .intrinsic_registry
            .builtin_repo
            .as_ref()
            .and_then(|repo| repo.get(info.ty.kind()))
            .expect(BUILTIN_SYMBOL_EXPECTED);

        assert_eq!(
            scope_info.sym_owner,
            Some(sym_id),
            "namespace scope of {:?} is not owned by its builtin's symbol",
            builtin_ty.kind()
        );
        assert_eq!(
            scope_info.mod_owner,
            core_mod_id,
            "namespace scope of {:?} is not owned by the core module",
            builtin_ty.kind()
        );
        assert_eq!(
            scope_info.scope.scope_type,
            ScopeType::Core,
            "namespace scope of {:?} is not a core scope",
            builtin_ty.kind()
        );
        assert_eq!(
            scope_info.scope.table.interned_to_sym.len(),
            ns.len(),
            "namespace scope of {:?} does not hold exactly its dataset entries",
            builtin_ty.kind()
        );
    }
}

/// Existing float namespace order is compatibility-sensitive. New metadata must be appended so
/// the positional identities of the original constants remain stable.
#[test]
fn core_float_namespace_ieee_metadata_is_append_only() {
    let legacy_prefix = [
        intern::INTERNED_MAX_UPPER,
        intern::INTERNED_MIN_UPPER,
        intern::INTERNED_BITS_UPPER,
        intern::INTERNED_BYTES_UPPER,
        intern::INTERNED_RADIX,
        intern::INTERNED_DIGITS,
        intern::INTERNED_MANTISSA_DIGITS,
        intern::INTERNED_EPSILON,
        intern::INTERNED_INF,
        intern::INTERNED_NEG_INF,
        intern::INTERNED_NAN,
        intern::INTERNED_MIN_POSITIVE,
        intern::INTERNED_PI_UPPER,
        intern::INTERNED_E_UPPER,
        intern::INTERNED_TAU,
        intern::INTERNED_FRAC_1_PI,
        intern::INTERNED_FRAC_1_SQRT_2,
        intern::INTERNED_FRAC_2_PI,
        intern::INTERNED_FRAC_2_SQRT_PI,
        intern::INTERNED_FRAC_PI_2,
        intern::INTERNED_FRAC_PI_3,
        intern::INTERNED_FRAC_PI_4,
        intern::INTERNED_FRAC_PI_6,
        intern::INTERNED_FRAC_PI_8,
        intern::INTERNED_LN_2,
        intern::INTERNED_LN_10,
        intern::INTERNED_LOG2_10,
        intern::INTERNED_LOG2_E,
        intern::INTERNED_LOG10_2,
        intern::INTERNED_LOG10_E,
        intern::INTERNED_SQRT_2,
        intern::INTERNED_SQRT_3,
        intern::INTERNED_GOLDEN_RATIO,
        intern::INTERNED_EULER_GAMMA,
    ];
    let ieee_suffix = [
        intern::INTERNED_SIGN_BITS,
        intern::INTERNED_EXPONENT_BITS,
        intern::INTERNED_SIGNIFICAND_BITS,
        intern::INTERNED_STORED_SIGNIFICAND_BITS,
        intern::INTERNED_EXPONENT_BIAS,
        intern::INTERNED_MIN_NORMAL_EXPONENT,
        intern::INTERNED_MAX_NORMAL_EXPONENT,
        intern::INTERNED_MIN_SUBNORMAL_EXPONENT,
    ];

    for kind in [
        BuiltinTypeKind::F16,
        BuiltinTypeKind::F32,
        BuiltinTypeKind::F64,
    ] {
        let (_, _, namespace) = TYPES_NAMESPACE[BUILTIN_TYPES_RANGE]
            .iter()
            .map(builtin_type_entry)
            .find(|(_, builtin_ty, _)| builtin_ty.kind() == kind)
            .expect(IEEE_FLOAT_EXPECTED);
        let names: Vec<InternedId> = namespace.iter().map(|base| base.name_id.inner()).collect();

        assert!(
            names.starts_with(&legacy_prefix),
            "{kind:?} legacy namespace prefix changed"
        );
        assert_eq!(
            names.get(legacy_prefix.len()..legacy_prefix.len() + ieee_suffix.len()),
            Some(ieee_suffix.as_slice()),
            "{kind:?} IEEE metadata order changed"
        );
    }

    let f128_prefix = [
        intern::INTERNED_BITS_UPPER,
        intern::INTERNED_BYTES_UPPER,
        intern::INTERNED_RADIX,
        intern::INTERNED_DIGITS,
        intern::INTERNED_MANTISSA_DIGITS,
    ];
    let (_, _, f128_namespace) = TYPES_NAMESPACE[BUILTIN_TYPES_RANGE]
        .iter()
        .map(builtin_type_entry)
        .find(|(_, builtin_ty, _)| builtin_ty.kind() == BuiltinTypeKind::F128)
        .expect("f128 should be present in the core dataset");
    let names: Vec<InternedId> = f128_namespace
        .iter()
        .map(|base| base.name_id.inner())
        .collect();

    assert!(names.starts_with(&f128_prefix), "F128 prefix changed");
    assert_eq!(
        names.get(f128_prefix.len()..f128_prefix.len() + ieee_suffix.len()),
        Some(ieee_suffix.as_slice()),
        "F128 IEEE metadata order changed"
    );
}

#[test]
fn representative_core_namespace_values_are_registered() {
    let compiler = core_only_compiler();
    let cases = [
        (
            BuiltinTypeKind::I8,
            intern::INTERNED_MIN_UPPER,
            BuiltinTypeKind::I64,
            Value::ArbitraryInt(ArbitraryIntKind::I64(i8::MIN as i64)),
        ),
        (
            BuiltinTypeKind::U64,
            intern::INTERNED_MAX_UPPER,
            BuiltinTypeKind::U64,
            Value::ArbitraryInt(ArbitraryIntKind::U64(u64::MAX)),
        ),
        (
            BuiltinTypeKind::U128,
            intern::INTERNED_MAX_UPPER,
            BuiltinTypeKind::BigInt,
            Value::ArbitraryInt(ArbitraryIntKind::BigInt(IBig::from_parts_const(
                dashu_int::Sign::Positive,
                u128::MAX,
            ))),
        ),
        (
            BuiltinTypeKind::F16,
            intern::INTERNED_PI_UPPER,
            BuiltinTypeKind::F64,
            Value::ArbitraryFloat(ArbitraryFloatKind::F64(3.140625)),
        ),
        (
            BuiltinTypeKind::Char,
            intern::INTERNED_NUL,
            BuiltinTypeKind::Char,
            Value::Char('\0'),
        ),
        (
            BuiltinTypeKind::Str,
            intern::INTERNED_NEWLINE_UPPER,
            BuiltinTypeKind::Str,
            Value::InternedStr(intern::INTERNED_NEWLINE_VALUE.into_tagged::<UTF8Tag>()),
        ),
    ];

    for (owner_kind, name, value_kind, expected) in cases {
        let (_, _, namespace) = TYPES_NAMESPACE[BUILTIN_TYPES_RANGE]
            .iter()
            .map(builtin_type_entry)
            .find(|(_, builtin_ty, _)| builtin_ty.kind() == owner_kind)
            .unwrap();
        let scope_id =
            builtin_ns_scope(&compiler, builtin_ty_to_id(owner_kind), namespace).unwrap();
        let found = registered_constant(&compiler, scope_id, name.into_tagged::<UTF8Tag>());

        assert_eq!(found.sym.name_id, name.into_tagged::<UTF8Tag>());
        assert!(
            matches!(found.sym.sym_origin, SymbolOrigin::Module(id) if id == compiler.intrinsic_registry.core_mod_id)
        );
        assert!(matches!(found.sym.kind, SymbolKind::Variable(_)));
        assert!(matches!(found.var.meta, VariableMetadata::Generated));
        assert_eq!(found.val.type_id, builtin_ty_to_id(value_kind));
        assert!(same_value(
            &compiler.vals[found.val.const_val_id.unwrap()],
            &expected
        ));
        assert_eq!(found.expr.type_id, found.val.type_id);
        assert!(
            matches!(found.expr.expr_hir, ExprHir::LiteralVal(val_info_id) if val_info_id == found.expr.val_info_id)
        );
        assert!(matches!(found.expr.meta, ResolvedExprMetadata::Generated));
        assert_eq!(
            compiler.val_infos[found.expr.val_info_id].expr_id,
            found.val.expr_id
        );
    }
}

#[test]
fn core_namespace_constants_stay_out_of_the_core_scope() {
    let compiler = core_only_compiler();
    let core_mod_id = compiler.intrinsic_registry.core_mod_id;
    let core_scope_id = compiler.extract_scope_id(ScopeType::Core, core_mod_id);
    let table = &compiler.get_scope(core_scope_id).scope.table;

    // Intrinsic namespace constants are only reachable through the built-in that owns them.
    // Leaking them into the core scope would make them resolve bare, and would collide across the ten namespaces
    for (_, _, ns) in TYPES_NAMESPACE[BUILTIN_TYPES_RANGE]
        .iter()
        .map(builtin_type_entry)
    {
        for base in ns.iter() {
            assert!(
                !table.interned_to_sym.contains_key(&base.name_id),
                "core scope must not bind the intrinsic constant at interned id {}",
                base.name_id.inner().id
            );
        }
    }

    let core_mod = &compiler.mods[core_mod_id];
    assert_eq!(
        core_mod.exports.len(),
        table.interned_to_sym.len(),
        "core exports must be exactly what the core scope binds"
    );
}

#[test]
fn core_namespace_arenas_are_reserved_exactly() {
    let compiler = core_only_compiler();
    let ns_counts = core_instantiation_reservations();

    // One `VarDef`, one `ResolvedExpr`, and one `ValueInfo` per constant, and nothing else has
    // been pushed yet, so the arenas are exactly as long as they were reserved
    for (label, len, capacity) in [
        ("variables", compiler.vars.len(), compiler.vars.capacity()),
        ("exprs", compiler.exprs.len(), compiler.exprs.capacity()),
        (
            "values",
            compiler.val_infos.len(),
            compiler.val_infos.capacity(),
        ),
    ] {
        assert_eq!(len, ns_counts.variables, "{label} length");
        assert_eq!(capacity, ns_counts.variables, "{label} capacity");
    }

    for (idx, var) in compiler.vars.iter().enumerate() {
        let var_id = VariableId::new(idx as u32);
        let sym = &compiler.syms[var.self_id.inner()];

        assert!(
            matches!(sym.kind, SymbolKind::Variable(found) if found == var_id),
            "variable {idx} and its symbol do not point at each other"
        );
    }
}

// -- `count_instantiation_bases` --

static COUNT_LEAF_DATASET: [InstantiationSymbolBase; 2] = [
    InstantiationSymbolBase::new(
        intern::INTERNED_MAX_UPPER.into_tagged::<UTF8Tag>(),
        InstantiationSymbolOrigin::Compiler,
        ScopeType::Compiler,
        None,
        false,
        InstantiationSymbolKind::Variable(InstantiationVar::new(
            InstantiationTypeKind::BuiltinType(BuiltinType::I8),
            InstantiationValueKind::I64(1),
        )),
    ),
    InstantiationSymbolBase::new(
        intern::INTERNED_INT.into_tagged::<UTF8Tag>(),
        InstantiationSymbolOrigin::Compiler,
        ScopeType::Compiler,
        None,
        false,
        InstantiationSymbolKind::ExternType(ExternPlatformType::Java(JavaTypeKind::Int)),
    ),
];

static COUNT_ROOT_DATASET: [InstantiationSymbolBase; 5] = [
    InstantiationSymbolBase::new(
        intern::INTERNED_TYPES_LOWER.into_tagged::<UTF8Tag>(),
        InstantiationSymbolOrigin::Compiler,
        ScopeType::Compiler,
        Some(InstantiationNamespace::new(&COUNT_LEAF_DATASET)),
        false,
        InstantiationSymbolKind::Namespace,
    ),
    InstantiationSymbolBase::new(
        intern::INTERNED_MIN_UPPER.into_tagged::<UTF8Tag>(),
        InstantiationSymbolOrigin::Compiler,
        ScopeType::Compiler,
        None,
        false,
        InstantiationSymbolKind::Variable(InstantiationVar::new(
            InstantiationTypeKind::BuiltinType(BuiltinType::I8),
            InstantiationValueKind::I64(0),
        )),
    ),
    InstantiationSymbolBase::new(
        intern::INTERNED_I8.into_tagged::<UTF8Tag>(),
        InstantiationSymbolOrigin::Compiler,
        ScopeType::Core,
        Some(InstantiationNamespace::new(&COUNT_LEAF_DATASET)),
        false,
        InstantiationSymbolKind::Type(InstantiationType::new(InstantiationTypeKind::BuiltinType(
            BuiltinType::I8,
        ))),
    ),
    InstantiationSymbolBase::new(
        intern::INTERNED_NIL.into_tagged::<UTF8Tag>(),
        InstantiationSymbolOrigin::Compiler,
        ScopeType::Core,
        None,
        false,
        InstantiationSymbolKind::Type(InstantiationType::new(InstantiationTypeKind::BuiltinType(
            BuiltinType::Nil,
        ))),
    ),
    InstantiationSymbolBase::new(
        intern::INTERNED_RUNTIME.into_tagged::<UTF8Tag>(),
        InstantiationSymbolOrigin::Compiler,
        ScopeType::Core,
        Some(InstantiationNamespace::new(&[])),
        false,
        InstantiationSymbolKind::Type(InstantiationType::new(InstantiationTypeKind::BuiltinType(
            BuiltinType::Runtime,
        ))),
    ),
];

/// Reservations descend through both namespaces and type-owned namespaces. Empty and absent
/// type namespaces contribute no scope or members.
#[test]
fn count_instantiation_bases_descends_into_namespaces() {
    let counts = count_instantiation_bases(&COUNT_ROOT_DATASET);

    // Five root symbols, two members of the namespace, and two members of the type.
    assert_eq!(counts.symbols, 9);
    // The namespace and the populated type each own a scope.
    assert_eq!(counts.scopes, 2);
    // One root variable and one variable in each populated namespace.
    assert_eq!(counts.variables, 3);
}

#[test]
fn representative_float_math_constants_are_loaded() {
    let compiler = core_only_compiler();

    // `f16` has no stable Rust source, so these are the `f64` constants rounded to binary16,
    // spelled out as the exact `f64` holding each rounded value.
    let expected_f16 = [
        (intern::INTERNED_PI_UPPER, 3.140625),
        (intern::INTERNED_EULER_GAMMA, 0.5771484375),
    ];

    let expected_f32 = [
        (intern::INTERNED_PI_UPPER, std::f32::consts::PI as f64),
        (
            intern::INTERNED_EULER_GAMMA,
            std::f32::consts::EULER_GAMMA as f64,
        ),
    ];

    let expected_f64 = [
        (intern::INTERNED_PI_UPPER, std::f64::consts::PI),
        (intern::INTERNED_EULER_GAMMA, std::f64::consts::EULER_GAMMA),
    ];

    let f16_entry = TYPES_NAMESPACE[BUILTIN_TYPES_RANGE]
        .iter()
        .map(builtin_type_entry)
        .find(|(_, b, _)| b.kind() == BuiltinTypeKind::F16)
        .unwrap();
    let f16_scope = builtin_ns_scope(
        &compiler,
        builtin_ty_to_id(BuiltinTypeKind::F16),
        f16_entry.2,
    )
    .unwrap();

    for (name_id, expected_val) in expected_f16 {
        let rc = registered_constant(&compiler, f16_scope, name_id.into_tagged::<UTF8Tag>());
        assert_eq!(rc.val.type_id, builtin_ty_to_id(BuiltinTypeKind::F64));
        assert!(same_value(
            &compiler.vals[rc.val.const_val_id.unwrap()],
            &Value::ArbitraryFloat(ArbitraryFloatKind::F64(expected_val))
        ));
    }

    let f32_entry = TYPES_NAMESPACE[BUILTIN_TYPES_RANGE]
        .iter()
        .map(builtin_type_entry)
        .find(|(_, b, _)| b.kind() == BuiltinTypeKind::F32)
        .unwrap();
    let f32_scope = builtin_ns_scope(
        &compiler,
        builtin_ty_to_id(BuiltinTypeKind::F32),
        f32_entry.2,
    )
    .unwrap();

    for (name_id, expected_val) in expected_f32 {
        let rc = registered_constant(&compiler, f32_scope, name_id.into_tagged::<UTF8Tag>());
        assert_eq!(rc.val.type_id, builtin_ty_to_id(BuiltinTypeKind::F64));
        assert!(same_value(
            &compiler.vals[rc.val.const_val_id.unwrap()],
            &Value::ArbitraryFloat(ArbitraryFloatKind::F64(expected_val))
        ));
    }

    let f64_entry = TYPES_NAMESPACE[BUILTIN_TYPES_RANGE]
        .iter()
        .map(builtin_type_entry)
        .find(|(_, b, _)| b.kind() == BuiltinTypeKind::F64)
        .unwrap();
    let f64_scope = builtin_ns_scope(
        &compiler,
        builtin_ty_to_id(BuiltinTypeKind::F64),
        f64_entry.2,
    )
    .unwrap();

    for (name_id, expected_val) in expected_f64 {
        let rc = registered_constant(&compiler, f64_scope, name_id.into_tagged::<UTF8Tag>());
        assert_eq!(rc.val.type_id, builtin_ty_to_id(BuiltinTypeKind::F64));
        assert!(same_value(
            &compiler.vals[rc.val.const_val_id.unwrap()],
            &Value::ArbitraryFloat(ArbitraryFloatKind::F64(expected_val))
        ));
    }
}

#[test]
fn representative_core_namespaces_declare_bits_and_bytes() {
    let compiler = core_only_compiler();

    let expected_bits_bytes: &[(BuiltinTypeKind, u64, u64)] = &[
        (BuiltinTypeKind::I8, 8, 1),
        (BuiltinTypeKind::F32, 32, 4),
        (BuiltinTypeKind::U128, 128, 16),
        (BuiltinTypeKind::Bool, 1, 1),
        (BuiltinTypeKind::Char, 32, 4),
    ];

    let u64_type_id = builtin_ty_to_id(BuiltinTypeKind::U64);

    for &(kind, expected_bits, expected_bytes) in expected_bits_bytes {
        let type_id = builtin_ty_to_id(kind);
        let entry = TYPES_NAMESPACE[BUILTIN_TYPES_RANGE]
            .iter()
            .map(builtin_type_entry)
            .find(|(_, b, _)| b.kind() == kind)
            .unwrap();
        let scope_id = builtin_ns_scope(&compiler, type_id, entry.2).unwrap();

        let bits_rc = registered_constant(
            &compiler,
            scope_id,
            intern::INTERNED_BITS_UPPER.into_tagged::<UTF8Tag>(),
        );
        assert_eq!(bits_rc.val.type_id, u64_type_id);
        assert!(same_value(
            &compiler.vals[bits_rc.val.const_val_id.unwrap()],
            &Value::ArbitraryInt(ArbitraryIntKind::U64(expected_bits))
        ));

        let bytes_rc = registered_constant(
            &compiler,
            scope_id,
            intern::INTERNED_BYTES_UPPER.into_tagged::<UTF8Tag>(),
        );
        assert_eq!(bytes_rc.val.type_id, u64_type_id);
        assert!(same_value(
            &compiler.vals[bytes_rc.val.const_val_id.unwrap()],
            &Value::ArbitraryInt(ArbitraryIntKind::U64(expected_bytes))
        ));
    }
}

#[test]
fn float_namespace_declares_radix_but_integer_namespace_does_not() {
    let compiler = core_only_compiler();
    let u64_type_id = builtin_ty_to_id(BuiltinTypeKind::U64);

    for (kind, expected) in [
        (BuiltinTypeKind::F32, Some(2)),
        (BuiltinTypeKind::I32, None),
    ] {
        let (_, _, namespace) = TYPES_NAMESPACE[BUILTIN_TYPES_RANGE]
            .iter()
            .map(builtin_type_entry)
            .find(|(_, builtin_ty, _)| builtin_ty.kind() == kind)
            .unwrap();
        let scope_id = builtin_ns_scope(&compiler, builtin_ty_to_id(kind), namespace).unwrap();
        let has_radix = compiler.scopes[scope_id]
            .scope
            .table
            .interned_to_sym
            .contains_key(&intern::INTERNED_RADIX.into_tagged::<UTF8Tag>());

        if let Some(expected) = expected {
            assert!(has_radix);
            let radix_rc = registered_constant(
                &compiler,
                scope_id,
                intern::INTERNED_RADIX.into_tagged::<UTF8Tag>(),
            );
            assert_eq!(radix_rc.val.type_id, u64_type_id);
            assert!(same_value(
                &compiler.vals[radix_rc.val.const_val_id.unwrap()],
                &Value::ArbitraryInt(ArbitraryIntKind::U64(expected))
            ));
        } else {
            assert!(!has_radix);
        }
    }
}

#[test]
fn representative_char_and_str_constants_are_loaded() {
    let compiler = core_only_compiler();
    let interner = Intern::init();
    let i64_type_id = builtin_ty_to_id(BuiltinTypeKind::I64);
    let char_type_id = builtin_ty_to_id(BuiltinTypeKind::Char);
    let str_type_id = builtin_ty_to_id(BuiltinTypeKind::Str);

    let entry = |kind: BuiltinTypeKind| {
        TYPES_NAMESPACE[BUILTIN_TYPES_RANGE]
            .iter()
            .map(builtin_type_entry)
            .find(|(_, b, _)| b.kind() == kind)
            .unwrap_or_else(|| panic!("{kind:?} entry in dataset"))
    };

    let check_i64 = |scope_id, name_id: InternedId, expected: i64| {
        let rc = registered_constant(&compiler, scope_id, name_id.into_tagged::<UTF8Tag>());
        assert_eq!(rc.val.type_id, i64_type_id);
        assert!(same_value(
            &compiler.vals[rc.val.const_val_id.unwrap()],
            &Value::ArbitraryInt(ArbitraryIntKind::I64(expected))
        ));
    };

    let char_ns = entry(BuiltinTypeKind::Char).2;
    let char_scope =
        builtin_ns_scope(&compiler, builtin_ty_to_id(BuiltinTypeKind::Char), char_ns).unwrap();
    for (name_id, expected) in [
        (intern::INTERNED_NUL, '\0'),
        (
            intern::INTERNED_REPLACEMENT_CHARACTER_UPPER,
            char::REPLACEMENT_CHARACTER,
        ),
    ] {
        let rc = registered_constant(&compiler, char_scope, name_id.into_tagged::<UTF8Tag>());
        assert_eq!(rc.val.type_id, char_type_id);
        assert!(same_value(
            &compiler.vals[rc.val.const_val_id.unwrap()],
            &Value::Char(expected)
        ));
    }
    check_i64(char_scope, intern::INTERNED_UTF16_MAX_CODE_UNITS, 2);

    let str_ns = entry(BuiltinTypeKind::Str).2;
    let str_scope =
        builtin_ns_scope(&compiler, builtin_ty_to_id(BuiltinTypeKind::Str), str_ns).unwrap();
    let newline_name = interner
        .get_interned_id_from_str("NEWLINE")
        .expect("NEWLINE should be a compiler-known identifier");
    let newline = registered_constant(&compiler, str_scope, newline_name);
    assert_eq!(newline.val.type_id, str_type_id);
    let Value::InternedStr(newline_value) = &compiler.vals[newline.val.const_val_id.unwrap()]
    else {
        panic!("str::NEWLINE should store an interned string")
    };
    assert_eq!(interner.extract_utf8_str(*newline_value), "\n");
    check_i64(str_scope, intern::INTERNED_UTF8_MAX_BYTES, 4);
}

/// Protects the public float namespaces' numeric attributes and IEEE 754 binary interchange
/// format layout. In particular, `SIGNIFICAND_BITS` includes the implicit leading bit while
/// `STORED_SIGNIFICAND_BITS` counts only the fraction field physically present in the encoding.
#[test]
fn representative_float_attributes_are_loaded() {
    let compiler = core_only_compiler();
    let interner = Intern::init();
    let i64_type_id = builtin_ty_to_id(BuiltinTypeKind::I64);
    let u64_type_id = builtin_ty_to_id(BuiltinTypeKind::U64);
    let f64_type_id = builtin_ty_to_id(BuiltinTypeKind::F64);

    let f16_type_id = builtin_ty_to_id(BuiltinTypeKind::F16);
    let f16_entry = TYPES_NAMESPACE[BUILTIN_TYPES_RANGE]
        .iter()
        .map(builtin_type_entry)
        .find(|(_, b, _)| b.kind() == BuiltinTypeKind::F16)
        .unwrap();
    let f16_scope = builtin_ns_scope(&compiler, f16_type_id, f16_entry.2).unwrap();

    let check_f16_u64 = |name: &str, expected: u64| {
        let name_id = interner
            .get_interned_id_from_str(name)
            .unwrap_or_else(|| panic!("{name} should be a compiler-known identifier"));
        let rc = registered_constant(&compiler, f16_scope, name_id);
        assert_eq!(rc.val.type_id, u64_type_id);
        assert!(same_value(
            &compiler.vals[rc.val.const_val_id.unwrap()],
            &Value::ArbitraryInt(ArbitraryIntKind::U64(expected))
        ));
    };
    let check_f16_f64 = |name: &str, expected: f64| {
        let name_id = interner
            .get_interned_id_from_str(name)
            .unwrap_or_else(|| panic!("{name} should be a compiler-known identifier"));
        let rc = registered_constant(&compiler, f16_scope, name_id);
        assert_eq!(rc.val.type_id, f64_type_id);
        assert!(same_value(
            &compiler.vals[rc.val.const_val_id.unwrap()],
            &Value::ArbitraryFloat(ArbitraryFloatKind::F64(expected))
        ));
    };

    check_f16_u64("DIGITS", 3);
    check_f16_f64("EPSILON", 0.0009765625);

    let f32_type_id = builtin_ty_to_id(BuiltinTypeKind::F32);
    let f32_entry = TYPES_NAMESPACE[BUILTIN_TYPES_RANGE]
        .iter()
        .map(builtin_type_entry)
        .find(|(_, b, _)| b.kind() == BuiltinTypeKind::F32)
        .unwrap();
    let f32_scope = builtin_ns_scope(&compiler, f32_type_id, f32_entry.2).unwrap();

    let check_f32_u64 = |name: &str, expected: u64| {
        let name_id = interner
            .get_interned_id_from_str(name)
            .unwrap_or_else(|| panic!("{name} should be a compiler-known identifier"));
        let rc = registered_constant(&compiler, f32_scope, name_id);
        assert_eq!(rc.val.type_id, u64_type_id);
        assert!(same_value(
            &compiler.vals[rc.val.const_val_id.unwrap()],
            &Value::ArbitraryInt(ArbitraryIntKind::U64(expected))
        ));
    };
    let check_f32_f64 = |name: &str, expected: f64| {
        let name_id = interner
            .get_interned_id_from_str(name)
            .unwrap_or_else(|| panic!("{name} should be a compiler-known identifier"));
        let rc = registered_constant(&compiler, f32_scope, name_id);
        assert_eq!(rc.val.type_id, f64_type_id);
        assert!(same_value(
            &compiler.vals[rc.val.const_val_id.unwrap()],
            &Value::ArbitraryFloat(ArbitraryFloatKind::F64(expected))
        ));
    };

    check_f32_u64("MANTISSA_DIGITS", std::f32::MANTISSA_DIGITS as u64);
    check_f32_f64("NAN", f32::NAN as f64);

    let f64_entry = TYPES_NAMESPACE[BUILTIN_TYPES_RANGE]
        .iter()
        .map(builtin_type_entry)
        .find(|(_, b, _)| b.kind() == BuiltinTypeKind::F64)
        .unwrap();
    let f64_scope = builtin_ns_scope(&compiler, f64_type_id, f64_entry.2).unwrap();

    let check_f64_f64 = |name: &str, expected: f64| {
        let name_id = interner
            .get_interned_id_from_str(name)
            .unwrap_or_else(|| panic!("{name} should be a compiler-known identifier"));
        let rc = registered_constant(&compiler, f64_scope, name_id);
        assert_eq!(rc.val.type_id, f64_type_id);
        assert!(same_value(
            &compiler.vals[rc.val.const_val_id.unwrap()],
            &Value::ArbitraryFloat(ArbitraryFloatKind::F64(expected))
        ));
    };

    check_f64_f64("INF", f64::INFINITY);
    check_f64_f64("NEG_INF", f64::NEG_INFINITY);
    check_f64_f64("MIN_POSITIVE", f64::MIN_POSITIVE);

    assert_eq!(
        interner.extract_utf8_str(intern::INTERNED_INF.into_tagged::<UTF8Tag>()),
        "INF"
    );

    let ieee_layouts = [
        (BuiltinTypeKind::F16, 5, 11, 10, -24),
        (BuiltinTypeKind::F128, 15, 113, 112, -16494),
    ];

    for (kind, exponent_bits, significand_bits, stored_significand_bits, min_subnormal_exponent) in
        ieee_layouts
    {
        let entry = TYPES_NAMESPACE[BUILTIN_TYPES_RANGE]
            .iter()
            .map(builtin_type_entry)
            .find(|(_, builtin_ty, _)| builtin_ty.kind() == kind)
            .expect(IEEE_FLOAT_EXPECTED);
        let scope_id = builtin_ns_scope(&compiler, builtin_ty_to_id(kind), entry.2)
            .expect("IEEE float type should own a metadata namespace");

        for (name, expected) in [
            ("SIGN_BITS", 1),
            ("EXPONENT_BITS", exponent_bits),
            ("SIGNIFICAND_BITS", significand_bits),
            ("STORED_SIGNIFICAND_BITS", stored_significand_bits),
            ("MIN_SUBNORMAL_EXPONENT", min_subnormal_exponent),
        ] {
            let name_id = interner
                .get_interned_id_from_str(name)
                .unwrap_or_else(|| panic!("{name} should be a compiler-known identifier"));
            let registered = registered_constant(&compiler, scope_id, name_id);

            assert_eq!(
                registered.val.type_id, i64_type_id,
                "{kind:?}::{name} should be typed as i64"
            );
            assert!(
                same_value(
                    &compiler.vals[registered.val.const_val_id.unwrap()],
                    &Value::ArbitraryInt(ArbitraryIntKind::I64(expected)),
                ),
                "{kind:?}::{name} has the wrong IEEE 754 value"
            );
        }
    }
}
