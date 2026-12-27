//! Scope traversal functions
pub mod scopes_concepts;
pub mod scopes_helpers;

use algoc::strings;
use chrn_utils::{
    id_types::{InternedIdUTF8, MemberId, ModuleId, ScopeId, SourceRegionId, SymbolId, TypeId},
    intern::{self, Intern},
};

use crate::{
    chrn_compiler::ChrnCompiler,
    lookup::scopes::scopes_concepts::{
        AssociatedScopeKind, SCOPE_FRONT_ONLY, SCOPE_NEST_ONLY, ScopeInfo, ScopeLookupPattern,
        ScopeLookupPreferenceFlags, ScopeType, SymbolLookupOutput,
    },
    module::module_concepts::ModuleKind,
    semantic::hir::{
        hir_concepts::Type,
        hir_symbols::{MemberSymbolKind, Symbol, SymbolKind, VariableState},
    },
};

/// Locally searches for the given name id. Locally searching in this context means solely
/// searching the scope given for the identifier due to parent relationships not existing.
pub fn find_sym_id_local(
    compiler: &ChrnCompiler,
    scope_id: ScopeId,
    target_name_id: InternedIdUTF8,
) -> Option<SymbolId> {
    // There are no parent hierarchiable (Is this a word?) language semantics yet other than single
    // local scopes so this is just a single scope search.
    let local_scope = &compiler.scopes[scope_id].scope;

    for (current_name_id, current_sym_id) in &local_scope.table.interned_to_sym {
        if *current_name_id == target_name_id {
            return Some(*current_sym_id);
        }
    }

    None
}

//NOTE: Exists for separation reasons due to the compiler becoming bloated in many forms
/// Get's `TypeId` associated with the `InternedIdUTF8` given if possible
pub fn find_ty_id(
    compiler: &ChrnCompiler,
    owner_id: ModuleId,
    target_name_id: InternedIdUTF8,
    scope_type: ScopeType,
    lookup_pat: ScopeLookupPattern,
) -> Option<TypeId> {
    todo!("Ident map searching");
    let current_mod = &compiler.mods[owner_id];
    let accessible_scopes = compute_accessible_scopes(
        lookup_pat,
        scope_type.accessible_scopes(),
        &current_mod.kind,
    );
    // Loops over all allowed scopes and checks their individual namespaces

    for allowed_scope_type in accessible_scopes.iter().copied() {
        // In this scenario the scope may or may not exist since this could be used from
        // another module
        if let Some(scope_info) =
            find_scope_in_mod(compiler, allowed_scope_type, current_mod.self_id)
        {
            //NOTE: Make sure I work
            if let Some(current_sym_id) = scope_info
                .scope
                .table
                .interned_to_sym
                .get(&target_name_id)
                .copied()
            {
                match &compiler.syms[current_sym_id].kind {
                    SymbolKind::Type(ty_id) => return Some(*ty_id),
                    SymbolKind::Variable(var_id) => {
                        let ty_id = match compiler.vars[*var_id].state {
                            VariableState::ReservedTypeSlot(ty_id) => ty_id,
                            VariableState::ValueInfo(val_info_id) => {
                                compiler.val_infos[val_info_id].ty_id
                            }
                        };

                        return Some(ty_id);
                    }
                    SymbolKind::ExternType(_) | SymbolKind::Namespace => {
                        return None;
                    }
                }
            }
        }
    }

    None
}

/// Searches the given module for the given `ScopeType` by iterating through it's scopes
/// and returns `Some` if it's found, `None` otherwise.
pub fn find_scope_in_mod(
    compiler: &ChrnCompiler,
    target: ScopeType,
    owner_id: ModuleId,
) -> Option<&ScopeInfo> {
    let mod_owner = &compiler.mods[owner_id];
    for scope_id in &mod_owner.scopes {
        let scope_info = &compiler.scopes[*scope_id];
        if scope_info.scope.scope_type == target {
            return Some(scope_info);
        }
    }

    None
}

