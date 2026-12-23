use std::collections::HashMap;

use chrn_utils::id_types::{FreeExprId, InternedId, ValueId};
pub mod compiler_consts;

pub(crate) mod helpers;
pub mod reporter;
pub mod script_compiler_store;
pub mod script_compiler_summary;
#[cfg(test)]
mod tests;

use chrn_utils::intern::UTF8Tag;
use chrn_utils::{
    PROVEN_INVARIANT,
    arena::Arena,
    budget::mem_cost::MemoryCost,
    id_types::{
        ConfigRootId, DirectiveId, ExprId, ImplId, ImplMemberId, InternedIdUTF8, MemberId,
        ModuleId, ScopeId, SymbolId, TypeId, ValueInfoId, VariableId, id_tags::TaggedId,
    },
    intern,
    source_utils::source_span::SourceSpan,
};

use crate::id_tag_decls::{DirectiveUnparameterizedTag, FuncInstanceTag};
use crate::module::module_concepts::{ModuleFlagMetadata, ModuleKind};
use crate::script_compiler::helpers::instantiation_symbols::{
    InstantiationNamespace, InstantiationSymbolOrigin, InstantiationType,
};
use crate::semantic::canonical_repre::IdentOption;
use crate::semantic::hir::hir_exprs::FreeExprHir;
use crate::semantic::hir::hir_impls::{FuncInstance, FuncInstanceKey};
use crate::semantic::values::Value;
use crate::{
    id_tag_decls::{
        AliasTag, ConfigMemberTag, ConfigRootTag, DirectiveParameterizedTag, DirectiveTag, EnumTag,
        FieldTag, FuncDefTag, MultiTypeAssignmentTag, OptionAssignmentMemberTag,
        OptionAssignmentRootTag, StructTag, TypeDefTag, VarTag, VariantTag,
    },
    lookup::scopes::{
        self,
        scopes_concepts::{
            AssociatedScopeKind, BuiltinIdRepository, IntrinsicRegistry, Scope, ScopeInfo,
            ScopeType,
        },
    },
    module::module_concepts::{Bind, Import, ImportKind, Module, ModuleState},
    resolvers::resolver_state::CompilerStage,
    script_compiler::helpers::{
        compiler_helpers,
        core_helpers::core_helpers_dataset as core_helpers,
        extern_helpers::{self},
        instantiation_symbols::{
            InstantiationFuncDefKind, InstantiationSymbolBase, InstantiationSymbolKind,
            InstantiationTypeKind, InstantiationVar,
        },
    },
    semantic::{
        hir::{
            hir_concepts::{BuiltinTypeInfo, Table, Type, TypeInfo},
            hir_directives::{
                Directive, DirectiveParameterizedHir, DirectivePreprocess, DirectiveUnparameterized,
            },
            hir_exprs::{ExprHir, ResolvedExpr, ResolvedExprMetadata},
            hir_impls::{
                ConfigMember, ConfigRoot, ImplHir, ImplHirKind, ImplMemberKind,
                MultiTypeAssignment, OptionAssignmentMember, OptionAssignmentRoot,
            },
            hir_symbols::{
                AliasDef, EnumDef, FieldRepre, FuncDef, MemberSymbolKind, StructDef, Symbol,
                SymbolKind, SymbolOrigin, TypeDef, VarDef, VariableMetadata, VariableState,
                VariantRepre,
            },
        },
        values::ValueInfo,
    },
    walk_type_id_deferred,
};

const SYMBOL_IN_ARENA_EXPECTED: &str = "Symbol ID should exist in the arena";

// TODO: Rename me
/// Script compiler that holds all essential data for incremental updates through resolution
pub struct ScriptCompiler {
    /// All modules found during compilation
    pub mods: Arena<Module, ModuleId>,
    /// Contains every module's stored types
    pub types: Arena<TypeInfo, TypeId>,
    /// Held `ValueInfo`s
    pub val_infos: Arena<ValueInfo, ValueInfoId>,
    /// Held const values
    pub vals: Arena<Value, ValueId>,
    /// Held `Exprs`s
    pub exprs: Arena<ResolvedExpr, ExprId>,
    /// Held `FreeExprHir`s
    pub free_exprs: Arena<FreeExprHir, FreeExprId>,
    /// Held `Symbol`s
    pub syms: Arena<Symbol, SymbolId>,
    /// Cached keys
    pub func_instance_key_to_func_instance: HashMap<FuncInstanceKey, FuncInstance>,
    /// Held `ImplHir`s
    pub impls: Arena<ImplHir, ImplId>,
    /// All symbols considered a "member" of another. This is here to serve the same purpose of a
    /// collection that would be considered fields, but more general since the language is small
    /// scale and would likely not benefit much from such a wide variety of collections.
    pub sym_membs: Arena<MemberSymbolKind, MemberId>,
    /// `ImplMemberKind` arena
    pub impl_membs: Arena<ImplMemberKind, ImplMemberId>,
    /// `VarDef` arena
    pub vars: Arena<VarDef, VariableId>,
    /// `ConfigRoot` arena
    pub cfgs: Arena<ConfigRoot, ConfigRootId>,
    /// `Directive` arena
    pub directives: Arena<Directive, DirectiveId>,
    /// `ScopeInfo` arena
    pub scopes: Arena<ScopeInfo, ScopeId>,
    /// Intrinsic compiler metadata
    pub intrinsic_registry: IntrinsicRegistry,
    /// Current stage the compiler is in
    pub comp_stage: CompilerStage,
}

// NOTE: May turn this into an innate option type inside of HIR
// Ok now this really needs to be an option
// pub const VALUE_UNKNOWN: usize = 0;