//TEST:
/// Targets only intrinsic scopes when searching.
pub fn find_sym_id_intrinsic(
    compiler: &ChrnCompiler,
    associated_scope: AssociatedScopeKind,
    target_name_id: InternedIdUTF8,
    scope_type: ScopeType,
) -> Option<SymbolLookupOutput> {
    // Is this ok?
    let lookup_pat = ScopeLookupPattern::NamespaceOnly;

    match associated_scope {
        AssociatedScopeKind::Module(mod_id) => {
            let current_mod = &compiler.mods[mod_id];
            let accessible_scopes = compute_accessible_scopes(
                lookup_pat,
                scope_type.accessible_scopes(),
                &current_mod.kind,
            );

            for allowed_scope_type in accessible_scopes {
                if let Some(scope_info) = find_scope_in_mod(compiler, *allowed_scope_type, mod_id) {
                    //TODO: Make sure this works as intended
                    if let Some(intrinsic_scope_id) = scope_info.scope.intrinsic_scope {
                        let intrinsic_scope = &compiler.scopes[intrinsic_scope_id].scope;

                        if scope_type == *allowed_scope_type {
                            if let Some(sym_id) = intrinsic_scope
                                .table
                                .interned_to_sym
                                .get(&target_name_id)
                                .copied()
                            {
                                return Some(SymbolLookupOutput::new(
                                    sym_id,
                                    scope_info.scope.self_id,
                                ));
                            }
                        }
                    }
                }
            }

            // If no preferences are matched, returns said default, returning `None` if no default
            // was found
            return None;
        }
        AssociatedScopeKind::Scope(scope_id) => {
            let scope = &compiler.scopes[scope_id].scope;
            if let Some(intrinsic_scope_id) = scope.intrinsic_scope {
                let intrinsic_scope = &compiler.scopes[intrinsic_scope_id].scope;

                if let Some(sym_id) = intrinsic_scope.table.interned_to_sym.get(&target_name_id) {
                    return Some(SymbolLookupOutput::new(*sym_id, intrinsic_scope_id));
                }
            }
        }
    }

    None
}

/// Given the context, attempts to find a `SymbolId`
pub fn find_sym_id(
    compiler: &ChrnCompiler,
    associated_scope: AssociatedScopeKind,
    target_name_id: InternedIdUTF8,
    scope_type: ScopeType,
    lookup_pat: ScopeLookupPattern,
    lookup_pref: ScopeLookupPreferenceFlags,
) -> Option<SymbolLookupOutput> {
    match associated_scope {
        AssociatedScopeKind::Module(mod_id) => {
            let current_mod = &compiler.mods[mod_id];

            let accessible_scopes = compute_accessible_scopes(
                lookup_pat,
                scope_type.accessible_scopes(),
                &current_mod.kind,
            );

            // If a preferred is given, the most recent same ident symbol found that is not
            // preferred is stored so that it can be returned if the preferred symbol was never
            // found.
            let mut default_return: Option<SymbolLookupOutput> = None;

            for allowed_scope_type in accessible_scopes {
                if let Some(scope_info) = find_scope_in_mod(compiler, *allowed_scope_type, mod_id) {
                    // Required to ensure correct permissions are exercised
                    let current_scope_mod = &compiler.mods[scope_info.mod_owner];

                    let can_search = match current_scope_mod.kind {
                        ModuleKind::User(_) => true,
                        // If this were extended beyond core it would just be a movement of where the
                        // metadata is stored. This is fine for now and likely permanent.
                        //
                        // This is to prevent other modules from implicitly doing "core::" which
                        // would pollute namespaces with core's namespaces.
                        // Only `core` can search `core`.
                        ModuleKind::Core => current_mod.kind.is_core(),
                    };

                    // FIX:
                    // The `Sub` usage in `sub` module is picked up fine.
                    // The `sub::Sub` usage does NOT pick up the module's `sub`.
                    // In module `sub` not even it's own module symbol `sub` wins over `sub` fn
                    // This is a larger issue, are symbols being overwritten? Shouldnt be happening
                    // if the global ns is used, is it not?
                    // dbg!(&compiler.syms[SymbolId::new(165)]);
                    // panic!();
                    // if target_name_id == intern::INTERNED_SUB {
                    //     dbg!(&scope_info.scope.table.interned_to_sym, can_search);
                    //     dbg!(scope_info.scope.scope_type);
                    //     dbg!(can_search, lookup_pref);
                    // }
                    // dbg!(&compiler.syms[SymbolId::new(262)]);
                    if can_search
                        && let Some(sym_id) = scope_info
                            .scope
                            .table
                            .interned_to_sym
                            .get(&target_name_id)
                            .copied()
                    {
                        // Storing what would be the default return if preferences aren't matched
                        default_return =
                            Some(SymbolLookupOutput::new(sym_id, scope_info.scope.self_id));

                        // Only looping again if not matched
                        let flat = compiler.syms[sym_id].kind.to_flat();
                        if !lookup_pref.is_preferred(flat) {
                            continue;
                        };

                        // Preferred symbol found
                        return default_return;
                    }

                    if let Some(intrinsic_scope_id) = scope_info.scope.intrinsic_scope {
                        let intrinsic_scope = &compiler.scopes[intrinsic_scope_id].scope;

                        // If in override, but searching complex, it will not try to look at the
                        // intrinsic scope unless it's looking at it's own scope
                        //
                        // Further meaning: Any scope can be given an intrinsic scope. But, it is
                        // only semantically viable to look inside of that intrinsic scope if the
                        // current scope is related. So, if our current scope is complex and we see
                        // an intrinsic scope for override, this disallows that search because
                        // complex should not allow override intrinsic symbols to be used inside complex.
                        if scope_type == *allowed_scope_type {
                            if let Some(sym_id) = intrinsic_scope
                                .table
                                .interned_to_sym
                                .get(&target_name_id)
                                .copied()
                            {
                                default_return =
                                    Some(SymbolLookupOutput::new(sym_id, scope_info.scope.self_id));

                                let flat = compiler.syms[sym_id].kind.to_flat();
                                if !lookup_pref.is_preferred(flat) {
                                    continue;
                                }

                                return default_return;
                            }
                        }
                    }

                    // Global namespace access
                    if current_scope_mod.flag_meta.has_implicit_idents()
                        && lookup_pat == ScopeLookupPattern::NoRestrictions
                    {
                        if let Some(sym_id) = compiler
                            .intrinsic_registry
                            .glob_implicit_idents
                            .get(&target_name_id)
                            .copied()
                        {
                            default_return =
                                Some(SymbolLookupOutput::new(sym_id, scope_info.scope.self_id));

                            // Why is `sub` funciton making it here before module `sub` if `core` is
                            // last in encoded scopes?
                            let flat = compiler.syms[sym_id].kind.to_flat();
                            if !lookup_pref.is_preferred(flat) {
                                continue;
                            }

                            return default_return;
                        }
                    }
                }
            }

            // If no preferences are matched, returns said default, returning `None` if no default
            // was found
            return default_return;
        }
        AssociatedScopeKind::Scope(scope_id) => {
            let scope = &compiler.scopes[scope_id].scope;
            if let Some(sym_id) = scope.table.interned_to_sym.get(&target_name_id) {
                return Some(SymbolLookupOutput::new(*sym_id, scope_id));
            }

            if let Some(intrinsic_scope_id) = scope.intrinsic_scope {
                let intrinsic_scope = &compiler.scopes[intrinsic_scope_id].scope;

                if let Some(sym_id) = intrinsic_scope.table.interned_to_sym.get(&target_name_id) {
                    return Some(SymbolLookupOutput::new(*sym_id, intrinsic_scope_id));
                }
            }
        }
    }
    None
}

/// Returns `Vec<ScopeType>` of all scope types inside the current module
pub fn collect_mod_scope_types(compiler: &ChrnCompiler, owner_id: ModuleId) -> Vec<ScopeType> {
    // There are O(ScopeType) different scopes allowed in a module so having this be iterative
    // costs nothing
    let module = &compiler.mods[owner_id];
    module
        .scopes
        .iter()
        .map(|s_id| compiler.scopes[*s_id].scope.scope_type)
        .collect()
}

/// Finds all symbols under the given interned identifier and returns similar symbol ids to the
/// given target
pub fn find_symbols_named<'a>(
    compiler: &'a ChrnCompiler,
    target_name_id: InternedIdUTF8,
    exact_match: bool,
    associated_scope: Option<AssociatedScopeKind>,
    interner: &Intern,
) -> Vec<SymbolId> {
    let mut found_syms: Vec<SymbolId> = Vec::new();
    let target_str = interner.extract_utf8_str(target_name_id);

    for sym in compiler.syms.iter() {
        if exact_match {
            if sym.name_id == target_name_id {
                found_syms.push(sym.self_id);
            }
        } else {
            let sym_str = interner.extract_utf8_str(sym.name_id);

            if strings::is_similar(sym_str, target_str) {
                found_syms.push(sym.self_id);
            }
        }
    }

    found_syms
}

/// Finds all symbols under the given string identifier and returns their symbols as references
pub fn find_symbols_named_ref<'a>(
    compiler: &'a ChrnCompiler,
    target_name_id: InternedIdUTF8,
) -> (Vec<&'a Symbol>, Vec<&'a MemberSymbolKind>) {
    let mut found_syms: Vec<&Symbol> = Vec::new();
    let mut found_members: Vec<&MemberSymbolKind> = Vec::new();

    for sym in &compiler.syms.items {
        if sym.name_id == target_name_id {
            found_syms.push(&sym);
        }

        match sym.kind {
            SymbolKind::Type(ty_id) => {
                let new_members = collect_inner_symbols(compiler, ty_id, target_name_id);
                found_members.append(
                    &mut new_members
                        .iter()
                        .map(|m_id| &compiler.sym_membs[*m_id])
                        .collect(),
                );
            }
            // To avoid allocating Vec if there is no possible inner
            _ => (),
        }
    }

    (found_syms, found_members)
}