impl ScriptCompiler {
    //FIX: Arbitrary ordering of pushes tied to the actual order of the enums. Should not be tied
    //to anything, similar to the interner's constants.
    /// Loads core library and builds script specific compiler with parameters given
    pub fn init(mods: Arena<Module, ModuleId>) -> ScriptCompiler {
        // WARN: This is a little dangerous because it is a contract saying, this MUST load core as
        // the next scope. As long as load_core is called first, this remains truthful.
        let core_mod_id = mods.make_id();
        let intrinsic_registry = IntrinsicRegistry::new(core_mod_id, None, None, HashMap::new());

        // For capacity. An alias replaces the import's name rather than adding a second
        // identifier, so each import is worth exactly one symbol.
        let mut import_len = 0;
        for imports in mods.iter().map(|m| &m.imports) {
            import_len += imports.len();
        }

        // `load_core` adds the implicit core module and one core import to every module, including
        // the implicit core module itself.
        let mod_count = mods.len() + 1;
        let import_count = import_len + mod_count;
        // - 1 because core doesn't give itself core, but is semantically counted in the `mod_count`
        // + 1
        let mod_addition = (mod_count - 1) + import_count;
        // Built-ins with an intrinsic namespace, such as `i8::MAX`, each own a scope and push
        // symbols of their own while core loads.
        let ns_counts = core_helpers::core_instantiation_reservations();
        let scope_capacity = mod_count + 1 + ns_counts.scopes;

        let mut compiler = ScriptCompiler {
            mods,
            // + 1 for `Type::Unknown`, which has no declaration.
            types: Arena::with_capacity(
                core_helpers::TYPES_NAMESPACE.len()
                    + 1
                    + core_helpers::FUNCS_NAMESPACE.len()
                    + core_helpers::MATH_NAMESPACE.len(),
            ),
            val_infos: Arena::with_capacity(ns_counts.variables),
            vals: Arena::with_capacity(ns_counts.variables),
            exprs: Arena::with_capacity(ns_counts.variables),
            syms: Arena::with_capacity(
                core_helpers::TYPES_NAMESPACE.len()
                    + core_helpers::FUNCS_NAMESPACE.len()
                    + core_helpers::MATH_NAMESPACE.len()
                    + mod_addition
                    + ns_counts.symbols,
            ),
            sym_membs: Arena::new(),
            impls: Arena::new(),
            impl_membs: Arena::new(),
            free_exprs: Arena::new(),
            func_instance_key_to_func_instance: HashMap::new(),
            vars: Arena::with_capacity(ns_counts.variables),
            cfgs: Arena::new(),
            scopes: Arena::with_capacity(scope_capacity),
            directives: Arena::with_capacity(
                compiler_helpers::UNPARAMETERIZED_DIRECTIVES_DATASET.len(),
            ),
            intrinsic_registry,
            comp_stage: CompilerStage::Namespace,
        };
        // Should this lazy load the section intrinsics though?
        let builtin_repo = compiler.load_core();
        compiler.intrinsic_registry.builtin_repo = Some(builtin_repo);
        compiler.load_directives();
        compiler.generate_module_symbols();

        compiler
    }

    //TODO: Consider adding import metadata similar to `ModuleFlagMetadata`
    /// Creates the symbols needed for modules to be able to access to access their imports
    ///
    /// This is done by going through each module and injecting the module symbols found during the
    /// initial module dependency graph stage.
    fn generate_module_symbols(&mut self) {
        // Loops through all modules, registering themselves as a symbol to themselves, iterating
        // through their imports to then inject those symbols as modules that can be looked up

        // So, if we have main AND other
        // It registers "main" as a module symbol so usage such as "main::MainType" can be used
        // It then registers a symbol for "other" so that the same "other::OtherType" semantics can
        // be done
        // If there is an alias, that is also ensured to be pushed as a symbol connected to the
        // module "other"
        for i in 0..self.mods.len() {
            let current_mod_id = ModuleId::new(i as u32);
            let module = &self.mods[current_mod_id];

            // Avoiding borrow issues by storing the ids
            let current_mod_name_id = module.name_id;
            let current_mod_id = module.self_id;

            // Pushing the module symbol inside of itself. So if we're indexing module `main`, we
            // would be pushing `main` inside of itself, once, as a known symbol.
            let sym_id = self.syms.make_id();
            let sym = Symbol::new(
                current_mod_name_id,
                sym_id,
                None,
                SymbolOrigin::Module(current_mod_id),
                true,
                Some(AssociatedScopeKind::Module(current_mod_id)),
                ScopeType::Compiler,
                SymbolKind::Namespace,
            );

            let scope_id = self.push_scope(ScopeType::Compiler, current_mod_id);
            let scope = &mut self.get_scope_mut(scope_id).scope;
            scope
                .table
                .interned_to_sym
                .insert(current_mod_name_id, sym_id);
            self.syms.push(sym);

            // Re-borrowing for iteration
            let module = &self.mods[current_mod_id];

            // Clone..
            for import in module.imports.clone() {
                let mod_id = match import.kind {
                    ImportKind::Source(_, m_id) => m_id,
                    ImportKind::ErrorSource(_) => continue,
                    // Should not stay as unresolved source, should be converted to err or a
                    // resolved source
                    ImportKind::UnresolvedSource(_) => unreachable!(),
                    // Core DOES exist at this point, but is already given so this needs to be skipped.
                    // Or is that not the case?
                    // We'll see
                    ImportKind::Core(m_id) => m_id,
                };

                // An alias renames the import, so exactly one identifier is set per import.
                let import_ident_id = import
                    .sp_alias_id
                    .map(|i| i.inner)
                    .unwrap_or(import.name_id);

                let import_sym_id = self.syms.make_id();
                // Pushing any imports found within the given module
                let sym = Symbol::new(
                    import_ident_id,
                    import_sym_id,
                    None,
                    SymbolOrigin::Module(current_mod_id),
                    true,
                    Some(AssociatedScopeKind::Module(mod_id)),
                    ScopeType::Compiler,
                    SymbolKind::Namespace,
                );

                // Module symbols go into the neutral scope because, uh
                // Um
                let scope_id = self.push_scope(ScopeType::Compiler, current_mod_id);

                let table = &mut self.get_scope_mut(scope_id).scope.table;
                //WARN: This may not be the best layer to deal with this issue, but this is intended
                //to filter out conflicting identifiers by default.
                if !table.interned_to_sym.contains_key(&import_ident_id) {
                    table.interned_to_sym.insert(import_ident_id, import_sym_id);
                    self.syms.push(sym);
                }
            }
        }
    }

    pub(super) fn get_typedef(&self, sym_id: TaggedId<SymbolId, TypeDefTag>) -> &TypeDef {
        match &self.syms[sym_id.inner()] {
            sym_info => match &sym_info.kind {
                SymbolKind::Type(type_id) => match &self.types[*type_id].ty {
                    Type::TypeDef(type_def) => type_def,
                    _ => unreachable!(),
                },
                _ => unreachable!(),
            },
        }
    }

    pub(super) fn get_typedef_mut(
        &mut self,
        sym_id: TaggedId<SymbolId, TypeDefTag>,
    ) -> &mut TypeDef {
        match &self.syms[sym_id.inner()] {
            sym_info => match &sym_info.kind {
                SymbolKind::Type(type_id) => match &mut self.types[*type_id].ty {
                    Type::TypeDef(type_def) => type_def,
                    _ => unreachable!(),
                },
                _ => unreachable!(),
            },
        }
    }

    /// Extracts the struct represented by `sym_id`.
    ///
    /// Panics when the symbol is not a struct type.
    pub fn get_struct(&self, sym_id: TaggedId<SymbolId, StructTag>) -> &StructDef {
        match &self.syms[sym_id.inner()] {
            sym_info => match &sym_info.kind {
                SymbolKind::Type(type_id) => match &self.types[*type_id].ty {
                    Type::Struct(struct_def) => struct_def,
                    _ => unreachable!(),
                },
                _ => unreachable!(),
            },
        }
    }

    pub(super) fn get_struct_mut(
        &mut self,
        sym_id: TaggedId<SymbolId, StructTag>,
    ) -> &mut StructDef {
        match self
            .syms
            .get_mut(sym_id.inner())
            .expect(SYMBOL_IN_ARENA_EXPECTED)
        {
            sym_info => match &mut sym_info.kind {
                SymbolKind::Type(type_id) => match &mut self.types[*type_id].ty {
                    Type::Struct(struct_def) => struct_def,
                    _ => unreachable!(),
                },
                _ => unreachable!(),
            },
        }
    }