// To avoid O(symbols) search by allowing module specific lookups
/// Finds all symbols under the given string identifier within the specific module given
pub fn find_symbols_named_from_module<'a>(
    compiler: &'a ChrnCompiler,
    interner: &Intern,
    target_mod_id: ModuleId,
    ident: &str,
) -> (Vec<SymbolId>, Vec<&'a MemberSymbolKind>) {
    let target_name_id = match interner.get_interned_id_from_str(ident) {
        Some(id) => id,
        None => return (Vec::new(), Vec::new()),
    };

    let module = &compiler.mods[target_mod_id];

    let mut found_symbols = Vec::new();
    for scope_id in &module.scopes {
        let scope = &compiler.scopes[*scope_id].scope;
        for (interned_id, sym_id) in &scope.table.interned_to_sym {
            if *interned_id == target_name_id {
                found_symbols.push(*sym_id);
            }
        }
    }

    todo!()
}

/// Finds all symbols under the given string identifier within the specific module given
pub fn find_symbols_named_from_module_ref<'a>(
    compiler: &'a ChrnCompiler,
    interner: &Intern,
    target_mod_id: ModuleId,
    ident: &str,
) -> (Vec<&'a Symbol>, Vec<&'a MemberSymbolKind>) {
    let target_name_id = match interner.get_interned_id_from_str(ident) {
        Some(id) => id,
        None => return (Vec::new(), Vec::new()),
    };

    let mut found_syms: Vec<&Symbol> = Vec::new();
    let mut found_members: Vec<&MemberSymbolKind> = Vec::new();

    let module = &compiler.mods[target_mod_id];

    for scope_id in &module.scopes {
        let scope = &compiler.scopes[*scope_id].scope;
        for sym_id in scope.table.interned_to_sym.values() {
            let sym = &compiler.syms[*sym_id];

            if sym.name_id == target_name_id {
                found_syms.push(&sym);
            }

            match sym.kind {
                SymbolKind::Type(ty_id) => {
                    let new_members = collect_inner_symbols(compiler, ty_id, target_name_id);
                    found_members.append(
                        &mut new_members
                            .iter()
                            .map(|m_id| &compiler.sym_membs[*m_id])
                            .collect(),
                    );
                }
                // To avoid allocating Vec if there is no possible inner
                _ => (),
            }
        }
    }

    (found_syms, found_members)
}

fn collect_inner_symbols<'a>(
    compiler: &'a ChrnCompiler,
    ty_id: TypeId,
    target_name_id: InternedIdUTF8,
) -> Vec<MemberId> {
    // Um, 20 mb?
    let mut found: Vec<MemberId> = Vec::new();

    match &compiler.types[ty_id].ty {
        Type::Struct(struct_def) => {
            for memb_id in &struct_def.fields {
                let field = compiler.get_field(*memb_id);
                if field.name_id == target_name_id {
                    found.push(field.self_id.inner());
                }
            }
        }
        Type::Enum(enum_def) => {
            for memb_id in &enum_def.variants {
                let variant = compiler.get_variant(*memb_id);
                if variant.name_id == target_name_id {
                    found.push(variant.self_id.inner());
                }
            }
        }
        Type::Alias(alias_def) => {
            // Not sure what to do with params yet
            // for thing in &alias_def.params {}
        }
        Type::Deferred(inner_ty_id) => found.append(&mut collect_inner_symbols(
            compiler,
            *inner_ty_id,
            target_name_id,
        )),
        // Function isn't possible as an inner
        Type::Func(_)
        | Type::TypeDef(_)
        | Type::Boundaries(_)
        | Type::BuiltinTypeInfo(_)
        | Type::Unknown => (),
    }

    found
}

/// Returns accessible scopes, given the lookup pattern and region id.
fn compute_accessible_scopes<'a>(
    lookup_pat: ScopeLookupPattern,
    accessible_scopes: &'a [ScopeType],
    mod_kind: &ModuleKind,
) -> &'a [ScopeType] {
    match lookup_pat {
        //WARN: Core is always the last scope so this is kept so an owned vec isn't created
        //May change
        ScopeLookupPattern::NamespaceOnly if !mod_kind.is_core() => {
            &accessible_scopes[..accessible_scopes.len() - 1]
        }
        // If it's core then it'll only have access to core anyways so this is fine
        ScopeLookupPattern::NoRestrictions
        // | ScopeLookupPattern::InNamespaceNoRestrictions
        | ScopeLookupPattern::NamespaceOnly => accessible_scopes,
        ScopeLookupPattern::OnlyFront => &SCOPE_FRONT_ONLY,
        ScopeLookupPattern::OnlyNest => &SCOPE_NEST_ONLY,
    }
}