    pub(super) fn get_func(&self, sym_id: TaggedId<SymbolId, FuncDefTag>) -> &FuncDef {
        match &self.syms[sym_id.inner()] {
            sym_info => match &sym_info.kind {
                SymbolKind::Type(type_id) => match &self.types[*type_id].ty {
                    Type::Func(func_def) => func_def,
                    _ => unreachable!(),
                },
                _ => unreachable!(),
            },
        }
    }

    pub(super) fn get_func_mut(&mut self, sym_id: TaggedId<SymbolId, FuncDefTag>) -> &mut FuncDef {
        match self
            .syms
            .get_mut(sym_id.inner())
            .expect(SYMBOL_IN_ARENA_EXPECTED)
        {
            sym_info => match &mut sym_info.kind {
                SymbolKind::Type(type_id) => match &mut self.types[*type_id].ty {
                    Type::Func(func_def) => func_def,
                    _ => unreachable!(),
                },
                _ => unreachable!(),
            },
        }
    }

    /// Extracts the enum represented by `sym_id`.
    ///
    /// Panics when the symbol is not an enum type.
    pub fn get_enum(&self, sym_id: TaggedId<SymbolId, EnumTag>) -> &EnumDef {
        match &self.syms[sym_id.inner()] {
            sym_info => match &sym_info.kind {
                SymbolKind::Type(type_id) => match &self.types[*type_id].ty {
                    Type::Enum(enum_def) => enum_def,
                    _ => unreachable!(),
                },
                _ => unreachable!(),
            },
        }
    }

    pub(super) fn get_enum_mut(&mut self, sym_id: TaggedId<SymbolId, EnumTag>) -> &mut EnumDef {
        match self
            .syms
            .get_mut(sym_id.inner())
            .expect(SYMBOL_IN_ARENA_EXPECTED)
        {
            sym_info => match &mut sym_info.kind {
                SymbolKind::Type(type_id) => match &mut self.types[*type_id].ty {
                    Type::Enum(enum_def) => enum_def,
                    _ => unreachable!(),
                },
                _ => unreachable!(),
            },
        }
    }

    pub(super) fn get_alias(&self, sym_id: TaggedId<SymbolId, AliasTag>) -> &AliasDef {
        match &self.syms[sym_id.inner()] {
            sym_info => match &sym_info.kind {
                SymbolKind::Type(type_id) => match &self.types[*type_id].ty {
                    Type::Alias(alias_def) => alias_def,
                    _ => unreachable!(),
                },
                _ => unreachable!(),
            },
        }
    }

    pub(super) fn get_alias_mut(&mut self, sym_id: TaggedId<SymbolId, AliasTag>) -> &mut AliasDef {
        match self
            .syms
            .get_mut(sym_id.inner())
            .expect(SYMBOL_IN_ARENA_EXPECTED)
        {
            sym_info => match &mut sym_info.kind {
                SymbolKind::Type(type_id) => match &mut self.types[*type_id].ty {
                    Type::Alias(alias_def) => alias_def,
                    _ => unreachable!(),
                },
                _ => unreachable!(),
            },
        }
    }

    /// Assumes the symbol given is a variable, meaning a symbol with a value inside of it
    pub(super) fn get_var(&self, sym_id: TaggedId<SymbolId, VarTag>) -> &VarDef {
        match &self.syms[sym_id.inner()] {
            sym_info => match &sym_info.kind {
                SymbolKind::Variable(var_id) => &self.vars[*var_id],
                _ => unreachable!(),
            },
        }
    }

    /// Assumes the symbol given is a variable, meaning a symbol with a value inside of it
    pub(super) fn get_var_mut(&mut self, sym_id: TaggedId<SymbolId, VarTag>) -> &mut VarDef {
        match &self.syms[sym_id.inner()] {
            sym_info => match &sym_info.kind {
                SymbolKind::Variable(var_id) => &mut self.vars[*var_id],
                _ => unreachable!(),
            },
        }
    }

    /// Extracts the config root represented by `impl_id`.
    pub fn get_cfg_root(&self, impl_id: TaggedId<ImplId, ConfigRootTag>) -> &ConfigRoot {
        match &self.impls[impl_id.inner()].kind {
            ImplHirKind::Config(cfg_id) => &self.cfgs[*cfg_id],
            _ => unreachable!(),
        }
    }

    pub(super) fn get_cfg_root_mut(
        &mut self,
        impl_id: TaggedId<ImplId, ConfigRootTag>,
    ) -> &mut ConfigRoot {
        match &self.impls[impl_id.inner()] {
            impl_hir => match &impl_hir.kind {
                ImplHirKind::Config(cfg_id) => &mut self.cfgs[*cfg_id],
                _ => unreachable!(),
            },
        }
    }

    pub fn get_func_instance(&self, impl_id: TaggedId<ImplId, FuncInstanceTag>) -> &FuncInstance {
        match &self.impls[impl_id.inner()].kind {
            ImplHirKind::FuncInstance(func) => func,
            _ => unreachable!(),
        }
    }

    pub fn get_func_instance_mut(
        &mut self,
        impl_id: TaggedId<ImplId, FuncInstanceTag>,
    ) -> &mut FuncInstance {
        match &mut self.impls[impl_id.inner()].kind {
            ImplHirKind::FuncInstance(func) => func,
            _ => unreachable!(),
        }
    }

    pub(super) fn get_directive(&self, impl_id: TaggedId<ImplId, DirectiveTag>) -> &Directive {
        match &self.impls[impl_id.inner()] {
            sym_info => match &sym_info.kind {
                ImplHirKind::Directive(directive_id) => &self.directives[*directive_id],
                _ => unreachable!(),
            },
        }
    }

    pub(super) fn get_directive_mut(
        &mut self,
        impl_id: TaggedId<ImplId, DirectiveTag>,
    ) -> &mut Directive {
        match &self.impls[impl_id.inner()] {
            sym_info => match &sym_info.kind {
                ImplHirKind::Directive(directive_id) => &mut self.directives[*directive_id],
                _ => unreachable!(),
            },
        }
    }

    pub(super) fn get_directive_unparam(
        &self,
        impl_id: TaggedId<ImplId, DirectiveUnparameterizedTag>,
    ) -> &DirectiveUnparameterized {
        match &self.impls[impl_id.inner()] {
            sym_info => match &sym_info.kind {
                ImplHirKind::Directive(directive_id) => match &self.directives[*directive_id] {
                    Directive::Unparameterized(direct) => direct,
                    _ => unreachable!(),
                },
                _ => unreachable!(),
            },
        }
    }

    pub(super) fn get_directive_unparam_mut(
        &mut self,
        impl_id: TaggedId<ImplId, DirectiveUnparameterizedTag>,
    ) -> &mut DirectiveUnparameterized {
        match &self.impls[impl_id.inner()] {
            sym_info => match &sym_info.kind {
                ImplHirKind::Directive(directive_id) => match &mut self.directives[*directive_id] {
                    Directive::Unparameterized(direct) => direct,
                    _ => unreachable!(),
                },
                _ => unreachable!(),
            },
        }
    }

    pub(super) fn get_directive_param(
        &self,
        impl_id: TaggedId<ImplId, DirectiveParameterizedTag>,
    ) -> &DirectiveParameterizedHir {
        match &self.impls[impl_id.inner()] {
            sym_info => match &sym_info.kind {
                ImplHirKind::Directive(directive_id) => match &self.directives[*directive_id] {
                    Directive::Parameterized(direct) => direct,
                    _ => unreachable!(),
                },
                _ => unreachable!(),
            },
        }
    }

    pub(super) fn get_directive_param_mut(
        &mut self,
        impl_id: TaggedId<ImplId, DirectiveParameterizedTag>,
    ) -> &mut DirectiveParameterizedHir {
        match &self.impls[impl_id.inner()] {
            sym_info => match &sym_info.kind {
                ImplHirKind::Directive(directive_id) => match &mut self.directives[*directive_id] {
                    Directive::Parameterized(direct) => direct,
                    _ => unreachable!(),
                },
                _ => unreachable!(),
            },
        }
    }

    /// Assumes the member symbol given is a field
    pub fn get_field(&self, memb_id: TaggedId<MemberId, FieldTag>) -> &FieldRepre {
        match &self.sym_membs[memb_id.inner()] {
            MemberSymbolKind::Field(field_repre) => field_repre,
            MemberSymbolKind::Variant(_) => unreachable!(),
        }
    }

    /// Assumes the member symbol given is a field
    pub(super) fn get_field_mut(
        &mut self,
        memb_id: TaggedId<MemberId, FieldTag>,
    ) -> &mut FieldRepre {
        match &mut self.sym_membs[memb_id.inner()] {
            MemberSymbolKind::Field(field_repre) => field_repre,
            _ => unreachable!(),
        }
    }

    /// Assumes the member symbol given is a variant
    pub fn get_variant(&self, memb_id: TaggedId<MemberId, VariantTag>) -> &VariantRepre {
        match &self.sym_membs[memb_id.inner()] {
            MemberSymbolKind::Variant(variant_repre) => variant_repre,
            _ => unreachable!(),
        }
    }

    /// Assumes the member symbol given is a variant
    pub(super) fn get_variant_mut(
        &mut self,
        memb_id: TaggedId<MemberId, VariantTag>,
    ) -> &mut VariantRepre {
        match &mut self.sym_membs[memb_id.inner()] {
            MemberSymbolKind::Variant(variant_repre) => variant_repre,
            _ => unreachable!(),
        }
    }

    /// Assumes the impl member given is a config member
    pub fn get_cfg_member(
        &self,
        impl_memb_id: TaggedId<ImplMemberId, ConfigMemberTag>,
    ) -> &ConfigMember {
        match &self.impl_membs[impl_memb_id.inner()] {
            ImplMemberKind::ConfigMember(cfg_member) => cfg_member,
            _ => unreachable!(),
        }
    }

    /// Assumes the impl member given is a config member
    pub fn get_cfg_member_mut(
        &mut self,
        impl_memb_id: TaggedId<ImplMemberId, ConfigMemberTag>,
    ) -> &mut ConfigMember {
        match &mut self.impl_membs[impl_memb_id.inner()] {
            ImplMemberKind::ConfigMember(cfg_member) => cfg_member,
            _ => unreachable!(),
        }
    }

    /// Assumes the member symbol given is a field
    pub(super) fn get_opt_assignment_root(
        &self,
        impl_memb_id: TaggedId<ImplMemberId, OptionAssignmentRootTag>,
    ) -> &OptionAssignmentRoot {
        match &self.impl_membs[impl_memb_id.inner()] {
            ImplMemberKind::OptAssignmentRoot(opt_root) => opt_root,
            _ => unreachable!(),
        }
    }

    /// Assumes the member symbol given is a field
    pub(super) fn get_opt_assignment_root_mut(
        &mut self,
        impl_memb_id: TaggedId<ImplMemberId, OptionAssignmentRootTag>,
    ) -> &mut OptionAssignmentRoot {
        match &mut self.impl_membs[impl_memb_id.inner()] {
            ImplMemberKind::OptAssignmentRoot(opt_root) => opt_root,
            _ => unreachable!(),
        }
    }

    /// Assumes the member symbol given is a field
    pub(super) fn get_opt_assignment_member(
        &self,
        impl_memb_id: TaggedId<ImplMemberId, OptionAssignmentMemberTag>,
    ) -> &OptionAssignmentMember {
        match &self.impl_membs[impl_memb_id.inner()] {
            ImplMemberKind::OptAssignmentMember(opt_member) => opt_member,
            _ => unreachable!(),
        }
    }

    /// Assumes the member symbol given is a field
    pub(super) fn get_opt_assignment_member_mut(
        &mut self,
        impl_memb_id: TaggedId<ImplMemberId, OptionAssignmentMemberTag>,
    ) -> &mut OptionAssignmentMember {
        match &mut self.impl_membs[impl_memb_id.inner()] {
            ImplMemberKind::OptAssignmentMember(opt_member) => opt_member,
            _ => unreachable!(),
        }
    }

    /// Assumes the member symbol given is a field
    pub(super) fn get_multi_type_assign(
        &mut self,
        impl_memb_id: TaggedId<ImplMemberId, MultiTypeAssignmentTag>,
    ) -> &MultiTypeAssignment {
        match &self.impl_membs[impl_memb_id.inner()] {
            ImplMemberKind::MultiTypeAssignment(multi) => multi,
            _ => unreachable!(),
        }
    }

    /// Assumes the member symbol given is a field
    pub(super) fn get_multi_type_assign_mut(
        &mut self,
        impl_memb_id: TaggedId<ImplMemberId, MultiTypeAssignmentTag>,
    ) -> &mut MultiTypeAssignment {
        match &mut self.impl_membs[impl_memb_id.inner()] {
            ImplMemberKind::MultiTypeAssignment(multi) => multi,
            _ => unreachable!(),
        }
    }

    /// Extracts the type attached to a type or variable symbol.
    ///
    /// Panics when the symbol kind cannot carry a type.
    pub fn extract_type_id(&self, sym_id: SymbolId) -> TypeId {
        match &self.syms[sym_id] {
            sym => match &sym.kind {
                SymbolKind::Type(type_id) => *type_id,
                SymbolKind::Variable(var_id) => match self.vars[*var_id].state {
                    VariableState::ReservedTypeSlot(type_id) => type_id,
                    VariableState::ValueInfo(val_info_id) => self.val_infos[val_info_id].type_id,
                },
                SymbolKind::ExternType(_) | SymbolKind::Namespace => {
                    unreachable!()
                }
            },
        }
    }

    // Maybe return option?
    /// Attempts to get a `TypeId` out of the given symbol if possible
    pub fn get_type_id_from_sym_id(&self, sym_id: SymbolId) -> Option<TypeId> {
        match &self.syms[sym_id] {
            sym_info => match &sym_info.kind {
                SymbolKind::Type(type_id) => Some(*type_id),
                SymbolKind::Variable(var_id) => match self.vars[*var_id].state {
                    VariableState::ReservedTypeSlot(type_id) => Some(type_id),
                    VariableState::ValueInfo(val_info_id) => {
                        Some(self.val_infos[val_info_id].type_id)
                    }
                },
                SymbolKind::ExternType(_) | SymbolKind::Namespace => None,
            },
        }
    }

    // Ok but what if this was const
    /// Attempts to get a `SymbolId` out of a `TypeId`
    pub fn get_sym_id_from_type_id(&self, mut type_id: TypeId) -> Option<SymbolId> {
        let checked = walk_type_id_deferred!(&self.types, type_id);
        match &self.types[checked.inner].ty {
            Type::Struct(struct_def) => Some(struct_def.self_id.inner()),
            Type::Enum(enum_def) => Some(enum_def.self_id.inner()),
            Type::Func(func_def) => Some(func_def.self_id.inner()),
            Type::Alias(alias_def) => Some(alias_def.self_id.inner()),
            Type::TypeDef(type_def) => Some(type_def.self_id.inner()),
            Type::BuiltinTypeInfo(info) => {
                let id = self
                    .intrinsic_registry
                    .builtin_repo
                    .as_ref()
                    .and_then(|repo| repo.get(info.ty.kind()))
                    .expect("`init` failed");
                Some(id)
            }
            Type::Boundaries(_) | Type::Unknown => None,
            Type::Deferred(_) => unreachable!(),
        }
    }

    /// Attempts to get a `TypeId` out of the given `MemberId` if possible
    pub fn get_type_id_from_memb_id(&self, memb_id: MemberId) -> Option<TypeId> {
        match &self.sym_membs[memb_id] {
            MemberSymbolKind::Field(field_repre) => Some(field_repre.type_id),
            MemberSymbolKind::Variant(variant_repre) => variant_repre.type_id,
        }
    }

    pub(super) fn get_sym_id_from_memb_id(&self, memb_id: MemberId) -> Option<TypeId> {
        match &self.sym_membs[memb_id] {
            MemberSymbolKind::Field(field_repre) => Some(field_repre.type_id),
            MemberSymbolKind::Variant(variant_repre) => variant_repre.type_id,
        }
    }

    /// Attempts to get `SourceSpan` out of the given `SymbolId`
    pub(super) fn get_span_from_sym_id(&self, sym_id: SymbolId) -> Option<SourceSpan> {
        match &self.syms[sym_id].kind {
            SymbolKind::Type(type_id) => self.get_span_from_type_id(*type_id),
            SymbolKind::Variable(var_id) => match self.vars[*var_id].meta {
                VariableMetadata::User(source_span) => source_span.into(),
                VariableMetadata::Generated => None,
            },
            // SymbolKind::Config(cfg_id) => Some(self.cfgs[*cfg_id].name_span),
            SymbolKind::ExternType(_) | SymbolKind::Namespace => None,
        }
    }

    pub(super) fn get_span_from_memb_id(&self, memb_id: MemberId) -> SourceSpan {
        match &self.sym_membs[memb_id] {
            MemberSymbolKind::Field(field_repre) => field_repre.name_span,
            MemberSymbolKind::Variant(variant_repre) => variant_repre.name_span,
        }
    }

    //TODO: Not
    pub(super) fn get_span_from_type_id(&self, mut type_id: TypeId) -> Option<SourceSpan> {
        let checked = walk_type_id_deferred!(&self.types, type_id);
        match &self.types[checked.inner].ty {
            Type::Struct(struct_def) => struct_def.name_span.into(),
            Type::Enum(enum_def) => enum_def.name_span.into(),
            // Functions can't be declared
            Type::Alias(alias_def) => alias_def.name_span.into(),
            Type::TypeDef(type_def) => type_def.name_span.into(),
            Type::BuiltinTypeInfo(_) => None,
            Type::Func(_) => None,
            // Type spanning needs to be reasoned about first
            // But still generally is the same as below where you can't just type stray boundaries
            Type::Boundaries(_) => todo!(),
            //NOTE: The issue is that if something is unknown, then it must be inside something like
            //a struct or enum. You can't really just declare an unknown type, since at that point
            //it wouldn't be seen as a type anyways.
            Type::Unknown | Type::Deferred(_) => unreachable!(),
        }
    }

    /// If the given `TypeId` is a `BuiltinType` returns `true`, `false` otherwise
    pub(super) fn check_builtin(&self, mut type_id: TypeId) -> bool {
        let checked = walk_type_id_deferred!(&self.types, type_id);
        match &self.types[checked.inner].ty {
            Type::BuiltinTypeInfo(_) => true,
            Type::Struct(_)
            | Type::Enum(_)
            | Type::Func(_)
            | Type::Alias(_)
            | Type::TypeDef(_)
            | Type::Boundaries(_)
            | Type::Unknown => false,
            Type::Deferred(_) => unreachable!(),
        }
    }

    /// Returns `None` if type `TypeBoundaryFlags` is found and there's more
    /// than one boundary encoded, otherwise returns `Some`
    ///
    /// NOTE: `TypeDef` has it's `InternedId` taken rather than it's inner type.
    pub(super) fn get_name_id_from_type_id_with_opts(
        &self,
        mut type_id: TypeId,
        ident_opt: IdentOption,
    ) -> Option<InternedIdUTF8> {
        let checked = walk_type_id_deferred!(&self.types, type_id);

        match &self.types[checked.inner].ty {
            Type::BuiltinTypeInfo(builtin_type) => builtin_type.ty.kind().name_id().into(),
            Type::Struct(struct_def) => self.syms[struct_def.self_id.inner()].name_id.into(),
            Type::Enum(enum_def) => self.syms[enum_def.self_id.inner()].name_id.into(),
            // Functions can't be declared
            Type::Alias(alias_def) => self.syms[alias_def.self_id.inner()].name_id.into(),
            // WARN: Inconsistency
            Type::TypeDef(type_def) => match ident_opt {
                IdentOption::Outer => type_def.name_id.into(),
                IdentOption::Inner => {
                    self.get_name_id_from_type_id_with_opts(type_def.type_id, ident_opt)
                }
            },
            Type::Func(func) => func.name_id.into(),
            // Should the return type be String then?
            // This absolutely can't return a type id
            Type::Boundaries(boundary_flags) => boundary_flags.name_id().into(),
            // Not classifying unknown as a known identifier since it may lead to mis-usage of
            // the identifier as though it really is the identifier of an actual declared type,
            // rather than rephrasing for the fact that the type itself is unknown.
            //
            // Phrases like "The type `Unknown`" sound wrong because it's not a type it's a state
            // NOTE: Mind this for now.
            Type::Unknown => intern::INTERNED_UNKNOWN.into_tagged::<UTF8Tag>().into(),
            Type::Deferred(_) => unreachable!(),
        }
    }

    // TODO: Fix type metadata
    /// Returns `None` if type `TypeBoundaryFlags` is found and there's more
    /// than one boundary encoded, otherwise returns `Some`
    ///
    /// NOTE: Uses `IdentOption::Default()`
    pub(super) fn get_name_id_from_type_id(&self, mut type_id: TypeId) -> Option<InternedIdUTF8> {
        self.get_name_id_from_type_id_with_opts(type_id, IdentOption::default())
    }

    pub(super) fn get_owner(&self, sym_id: SymbolId) -> ModuleId {
        match self.syms[sym_id].sym_origin {
            SymbolOrigin::Module(mod_id) => mod_id,
            //FIX: This isn't exactly true
            SymbolOrigin::Compiler => self.intrinsic_registry.core_mod_id,
        }
    }

    /// Get's the `ScopeId` with no assumption of it existing.
    ///
    /// This method exists along with extract_scope_id due to cross module namespace checking not
    /// innately confirming whether or not it contains a particular `ScopeType`
    pub fn get_scope_id(&self, scope_type: ScopeType, owner: ModuleId) -> Option<ScopeId> {
        scopes::find_scope_in_mod(self, scope_type, owner).map(|s| s.scope.self_id)
    }

    /// Get's the `ScopeId` assuming that the scope already exists. Panics otherwise.
    ///
    /// This exists because if the current module has something like a typedef in the semantic stage,
    /// that means the parser itself already checked if it was legal grammar-wise.
    pub fn extract_scope_id(&self, scope_type: ScopeType, owner_id: ModuleId) -> ScopeId {
        scopes::find_scope_in_mod(self, scope_type, owner_id)
            .expect("Either misuage of function, semantic broke, parser broke, or modules broke")
            .scope
            .self_id
    }

    /// Get's scope using a `ScopeId`
    pub fn get_scope(&self, scope_id: ScopeId) -> &ScopeInfo {
        &self.scopes[scope_id]
    }

    /// Returns mutably borrowed `ScopeInfo` using a `ScopeId`
    pub fn get_scope_mut(&mut self, scope_id: ScopeId) -> &mut ScopeInfo {
        &mut self.scopes[scope_id]
    }

    /// Pushes new scope with given scope type and returns the `ScopeId`. If the scope already
    /// exists then it returns the existent `ScopeId`.
    pub fn push_scope(&mut self, scope_type: ScopeType, owner_id: ModuleId) -> ScopeId {
        if let Some(scope_info) = scopes::find_scope_in_mod(self, scope_type, owner_id) {
            return scope_info.scope.self_id;
        }

        // Beep
        let intrinsic_scope_opt: Option<ScopeId> = match scope_type {
            // Lazy
            ScopeType::Complex => self.load_complex_symbols().into(),
            ScopeType::Local
            | ScopeType::Neutral
            | ScopeType::Front
            | ScopeType::Nest
            | ScopeType::Compiler
            | ScopeType::Core => None,
        };

        let scope_id = self.scopes.make_id();
        let scope = Scope::new(scope_id, scope_type, false, intrinsic_scope_opt);
        let scope_info = ScopeInfo::new(scope, None, owner_id);
        self.scopes.push(scope_info);

        // Giving module the scope id so that it can have it searched in `scopes::` operations
        let owner_mod = &mut self.mods[owner_id];
        owner_mod.scopes.push(scope_id);
        // owner_mod.held_scopes |= scope_type.to_u8();

        scope_id
    }

    /// Returns `true` if the type is unknown, `false` otherwise
    pub fn check_unknown(&self, mut type_id: TypeId) -> bool {
        let checked = walk_type_id_deferred!(self.types, type_id);
        match self.types[checked.inner].ty {
            Type::Unknown => true,
            _ => false,
        }
    }
    // -- STARTUP --

    /// Loads the core module
    fn load_core(&mut self) -> BuiltinIdRepository {
        //TODO: If namespace core exists as a module then should error earlier
        let core_name_id = intern::INTERNED_CORE.into_tagged::<UTF8Tag>();
        let core_mod_id = self.mods.make_id();

        let core_scope_id = self.scopes.make_id();
        let core_scope = Scope::with_table(
            core_scope_id,
            ScopeType::Core,
            None,
            false,
            Table::with_capacities(0, core_helpers::CORE_NAMESPACE.len()),
        );

        let scope_info = ScopeInfo::new(core_scope, None, core_mod_id);
        self.scopes.push(scope_info);

        //FIXME: In scopes, when the core module is seen, it's inners are iterated over as though
        //every module that is using a pattern that can access core is literally "core::" by
        //default. This enables "types" to immediately expand to "core::types".

        // Uses module only so that there are no possible borrow checker issues.
        let mut core_mod = Module::new(
            core_name_id,
            ModuleState::Loaded,
            ModuleFlagMetadata::new_has_implicit_idents(),
            core_mod_id,
            None,
            Vec::new(),
            ModuleKind::Core,
        );

        core_mod.scopes.push(core_scope_id);

        let repo = self.load_core_types(core_mod.self_id, core_scope_id);
        self.load_core_funcs(core_mod.self_id, core_scope_id);
        self.load_core_math(core_mod.self_id, core_scope_id);

        let table = &mut self.scopes[core_scope_id].scope.table;
        core_mod.exports.reserve_exact(table.interned_to_sym.len());
        // Why is the lsp showing min and max from modules when it's not possible through scope
        // lookup?

        // Exporting all created symbols from core
        for sym_id in table.interned_to_sym.values().copied() {
            core_mod.exports.push(sym_id);
        }

        self.mods.push(core_mod);

        let core_import = Import::new(core_name_id, ImportKind::Core(core_mod_id), None);

        // Injecting core as an import and pushing it's scope so user modules can search it
        for user_mod in &mut self.mods.items {
            user_mod.imports.push(core_import.clone());
            user_mod.scopes.push(core_scope_id);
        }

        repo
    }

    /// Loads all compiler known directives
    fn load_directives(&mut self) {
        for (name_id, directive) in compiler_helpers::UNPARAMETERIZED_DIRECTIVES_DATASET {
            self.register_directive_const(name_id, directive);
        }
        debug_assert_eq!(
            compiler_helpers::UNPARAMETERIZED_DIRECTIVES_DATASET.len(),
            self.directives.len()
        );
    }

    fn register_directive(
        &mut self,
        interned_id: InternedIdUTF8,
        directive: DirectiveUnparameterized,
    ) {
        let sym_id = self.syms.make_id();
        let directive_id = compiler_consts::directive_to_id_const(&directive);
        debug_assert_eq!(directive_id.id, self.directives.len() as u32);

        //TEST:
        // let sym = Symbol::new(
        //     interned_id,
        //     sym_id,
        //     None,
        //     SymbolOrigin::Compiler,
        //     false,
        //     None,
        //     ScopeType::Compiler,
        //     SymbolKind::Directive(directive_id),
        // );
        //
        // self.syms.push(sym);
        self.directives.push(Directive::Unparameterized(directive));
    }

    fn register_directive_const(
        &mut self,
        interned_id: InternedIdUTF8,
        directive: DirectiveUnparameterized,
    ) {
        // let sym_id = self.syms.make_id();
        let directive_id = compiler_consts::directive_to_id_const(&directive);
        debug_assert_eq!(directive_id.id, self.directives.len() as u32);

        //TEST:
        // let sym = Symbol::new(
        //     interned_id,
        //     sym_id,
        //     None,
        //     SymbolOrigin::Compiler,
        //     false,
        //     None,
        //     ScopeType::Compiler,
        //     SymbolKind::Directive(directive_id),
        // );

        // self.syms.push(sym);
        self.directives.push(Directive::Unparameterized(directive));
    }

    /// Creates scope with the constants needed for an `override` context to function then returns
    /// it's `ScopeId`
    ///
    /// The idea behind this is that the `impl` for JAVA, and all other symbols are customized on
    /// the user-end. By default, these symbols are just namespaces that have content inside, like
    /// "types" and it's own specific java::int and so on.
    ///
    /// If the override instrinsic `ScopeId` already exists then this will just return that scope id.
    fn load_complex_symbols(&mut self) -> ScopeId {
        if let Some(inner) = self.intrinsic_registry.complex_scope_id {
            return inner;
        }

        // IS it from core? The semantics are getting a little lost
        //
        // Saying it's not from core for now because !
        let core_mod_id = self.intrinsic_registry.core_mod_id;
        let complex_scope_id = self.scopes.make_id();

        // Override intrisic scope's table which holes stuff like "RUST" and "JAVA" namespaces
        let scope = Scope::new(complex_scope_id, ScopeType::Complex, true, None);
        self.scopes.push(ScopeInfo::new(scope, None, core_mod_id));

        self.register_all_instantiation_bases(
            complex_scope_id,
            &extern_helpers::ALL_EXTERN_NAMESPACES_DATASET,
        );

        self.intrinsic_registry.complex_scope_id = Some(complex_scope_id);
        complex_scope_id
    }

    // These look suspiciously close to general functions that should remain in a separate module...

    /// Entry point to the recursive registeration of any namespace symbol abiding by the
    /// convention of using `InstantiationSymbolBase`
    fn register_all_instantiation_bases(
        &mut self,
        current_scope_id: ScopeId,
        root_dataset: &[&[InstantiationSymbolBase]],
    ) {
        for base in root_dataset {
            self.register_instantiation_bases(current_scope_id, base);
        }
    }

    /// Inserts `bases` inside `current_scope_id` recursively
    fn register_instantiation_bases(
        &mut self,
        current_scope_id: ScopeId,
        bases: &[InstantiationSymbolBase],
    ) {
        for base in bases {
            let sym_origin = match base.sym_origin {
                InstantiationSymbolOrigin::Compiler => SymbolOrigin::Compiler,
                InstantiationSymbolOrigin::Core => {
                    SymbolOrigin::Module(self.intrinsic_registry.core_mod_id)
                }
            };

            match &base.kind {
                InstantiationSymbolKind::Namespace => {
                    let ns = base.ns.as_ref().expect("namespace symbol");
                    let scope_id =
                        self.register_instantiation_namespace(current_scope_id, sym_origin, base);

                    self.register_instantiation_bases(scope_id, ns.ns);
                }
                InstantiationSymbolKind::ExternType(plat_kind) => {
                    let sym_id = self.syms.make_id();
                    let sym_kind = SymbolKind::ExternType(*plat_kind);
                    let sym = base.to_sym(sym_id, None, None, sym_origin, sym_kind);

                    let current_table = &mut self.scopes[current_scope_id].scope.table;
                    self.syms.push(sym);
                    current_table.interned_to_sym.insert(base.name_id, sym_id);
                }
                InstantiationSymbolKind::Variable(var) => {
                    self.register_instantiation_var(current_scope_id, sym_origin, base, var);
                }
                InstantiationSymbolKind::Type(ty) => {
                    self.register_instantiation_type(current_scope_id, sym_origin, base, ty);
                }
            }
        }
    }

    /// Registers a compile-time namespace, returning it's `ScopeId`
    ///
    /// This does NOT add anything to the namespace, that is what `register_all_instantiation_bases`
    /// is for. This only registers the namespace into the given scope.
    fn register_instantiation_namespace(
        &mut self,
        current_scope_id: ScopeId,
        sym_origin: SymbolOrigin,
        base: &InstantiationSymbolBase,
    ) -> ScopeId {
        debug_assert!(matches!(base.kind, InstantiationSymbolKind::Namespace));
        // Creating namespace as a symbol with the identifier associated first.
        let sym_id = self.syms.make_id();
        let scope_id = self.scopes.make_id();
        let sym_kind = SymbolKind::Namespace;
        let associated_scope = AssociatedScopeKind::Scope(scope_id);

        let sym = base.to_sym(sym_id, None, associated_scope.into(), sym_origin, sym_kind);

        // Putting the found namespace into the current table's scope before recursively
        // descending into new scope
        let current_table = &mut self.scopes[current_scope_id].scope.table;
        self.syms.push(sym);
        current_table.interned_to_sym.insert(base.name_id, sym_id);

        let scope = Scope::new(scope_id, base.scope_origin, true, None);

        // Pushing it's scope so that future scope instantiations are aligned with len()
        self.scopes.push(ScopeInfo::new(
            scope,
            sym_id.into(),
            // Said the same thing twice..
            //WARN: This should be an Option, or at least use some origin enum instead
            self.intrinsic_registry.core_mod_id,
        ));
        scope_id
    }

    /// Registers a compile-time type, returning it's `TypeId`
    fn register_instantiation_type(
        &mut self,
        current_scope_id: ScopeId,
        sym_origin: SymbolOrigin,
        base: &InstantiationSymbolBase,
        ty: &InstantiationType,
        //TODO: Enum that says whether to put it in core, compile-time, etc.
        //Only core uses this so only core is fine, for now
        // is_core: bool
    ) -> (SymbolId, TypeId) {
        let sym_id = self.syms.make_id();
        let type_id = self.types.make_id();

        let ty_kind = match &ty.kind {
            InstantiationTypeKind::BuiltinType(builtin_ty) => {
                debug_assert_eq!(
                    type_id,
                    compiler_consts::builtin_ty_to_id(builtin_ty.kind())
                );
                Type::BuiltinTypeInfo(BuiltinTypeInfo::new(builtin_ty.clone()))
            }
            InstantiationTypeKind::Boundary(flags) => Type::Boundaries(*flags),
            InstantiationTypeKind::Func(func) => {
                let func_def = func.to_func_def(sym_id.into_tagged::<FuncDefTag>(), base.name_id);
                Type::Func(func_def)
            }
        };
        //WARN:
        self.types
            .push(TypeInfo::new(ty_kind, self.intrinsic_registry.core_mod_id));

        let ns_opt = base.ns.as_ref().filter(|ns| !ns.ns.is_empty());
        let ns_scope_id = ns_opt.map(|_| self.scopes.make_id());
        let sym = base.to_sym(
            sym_id,
            None,
            ns_scope_id.map(AssociatedScopeKind::Scope),
            sym_origin,
            SymbolKind::Type(type_id),
        );
        self.syms.push(sym);
        self.scopes[current_scope_id]
            .scope
            .table
            .interned_to_sym
            .insert(base.name_id, sym_id);

        if let Some(ns) = ns_opt {
            let scope_id = ns_scope_id.expect(PROVEN_INVARIANT);
            let scope = Scope::new(scope_id, base.scope_origin, false, None);
            //TODO: Maybe this should use origin instead of `ModuleId?`
            let scope_info =
                ScopeInfo::new(scope, sym_id.into(), self.intrinsic_registry.core_mod_id);
            self.scopes.push(scope_info);
            self.register_instantiation_bases(scope_id, ns.ns);
        }
        (sym_id, type_id)
    }
    // Can't remember if this was made in the current diff or the last? Let's guess instead of looking!

    /// Registers a compile-time variable, returning it's `SymbolId`
    fn register_instantiation_var(
        &mut self,
        current_scope_id: ScopeId,
        sym_origin: SymbolOrigin,
        base: &InstantiationSymbolBase,
        var: &InstantiationVar,
    ) -> SymbolId {
        let sym_id = self.syms.make_id();
        let var_id = self.vars.make_id();

        let sym = base.to_sym(sym_id, None, None, sym_origin, SymbolKind::Variable(var_id));

        self.syms.push(sym);
        let current_table = &mut self.scopes[current_scope_id].scope.table;
        current_table.interned_to_sym.insert(base.name_id, sym_id);

        let InstantiationTypeKind::BuiltinType(builtin_ty) = &var.ty else {
            unreachable!()
        };

        // let type_id = self.register_instantiation_type(current_scope_id, base, &var.ty);
        let type_id = compiler_consts::builtin_ty_to_id(builtin_ty.kind());

        let expr_id = self.exprs.make_id();
        let val_info_id = self.val_infos.make_id();

        let expr = ResolvedExpr::new(
            type_id,
            ExprHir::LiteralVal(val_info_id),
            val_info_id,
            ResolvedExprMetadata::Generated,
            Vec::new(),
        );

        let val_info = ValueInfo::new(type_id, expr_id, Some(self.vals.push(var.val.to_val())));

        let var_def = VarDef::new(
            sym_id.into_tagged::<VarTag>(),
            base.name_id,
            VariableMetadata::Generated,
            VariableState::ValueInfo(val_info_id),
        );

        self.vars.push(var_def);
        self.exprs.push(expr);
        self.val_infos.push(val_info);
        sym_id
    }

    /// Loads `core::math::*`
    fn load_core_math(&mut self, core_mod_id: ModuleId, core_scope_id: ScopeId) {
        let math_ns_base = InstantiationSymbolBase::new(
            intern::INTERNED_MATH.into_tagged::<UTF8Tag>(),
            InstantiationSymbolOrigin::Core,
            ScopeType::Core,
            // There's nothing we can do. There's nothing we can do. There
            Some(InstantiationNamespace::new(&core_helpers::MATH_NAMESPACE)),
            false,
            InstantiationSymbolKind::Namespace,
        );
        let math_scope_id = self.register_instantiation_namespace(
            core_scope_id,
            SymbolOrigin::Module(core_mod_id),
            &math_ns_base,
        );

        for base in &core_helpers::MATH_NAMESPACE {
            let InstantiationSymbolKind::Type(ty) = &base.kind else {
                unreachable!()
            };
            let (sym_id, _) = self.register_instantiation_type(
                math_scope_id,
                SymbolOrigin::Module(core_mod_id),
                base,
                ty,
            );
            self.intrinsic_registry
                .glob_implicit_idents
                .insert(base.name_id, sym_id);
        }
    }

    // Maybe call it core::predicates? Something other than funcs since, it's not just x, it's
    // y.
    /// Loads `core::funcs::*`
    fn load_core_funcs(&mut self, core_mod_id: ModuleId, core_scope_id: ScopeId) {
        //TODO:
        let funcs_ns_base = InstantiationSymbolBase::new(
            intern::INTERNED_FUNCS.into_tagged::<UTF8Tag>(),
            InstantiationSymbolOrigin::Core,
            ScopeType::Core,
            Some(InstantiationNamespace::new(&core_helpers::FUNCS_NAMESPACE)),
            false,
            InstantiationSymbolKind::Namespace,
        );
        let funcs_scope_id = self.register_instantiation_namespace(
            core_scope_id,
            SymbolOrigin::Module(core_mod_id),
            &funcs_ns_base,
        );

        for base in &core_helpers::FUNCS_NAMESPACE {
            let InstantiationSymbolKind::Type(ty) = &base.kind else {
                unreachable!()
            };
            let (sym_id, _) = self.register_instantiation_type(
                funcs_scope_id,
                SymbolOrigin::Module(core_mod_id),
                base,
                ty,
            );
            self.intrinsic_registry
                .glob_implicit_idents
                .insert(base.name_id, sym_id);
        }
    }

    /// Helper to load all of core's types
    fn load_core_types(
        &mut self,
        core_mod_id: ModuleId,
        core_scope_id: ScopeId,
    ) -> BuiltinIdRepository {
        let types_ns_base = InstantiationSymbolBase::new(
            intern::INTERNED_TYPES_LOWER.into_tagged::<UTF8Tag>(),
            InstantiationSymbolOrigin::Core,
            ScopeType::Core,
            Some(InstantiationNamespace::new(&core_helpers::TYPES_NAMESPACE)),
            false,
            InstantiationSymbolKind::Namespace,
        );
        let types_scope_id = self.register_instantiation_namespace(
            core_scope_id,
            SymbolOrigin::Module(core_mod_id),
            &types_ns_base,
        );

        let mut builder = BuiltinIdRepository::builder();
        for base in &core_helpers::TYPES_NAMESPACE[core_helpers::BUILTIN_TYPES_RANGE] {
            let InstantiationSymbolKind::Type(ty) = &base.kind else {
                unreachable!()
            };
            let InstantiationTypeKind::BuiltinType(builtin_ty) = &ty.kind else {
                unreachable!()
            };
            let (sym_id, _) = self.register_instantiation_type(
                types_scope_id,
                SymbolOrigin::Module(core_mod_id),
                base,
                ty,
            );

            self.intrinsic_registry
                .glob_implicit_idents
                .insert(base.name_id, sym_id);
            builder.add(builtin_ty.kind(), sym_id);
        }

        // Is a special cookie because you're not supposed to be able to instantiate an `Unknown`
        // type through it's identifier. This is just a compiler internal type.
        self.types.push(TypeInfo::new(Type::Unknown, core_mod_id));

        for base in &core_helpers::TYPES_NAMESPACE[core_helpers::BOUNDARIES_RANGE] {
            let InstantiationSymbolKind::Type(ty) = &base.kind else {
                unreachable!()
            };
            let InstantiationTypeKind::Boundary(_) = &ty.kind else {
                unreachable!()
            };
            let (sym_id, _) = self.register_instantiation_type(
                types_scope_id,
                SymbolOrigin::Module(core_mod_id),
                base,
                ty,
            );

            self.intrinsic_registry
                .glob_implicit_idents
                .insert(base.name_id, sym_id);
            // self.scopes[core_scope_id]
            //     .scope
            //     .table
            //     .interned_to_sym
            //     .insert(base.name_id, sym_id);
        }

        builder.build()
    }

    //TEST:
    /// Pushes `ty_info` into `self.types` and returns it's `TypeId`
    pub fn push_ty(&mut self, ty_info: TypeInfo) -> TypeId {
        self.types.push(ty_info)
    }
}

impl MemoryCost for ScriptCompiler {
    fn cost(&self) -> usize {
        let bind_cost = size_of::<Bind>();
        let mod_metadata_cost = todo!();
        // dbg!(mod_metadata_cost);
        todo!()
    }
}
