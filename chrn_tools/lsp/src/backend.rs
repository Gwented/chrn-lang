//! # backend
//!
//! The [`Backend`] struct is the central hub of the LSP server.  It implements
//! [`tower_lsp::LanguageServer`] and routes every LSP request/notification to the
//! appropriate analysis or formatting helper.
//!
//! ## Lifecycle
//!
//! ```text
//! initialize        — negotiates capabilities with the editor
//! initialized       — no-op (analysis is demand-driven)
//! did_open          — stores text, spawns async analysis task
//! did_change        — applies incremental edits, debounces analysis (150 ms)
//! did_save          — stores new text, spawns analysis task immediately
//! did_close         — evicts text, diagnostics, and analysis state
//! shutdown          — no-op
//! ```
//!
//! ## LSP requests handled
//!
//! | Request                | Helper called                  |
//! |------------------------|--------------------------------|
//! | `textDocument/hover`           | [`crate::hover::compute_hover`]         |
//! | `textDocument/definition`      | [`crate::state::DocumentState::definition_site`] |
//! | `textDocument/references`      | [`crate::references::compute_references`] |
//! | `textDocument/documentHighlight` | [`crate::references::compute_document_highlights`] |
//! | `textDocument/rename`          | [`crate::rename::compute_rename`]       |
//! | `textDocument/completion`      | inline in `Backend::completion` |
//! | `textDocument/semanticTokens/full` | inline in `Backend::semantic_tokens_full` |
//!
//! ## Debounce / version invariant
//!
//! `pending_versions` stores the current globally unique generation per URI. On
//! `did_change` a new generation is assigned and a 150 ms sleep is awaited before
//! analysis runs.  If another change arrives before the timer fires, the previous
//! task is aborted (`pending_tasks`) and the new one takes over. Open and save
//! analyses are tracked the same way. Analysis results carry the generation they
//! were spawned for; stale results are discarded before cache mutation and in
//! [`crate::analyser::publish_if_current`].

use chrn_utils::source_utils::source_span::SourceSpan;
use chrn_utils::{
    id_types::InternedId,
    intern::{PRELOADED_STRINGS, UTF8Tag},
};
use compilation::ESCAPE_PREFIX;
use compilation::id_tag_decls::ConfigMemberTag;
use compilation::lexer::token::Token as ScriptToken;
use compilation::lookup::scopes::{self, scopes_concepts, scopes_concepts::AssociatedScopeKind};
use compilation::parser::ast::ast_concepts::AbstractConfigKind;
use compilation::script_compiler::ScriptCompiler;
use compilation::semantic::hir::hir_concepts::Type;
use compilation::semantic::hir::hir_directives::{
    DirectivePreprocessSchema, DirectivePreprocessSchemaKind, DirectiveUnparameterized,
};
use compilation::semantic::hir::hir_impls::{
    ConfigMemberMetadataKind, ConfigRoot, ConfigRootMetadataKind, ImplMemberKind,
};
use compilation::semantic::hir::hir_symbols::{FuncForm, Symbol, SymbolKind, VariableState};
use parking_lot::RwLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use std::{collections::HashMap, sync::Arc};
use tokio::task::JoinHandle;
use tokio::time::sleep;
use tower_lsp::lsp_types::{
    CompletionItem, CompletionItemKind, CompletionResponse, CompletionTextEdit, Documentation,
    GotoDefinitionResponse, InsertTextFormat, LocationLink, MarkupContent, MarkupKind, Position,
    Range, SemanticToken, TextEdit, Url,
};
use tower_lsp::{Client, LanguageServer, jsonrpc};

use chrn_utils::id_types::{
    ImplMemberId, InternedIdUTF8, ModuleId, ScopeId, SymbolId, TypeId, id_tags::TaggedId,
};
use compilation::semantic::config_schemas::{ConfigSchemaKind, get_cfg_schema};

use crate::analyser::{analyze_and_publish_task, analyze_document};
use crate::document::Document;
use crate::signature_help::{builtin_params, callable_func, directive_params, signature_label};
use crate::state::{DocumentCache, DocumentState, STATE_LOCK_TIMEOUT};
use crate::text::{apply_text_change, edit_byte_range};

// Semantic token support (keyword/string/number highlighting)
use crate::state::SemanticEntity;
use lang::types::builtins::BuiltinTypeKind as ChBuiltinTypeKind;

// Keep token indices and the advertised legend in the same declaration.
macro_rules! semantic_token_types {
    ($($variant:ident => $kind:ident),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum SemanticTokenType {
            $($variant),+
        }

        impl SemanticTokenType {
            const LEGEND: &'static [tower_lsp::lsp_types::SemanticTokenType] =
                &[$(tower_lsp::lsp_types::SemanticTokenType::$kind),+];

            pub const fn as_u32(self) -> u32 {
                self as u32
            }
        }
    };
}

semantic_token_types! {
    Keyword => KEYWORD,
    String => STRING,
    Number => NUMBER,
    Type => TYPE,
    Function => FUNCTION,
    Macro => MACRO,
    Operator => OPERATOR,
    Variable => VARIABLE,
    Property => PROPERTY,
    Class => CLASS,
    EnumMember => ENUM_MEMBER,
    Regexp => REGEXP,
    Comment => COMMENT,
}

/// The central LSP server state, shared across all request handlers via `Arc`.
///
/// All fields wrapped in `Arc<RwLock<_>>` are shared with async analysis tasks.
#[derive(Clone, Debug)]
pub struct Backend {
    pub client: Client,
    /// Raw document texts keyed by URI string, kept in sync with editor state.
    pub docs: Arc<RwLock<HashMap<String, Arc<String>>>>,
    /// Current globally unique analysis generation for each open URI.
    pub pending_versions: Arc<RwLock<HashMap<String, u64>>>,
    /// Process-wide source of unique analysis generations. Generations never
    /// repeat when a URI is closed and reopened.
    next_version: Arc<AtomicU64>,
    snippet_support: Arc<AtomicBool>,
    definition_link_support: Arc<AtomicBool>,
    /// Hash of the last-published diagnostics per URI; used to suppress
    /// redundant `publishDiagnostics` notifications.  Only an 8-byte digest is
    /// stored per document rather than the full JSON payload.
    /// The asynchronous lock also orders publishes and close notifications.
    pub diags_cache: Arc<tokio::sync::Mutex<HashMap<String, u64>>>,
    /// Latest open, save, or debounced-change analysis task for each URI.
    pub pending_tasks: Arc<RwLock<HashMap<String, JoinHandle<()>>>>,
    /// Bounds detached blocking compiler jobs when an async task is aborted.
    analysis_slots: Arc<tokio::sync::Semaphore>,
    /// Document analysis cache: tokens, AST, compiler, symbol map.
    pub doc_cache: Arc<DocumentCache>,
}

impl Backend {
    /// Creates a new `Backend` with empty state and a default 50-document analysis cache.
    pub fn new(client: Client) -> Self {
        Backend {
            client,
            docs: Arc::new(RwLock::new(HashMap::new())),
            pending_versions: Arc::new(RwLock::new(HashMap::new())),
            next_version: Arc::new(AtomicU64::new(1)),
            snippet_support: Arc::new(AtomicBool::new(false)),
            definition_link_support: Arc::new(AtomicBool::new(false)),
            diags_cache: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
            pending_tasks: Arc::new(RwLock::new(HashMap::new())),
            analysis_slots: Arc::new(tokio::sync::Semaphore::new(2)),
            doc_cache: Arc::new(DocumentCache::new(50)),
        }
    }

    async fn get_analyzed_state(
        &self,
        uri: &Url,
        text: Arc<String>,
    ) -> Option<Arc<RwLock<DocumentState>>> {
        if let Some(state) = self.doc_cache.get_analyzed(uri.as_ref(), &text) {
            return Some(state);
        }

        let expected_generation = self.pending_versions.read().get(uri.as_ref()).copied();
        let permit = tokio::time::timeout(
            STATE_LOCK_TIMEOUT,
            Arc::clone(&self.analysis_slots).acquire_owned(),
        )
        .await
        .ok()?
        .ok()?;
        let backend = self.clone();
        let uri = uri.clone();
        let task = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            analyze_document(
                &uri,
                text,
                &backend.doc_cache,
                &backend.pending_versions,
                &backend.docs,
                expected_generation,
            )?
            .ok()
        });
        tokio::time::timeout(STATE_LOCK_TIMEOUT, task)
            .await
            .ok()?
            .ok()?
    }

    /// Looks up the current source text for `uri` from the `docs` map.
    fn get_document_text(&self, uri: &str) -> Option<Arc<String>> {
        self.docs.read().get(uri).map(Arc::clone)
    }

    /// Convenience: retrieves the document text and runs [`get_analyzed_state`](Self::get_analyzed_state).
    async fn get_state(
        &self,
        uri: &tower_lsp::lsp_types::Url,
    ) -> Option<Arc<RwLock<DocumentState>>> {
        let text = self.get_document_text(uri.as_ref())?;
        self.get_analyzed_state(uri, text).await
    }

    /// Atomically increments the version counter for `uri`, returning the new value.
    fn bump_version(&self, uri: &str) -> u64 {
        let next = self.next_version.fetch_add(1, Ordering::Relaxed);
        let mut vers = self.pending_versions.write();
        vers.insert(uri.to_string(), next);
        next
    }

    /// Reanalyze every affected open document with a fresh tracked generation.
    fn invalidate_and_schedule(&self, uri: &str, delay: Duration) {
        let affected = self.doc_cache.invalidate(uri);
        // Keep task installation serialized with text replacement and close.
        let docs = self.docs.read();
        let mut tasks = self.pending_tasks.write();
        for uri in affected {
            let Some(text) = docs.get(&uri).cloned() else {
                continue;
            };
            let Ok(document_uri) = Url::parse(&uri) else {
                continue;
            };
            let version = self.bump_version(&uri);
            let backend = self.clone();
            if let Some(previous) = tasks.remove(&uri) {
                previous.abort();
            }
            let handle = tokio::spawn(async move {
                if !delay.is_zero() {
                    sleep(delay).await;
                }
                analyze_and_publish_task(
                    backend.client,
                    document_uri,
                    text,
                    backend.diags_cache,
                    backend.doc_cache,
                    backend.pending_versions,
                    backend.docs,
                    backend.analysis_slots,
                    version,
                )
                .await;
            });
            tasks.insert(uri, handle);
        }
    }

    /// Applies the changes in order and commits the text only if they all succeed.
    fn apply_content_changes(
        &self,
        uri: &str,
        changes: Vec<tower_lsp::lsp_types::TextDocumentContentChangeEvent>,
    ) -> Result<bool, String> {
        let mut docs = self.docs.write();
        let Some(existing) = docs.get_mut(uri) else {
            return Ok(false);
        };
        let mut changes = changes.into_iter();
        let Some(first) = changes.next() else {
            return Ok(false);
        };
        let mut updated = if first.range.is_some() {
            apply_text_change(existing, &first)?
        } else {
            first.text
        };
        for change in changes {
            if let Some(range) = change.range {
                let range = edit_byte_range(&updated, range)?;
                updated.replace_range(range, &change.text);
            } else {
                updated = change.text;
            }
        }
        *existing = Arc::new(updated);
        Ok(true)
    }

    /// Ensures the file where a symbol is defined is analyzed and cached,
    /// enabling cross-module operations (rename, references) to find
    /// occurrences in the definition file even when it hasn't been opened.
    async fn ensure_definition_file_analyzed(&self, def_path: &std::path::Path) {
        let Ok(def_uri) = Url::from_file_path(def_path) else {
            return;
        };
        if let Some(text) = self.definition_file_text(&def_uri, def_path).await {
            self.get_analyzed_state(&def_uri, text).await;
        }
    }

    async fn definition_file_text(&self, uri: &Url, path: &std::path::Path) -> Option<Arc<String>> {
        if let Some(text) = self
            .get_document_text(uri.as_ref())
            .or_else(|| self.doc_cache.get_text(uri.as_ref()))
        {
            return Some(text);
        }
        tokio::fs::read_to_string(path).await.ok().map(Arc::new)
    }

    /// Analyzes the file declaring the entity at `pos` when that file is a
    /// *different* one from `uri`, so the cross-module search that follows can see
    /// it even if the editor never opened it.
    ///
    /// Locals and modules are skipped: locals never cross files, and module
    /// rename/references are unsupported.
    async fn preload_definition_file(
        &self,
        state_arc: &RwLock<DocumentState>,
        uri: &tower_lsp::lsp_types::Url,
        pos: Position,
    ) {
        let def_path = {
            let Some(state) = state_arc.try_read_for(STATE_LOCK_TIMEOUT) else {
                return;
            };
            let byte_offset = crate::text::position_to_offset(&state.text, pos);
            if state.offset_in_comment(byte_offset) {
                None
            } else {
                state.get_entity_at_offset(byte_offset).and_then(|e| {
                    if matches!(e, SemanticEntity::Local { .. } | SemanticEntity::Module(_)) {
                        return None;
                    }
                    let (def_path, _, _) = state.definition_site(e)?;
                    if def_path == crate::analyser::uri_to_path(uri) {
                        return None;
                    }
                    Some(def_path.to_path_buf())
                })
            }
        };

        if let Some(def_path) = def_path {
            self.ensure_definition_file_analyzed(&def_path).await;
        }
    }
}

/// Returns the [`CompletionItemKind`] that best represents the symbol for completion.
///
/// Used by the completion handler to assign icons to items shown in the editor UI.
fn symbol_completion_kind(compiler: &ScriptCompiler, sym: &Symbol) -> CompletionItemKind {
    match sym.kind {
        SymbolKind::Type(mut type_id) => {
            let checked = compilation::walk_type_id_deferred!(&compiler.types, type_id);
            match &compiler.types[checked.inner].ty {
                Type::Struct(_) | Type::Enum(_) | Type::TypeDef(_) | Type::BuiltinTypeInfo(_) => {
                    CompletionItemKind::STRUCT
                }
                Type::Alias(_) => CompletionItemKind::FUNCTION,
                Type::Func(func_def) => match func_def.builtin_kind.form() {
                    FuncForm::Call => CompletionItemKind::FUNCTION,
                    FuncForm::Predicate => CompletionItemKind::CONSTANT,
                },
                Type::Unknown | Type::Boundaries(_) => CompletionItemKind::VARIABLE,
                Type::Deferred(_) => unreachable!(),
            }
        }
        SymbolKind::Variable(var_id) => {
            let var = &compiler.vars[var_id];
            let VariableState::ValueInfo(val_info_id) = var.state else {
                return CompletionItemKind::VARIABLE;
            };
            let mut type_id = compiler.val_infos[val_info_id].type_id;
            let checked = compilation::walk_type_id_deferred!(&compiler.types, type_id);
            match &compiler.types[checked.inner].ty {
                Type::BuiltinTypeInfo(_) | Type::Struct(_) | Type::TypeDef(_) | Type::Enum(_) => {
                    CompletionItemKind::VARIABLE
                }
                Type::Alias(_) => CompletionItemKind::FUNCTION,
                Type::Func(func_def) => match func_def.builtin_kind.form() {
                    FuncForm::Call => CompletionItemKind::FUNCTION,
                    FuncForm::Predicate => CompletionItemKind::CONSTANT,
                },
                Type::Unknown | Type::Boundaries(_) => CompletionItemKind::VARIABLE,
                Type::Deferred(_) => unreachable!(),
            }
        }
        SymbolKind::Namespace => CompletionItemKind::MODULE,
        // Core exposes extern names as terminal type symbols even though it does
        // not yet attach a `TypeId` to them.
        SymbolKind::ExternType(_) => CompletionItemKind::CLASS,
    }
}

fn completion_item(label: String, kind: CompletionItemKind, module_suffix: bool) -> CompletionItem {
    let (label, insert_text) = if kind == CompletionItemKind::MODULE {
        let insert_text = if module_suffix {
            format!("{label}::")
        } else {
            label.clone()
        };
        (format!("{label}::"), Some(insert_text))
    } else {
        (label, None)
    };
    CompletionItem {
        label,
        kind: Some(kind),
        insert_text,
        ..Default::default()
    }
}

fn escaped_completion_bounds(state: &DocumentState, offset: usize) -> Option<(usize, usize)> {
    [offset.checked_sub(1), Some(offset)]
        .into_iter()
        .flatten()
        .filter(|&probe| probe >= state.script_start)
        .find_map(|probe| {
            let token = state.get_token_at_offset(probe)?;
            let start =
                crate::text::rel_to_abs_offset(token.span.start, state.script_start) as usize;
            match token.tok {
                ScriptToken::Id(ident) if ident.flags.is_escaped() => {
                    let end = crate::text::rel_to_abs_offset(token.span.end, state.script_start);
                    Some((start, end as usize))
                }
                // Invalid-token recovery can consume text after a bare prefix.
                ScriptToken::Invalid(_)
                    if offset == start + ESCAPE_PREFIX.len()
                        && state.text.get(start..offset) == Some(ESCAPE_PREFIX) =>
                {
                    Some((start, offset))
                }
                _ => None,
            }
        })
}

fn completion_edit_range(text: &str, start: usize, end: usize) -> Range {
    let mut cursor = crate::text::PositionCursor::new(text);
    Range::new(cursor.position_at(start), cursor.position_at(end))
}

fn set_completion_edit(item: &mut CompletionItem, range: Range) {
    // Replace only the prefix. A matching qualifier before `::` or `.`
    // can otherwise cause the client to treat insertion as a no-op.
    let new_text = item
        .insert_text
        .clone()
        .unwrap_or_else(|| item.label.clone());
    item.text_edit = Some(CompletionTextEdit::Edit(TextEdit::new(range, new_text)));
}

fn is_intrinsic_namespace(compiler: &ScriptCompiler, sym: &Symbol) -> bool {
    matches!(sym.kind, SymbolKind::Namespace)
        && matches!(
            sym.associated_scope,
            Some(scopes_concepts::AssociatedScopeKind::Scope(scope_id))
                if compiler.scopes[scope_id].scope.is_intrinsic
        )
}

fn symbol_completion_item(
    compiler: &ScriptCompiler,
    sym: &Symbol,
    label: String,
    module_suffix: bool,
    call_completion: bool,
    snippet_support: bool,
) -> CompletionItem {
    let kind = symbol_completion_kind(compiler, sym);
    let mut item = completion_item(
        label,
        kind,
        module_suffix && !is_intrinsic_namespace(compiler, sym),
    );
    if let Some(func) = callable_func(compiler, sym) {
        let signature = signature_label(&item.label, &builtin_params(func));
        let doc = Document::func_docs(func.builtin_kind);
        item.documentation = Some(Documentation::MarkupContent(MarkupContent {
            kind: MarkupKind::Markdown,
            value: doc.compose_description(),
        }));
        item.detail = Some(signature);
        item.insert_text = Some(if call_completion {
            if snippet_support {
                item.insert_text_format = Some(InsertTextFormat::SNIPPET);
                format!("{}($0)", item.label)
            } else {
                format!("{}()", item.label)
            }
        } else {
            item.label.clone()
        });
        item.label.push_str("(..)");
    }
    item
}

fn follows_directive_hash(state: &DocumentState, name_start: usize) -> bool {
    let Some(relative_start) = name_start.checked_sub(state.script_start) else {
        return false;
    };
    let name_index = state
        .tokens
        .partition_point(|token| (token.span.start as usize) < relative_start);
    state.tokens[..name_index]
        .iter()
        .rfind(|token| token.tok != ScriptToken::EOF)
        .is_some_and(|token| {
            token.tok == ScriptToken::HashSymbol && token.span.end as usize <= relative_start
        })
}

fn has_following_arguments(state: &DocumentState, name_end: usize) -> bool {
    let relative_end = crate::text::abs_to_rel_offset(name_end as u32, state.script_start);
    let next_index = state
        .tokens
        .partition_point(|token| token.span.start < relative_end);
    state
        .tokens
        .get(next_index)
        .is_some_and(|token| token.tok == ScriptToken::OParen)
}

fn directive_completion_item(
    id: InternedIdUTF8,
    name: &str,
    has_arguments: bool,
    snippet_support: bool,
) -> Option<CompletionItem> {
    let schema = DirectivePreprocessSchema::try_from_interned_id(id);
    if schema.is_none() && DirectiveUnparameterized::try_from_interned_str(id).is_none() {
        return None;
    }

    let mut item = completion_item(name.to_string(), CompletionItemKind::KEYWORD, false);
    item.filter_text = Some(name.to_string());
    item.insert_text = Some(name.to_string());
    let mut signature = format!("#{name}");
    if let Some(schema) = schema.filter(|schema| schema.arg_layout.arg_len() > 0) {
        let params = directive_params(schema);
        signature = signature_label(&signature, &params);
        item.label.push_str("(..)");
        item.kind = Some(CompletionItemKind::FUNCTION);
        if !has_arguments {
            let args: Vec<_> = (0..params.len())
                .map(|index| {
                    let default = match (schema.kind, index) {
                        (DirectivePreprocessSchemaKind::MaxNumericBits, 0) => {
                            compilation::DEFAULT_MAX_NUMERIC_BITS.to_string()
                        }
                        _ => String::new(),
                    };
                    if snippet_support {
                        format!("${{{}:{default}}}", index + 1)
                    } else {
                        default
                    }
                })
                .collect();
            let args = args.join(", ");
            item.insert_text = Some(if snippet_support {
                item.insert_text_format = Some(InsertTextFormat::SNIPPET);
                format!("{name}({args})$0")
            } else {
                format!("{name}({args})")
            });
        }
    }
    item.detail = Some(signature);
    item.documentation = Document::directive_docs(id).map(|doc| {
        Documentation::MarkupContent(MarkupContent {
            kind: MarkupKind::Markdown,
            value: doc.compose_description(),
        })
    });
    Some(item)
}

fn completion_context(
    state: &DocumentState,
    byte_off: usize,
) -> (scopes_concepts::ScopeType, bool) {
    use lang::keywords::Keyword;

    let relative_offset = byte_off.saturating_sub(state.script_start) as u32;
    let mut section = scopes_concepts::ScopeType::Neutral;
    let mut bracket_depth = 0usize;
    for (index, token) in state.tokens.iter().enumerate() {
        if token.span.start >= relative_offset {
            break;
        }
        match token.tok {
            ScriptToken::Keyword(keyword)
                if matches!(keyword, Keyword::Front | Keyword::Nest | Keyword::Complex)
                    && state.tokens.get(index + 1).is_some_and(|next| {
                        next.span.start < relative_offset
                            && matches!(next.tok, ScriptToken::SlimArrow)
                    }) =>
            {
                section = match keyword {
                    Keyword::Front => scopes_concepts::ScopeType::Front,
                    Keyword::Nest => scopes_concepts::ScopeType::Nest,
                    Keyword::Complex => scopes_concepts::ScopeType::Complex,
                    _ => unreachable!(),
                };
            }
            ScriptToken::OBracket => bracket_depth += 1,
            ScriptToken::CBracket => bracket_depth = bracket_depth.saturating_sub(1),
            _ => {}
        }
    }
    (section, bracket_depth > 0)
}

/// Collects symbols owned by `mod_id`'s qualified namespace.
///
/// The injected core scope is not part of a user module's qualified namespace.
/// Implicit identifiers come from the registry and must not be offered here.
fn reachable_module_symbols(compiler: &ScriptCompiler, mod_id: ModuleId) -> Vec<SymbolId> {
    let mut symbols = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for scope_id in &compiler.mods[mod_id].scopes {
        if compiler.scopes[*scope_id].scope.scope_type == scopes_concepts::ScopeType::Core {
            continue;
        }
        for (_, sym_id) in compiler.scopes[*scope_id].scope.table.iter_interned() {
            if seen.insert(sym_id) {
                symbols.push(sym_id);
            }
        }
    }
    symbols
}

/// Resolves a visible symbol by interned name from the main module and returns its
/// namespace scope when the symbol carries one.
///
/// Used by static-access completion so `i32::` finds the built-in type's namespace
/// even though built-in types are not modules.
fn namespace_scope_of_visible_symbol(
    compiler: &ScriptCompiler,
    name_id: InternedIdUTF8,
) -> Option<ScopeId> {
    for scope_type in [
        scopes_concepts::ScopeType::Front,
        scopes_concepts::ScopeType::Neutral,
    ] {
        let Some(found) = scopes::find_sym_id(
            compiler,
            scopes_concepts::AssociatedScopeKind::Module(ModuleId::new(0)),
            name_id,
            scope_type,
            scopes_concepts::ScopeLookupPattern::NoRestrictions,
            scopes_concepts::ScopeLookupPreferenceFlags::none(),
        ) else {
            continue;
        };
        let sym = &compiler.syms[found.found_sym_id];
        if let Some(scopes_concepts::AssociatedScopeKind::Scope(scope_id)) = sym.associated_scope {
            return Some(scope_id);
        }
    }
    None
}

/// Resolves a compiler-provided namespace by name. Intrinsic namespaces such as
/// `JAVA::types::java` are not reachable from the ordinary module scope tables,
/// but they are valid inside override configuration paths.
fn namespace_scope_of_intrinsic_symbol(
    compiler: &ScriptCompiler,
    name_id: InternedIdUTF8,
) -> Option<ScopeId> {
    compiler.syms.items.iter().find_map(|sym| {
        if sym.name_id != name_id || !matches!(sym.kind, SymbolKind::Namespace) {
            return None;
        }
        let Some(scopes_concepts::AssociatedScopeKind::Scope(scope_id)) = sym.associated_scope
        else {
            return None;
        };
        compiler.scopes[scope_id]
            .scope
            .is_intrinsic
            .then_some(scope_id)
    })
}

/// Extracts every namespace segment before the completion prefix from lexer
/// tokens. Walking tokens keeps comments and whitespace out of the path while
/// retaining the full `a::b::` chain instead of only the nearest identifier.
fn static_access_target_path(
    state: &DocumentState,
    prefix_start: usize,
) -> Option<Vec<InternedIdUTF8>> {
    let relative_start = prefix_start.checked_sub(state.script_start)? as u32;
    let end = state
        .tokens
        .partition_point(|token| token.span.end <= relative_start);
    let mut tokens = state.tokens[..end]
        .iter()
        .rev()
        .skip_while(|token| token.tok == ScriptToken::EOF);
    if tokens.next()?.tok != ScriptToken::StaticAccess {
        return None;
    }

    let mut reversed = Vec::new();
    while let Some(token) = tokens.next() {
        let ScriptToken::Id(ident) = token.tok else {
            break;
        };
        reversed.push(ident.name_id);
        if tokens
            .next()
            .is_none_or(|token| token.tok != ScriptToken::StaticAccess)
        {
            break;
        }
    }

    reversed.reverse();
    Some(reversed)
}

fn module_symbol_for_completion(
    compiler: &ScriptCompiler,
    mod_id: ModuleId,
    name_id: InternedIdUTF8,
) -> Option<SymbolId> {
    if mod_id == ModuleId::new(0) {
        return [
            scopes_concepts::ScopeType::Front,
            scopes_concepts::ScopeType::Neutral,
        ]
        .into_iter()
        .find_map(|scope_type| {
            scopes::find_sym_id(
                compiler,
                scopes_concepts::AssociatedScopeKind::Module(mod_id),
                name_id,
                scope_type,
                scopes_concepts::ScopeLookupPattern::NamespaceOnly,
                scopes_concepts::ScopeLookupPreferenceFlags::none(),
            )
            .map(|found| found.found_sym_id)
        });
    }

    compiler.mods[mod_id]
        .exports
        .iter()
        .copied()
        .find(|sym_id| compiler.syms[*sym_id].name_id == name_id)
}

fn resolve_completion_namespace_path(
    compiler: &ScriptCompiler,
    path: &[InternedIdUTF8],
    allow_intrinsic_root: bool,
) -> Option<AssociatedScopeKind> {
    let (&head, tail) = path.split_first()?;
    let mut cursor = if let Some(mod_id) = crate::state::visible_module(compiler, head) {
        AssociatedScopeKind::Module(mod_id)
    } else {
        let scope_id = namespace_scope_of_visible_symbol(compiler, head).or_else(|| {
            allow_intrinsic_root
                .then(|| namespace_scope_of_intrinsic_symbol(compiler, head))
                .flatten()
        })?;
        AssociatedScopeKind::Scope(scope_id)
    };

    for &name_id in tail {
        let sym_id = match cursor {
            AssociatedScopeKind::Module(mod_id) => {
                module_symbol_for_completion(compiler, mod_id, name_id)?
            }
            AssociatedScopeKind::Scope(scope_id) => scopes::find_sym_id(
                compiler,
                scopes_concepts::AssociatedScopeKind::Scope(scope_id),
                name_id,
                scopes_concepts::ScopeType::Complex,
                scopes_concepts::ScopeLookupPattern::NamespaceOnly,
                scopes_concepts::ScopeLookupPreferenceFlags::none(),
            )
            .map(|found| found.found_sym_id)?,
        };
        cursor = compiler.syms[sym_id].associated_scope?;
    }

    Some(cursor)
}

// An unfinished call may have no AST node. Use the completion lookup for its
// callee, which still has lexer tokens and the analyzed document's scopes.
pub(crate) fn lookup_unfinished_callee(
    state: &DocumentState,
    compiler: &ScriptCompiler,
    name_id: InternedIdUTF8,
    offset: usize,
    preceding_token: Option<ScriptToken>,
) -> Option<SymbolId> {
    match preceding_token {
        Some(ScriptToken::StaticAccess) => {
            let path = static_access_target_path(state, offset)?;
            match resolve_completion_namespace_path(compiler, &path, false)? {
                AssociatedScopeKind::Module(mod_id) => {
                    module_symbol_for_completion(compiler, mod_id, name_id)
                }
                AssociatedScopeKind::Scope(scope_id) => compiler.scopes[scope_id]
                    .scope
                    .table
                    .iter_interned()
                    .find_map(|(id, sym_id)| (id == name_id).then_some(sym_id)),
            }
        }
        Some(ScriptToken::Dot) => None,
        _ => {
            let (section, _) = completion_context(state, offset);
            scopes::find_sym_id(
                compiler,
                scopes_concepts::AssociatedScopeKind::Module(ModuleId::new(0)),
                name_id,
                section,
                scopes_concepts::ScopeLookupPattern::NoRestrictions,
                scopes_concepts::ScopeLookupPreferenceFlags::none(),
            )
            .map(|found| found.found_sym_id)
        }
    }
}

pub(crate) struct ConfigCompletionCandidate {
    pub(crate) open: u32,
    pub(crate) name_start: u32,
    pub(crate) type_id: Option<TypeId>,
    pub(crate) scope_id: Option<ScopeId>,
    pub(crate) is_root: bool,
    pub(crate) configured_options: Vec<InternedIdUTF8>,
    pub(crate) configured_members: Vec<InternedIdUTF8>,
}

fn config_namespace_scope_id(
    state: &DocumentState,
    compiler: &ScriptCompiler,
    name_span: SourceSpan,
) -> Option<ScopeId> {
    let start = state
        .symbol_map
        .partition_point(|(span, _)| span.start < name_span.start);
    state.symbol_map[start..]
        .iter()
        .take_while(|(span, _)| span.start == name_span.start)
        .find_map(|(span, entity)| {
            let SemanticEntity::Symbol(sym_id) = entity else {
                return None;
            };
            let sym = &compiler.syms[*sym_id];
            if *span != name_span || !matches!(sym.kind, SymbolKind::Namespace) {
                return None;
            }
            match sym.associated_scope {
                Some(AssociatedScopeKind::Scope(scope_id)) => Some(scope_id),
                _ => None,
            }
        })
}

/// Map config delimiters to their closing brace. Shorthand arrows share their
/// enclosing block's close; child braces still establish their own scope.
/// Lexer tokens exclude delimiters inside strings and comments.
fn config_delimiter_pairs(state: &DocumentState) -> HashMap<u32, u32> {
    let mut stack = Vec::new();
    let mut pairs = HashMap::new();

    for token in &state.tokens {
        match token.tok {
            ScriptToken::OCurlyBracket | ScriptToken::NotSlimArrow => {
                stack.push((token.span.start, token.tok));
            }
            ScriptToken::CCurlyBracket => {
                while let Some((open, delimiter)) = stack.pop() {
                    pairs.insert(open, token.span.start);
                    if delimiter == ScriptToken::OCurlyBracket {
                        break;
                    }
                }
            }
            _ => {}
        }
    }

    pairs
}

fn config_block_open_at(
    state: &DocumentState,
    pairs: &HashMap<u32, u32>,
    name_end: u32,
    cursor: u32,
) -> Option<u32> {
    // The delimiter immediately follows the name in the lexer stream, including
    // when comments or whitespace intervene. Do not borrow a later child's brace.
    let from = state
        .tokens
        .partition_point(|token| token.span.start < name_end);
    let delimiter = state.tokens.get(from)?;
    let open = delimiter.span.start;
    if !matches!(
        delimiter.tok,
        ScriptToken::OCurlyBracket | ScriptToken::NotSlimArrow
    ) {
        return None;
    }
    // With no closing token, the block also contains the cursor at EOF.
    (open <= cursor && pairs.get(&open).is_none_or(|&close| cursor < close)).then_some(open)
}

fn config_type_info(
    compiler: &ScriptCompiler,
    mut type_id: TypeId,
) -> Option<(Vec<(InternedIdUTF8, CompletionItemKind)>, ConfigSchemaKind)> {
    for _ in 0..chrn_utils::MAX_LOOPS {
        match &compiler.types[type_id].ty {
            Type::Struct(struct_def) => {
                let members = struct_def
                    .fields
                    .iter()
                    .map(|memb_id| {
                        (
                            compiler.get_field(*memb_id).name_id,
                            CompletionItemKind::FIELD,
                        )
                    })
                    .collect();
                return Some((members, ConfigSchemaKind::Struct));
            }
            Type::Enum(enum_def) => {
                let members = enum_def
                    .variants
                    .iter()
                    .map(|memb_id| {
                        (
                            compiler.get_variant(*memb_id).name_id,
                            CompletionItemKind::ENUM_MEMBER,
                        )
                    })
                    .collect();
                return Some((members, ConfigSchemaKind::Enum));
            }
            Type::TypeDef(type_def) => type_id = type_def.type_id,
            Type::Deferred(inner) => type_id = *inner,
            Type::BuiltinTypeInfo(_)
            | Type::Func(_)
            | Type::Alias(_)
            | Type::Boundaries(_)
            | Type::Unknown => return None,
        }
    }

    None
}

fn configured_option_names(
    compiler: &ScriptCompiler,
    option_ids: &[ImplMemberId],
) -> Vec<InternedIdUTF8> {
    option_ids
        .iter()
        .filter_map(|memb_id| match &compiler.impl_membs[*memb_id] {
            ImplMemberKind::OptAssignmentRoot(option) => Some(option.name_id),
            ImplMemberKind::OptAssignmentMember(option) => Some(option.name_id),
            //TODO: `MultiTypeAssignment` assigns types, not config options, and is
            //unfinished in core.
            ImplMemberKind::ConfigMember(_)
            | ImplMemberKind::MultiTypeAssignment(_)
            | ImplMemberKind::Unknown { .. } => None,
        })
        .collect()
}

fn config_member_type_id(
    member: &compilation::semantic::hir::hir_impls::ConfigMember,
) -> Option<TypeId> {
    match &member.meta {
        ConfigMemberMetadataKind::Complex(meta) => meta.linked_memb_type_id,
        ConfigMemberMetadataKind::Override(_) => None,
    }
}

fn config_root_type_id(compiler: &ScriptCompiler, cfg_root: &ConfigRoot) -> Option<TypeId> {
    cfg_root
        .linked_sym_id
        .map(|sym_id| compiler.extract_type_id(sym_id))
}

fn config_candidate_for_member(
    compiler: &ScriptCompiler,
    memb_id: TaggedId<ImplMemberId, ConfigMemberTag>,
    state: &DocumentState,
    pairs: &HashMap<u32, u32>,
    cursor: u32,
    candidates: &mut Vec<ConfigCompletionCandidate>,
) {
    let member = compiler.get_cfg_member(memb_id);

    if let Some(open) = config_block_open_at(state, pairs, member.common.name_span.end, cursor) {
        let configured_members = member
            .cfg_members
            .iter()
            .map(|child_id| compiler.get_cfg_member(*child_id).common.name_id)
            .collect();

        candidates.push(ConfigCompletionCandidate {
            open,
            name_start: member.common.name_span.start,
            type_id: config_member_type_id(member),
            scope_id: config_namespace_scope_id(state, compiler, member.common.name_span),
            is_root: false,
            configured_options: configured_option_names(compiler, &member.stmts),
            configured_members,
        });
    }

    for &child_id in &member.cfg_members {
        config_candidate_for_member(compiler, child_id, state, pairs, cursor, candidates);
    }
}

/// The source span of the name a config block is written under.
///
/// A root names a path (`mod::Type`), so its span runs from the first segment to the
/// last; a member names a single identifier.  `None` only for an empty root path,
/// which a parse error can leave behind.
fn cfg_kind_name_span(kind: &AbstractConfigKind) -> Option<SourceSpan> {
    match kind {
        AbstractConfigKind::Root(path, _) => {
            let first = path.first()?;
            let last = path.last()?;
            Some(SourceSpan::new(
                first.span.region_id,
                first.span.start,
                last.span.end,
            ))
        }
        AbstractConfigKind::Member(sp_name_id, _) => Some(sp_name_id.span),
    }
}

fn cursor_in_override_config(
    state: &DocumentState,
    compiler: &ScriptCompiler,
    byte_off: usize,
) -> bool {
    let Some(ast) = state.asts.first().and_then(Option::as_ref) else {
        return false;
    };
    let Some(main_units) = state.compilation_syms.first().and_then(Option::as_ref) else {
        return false;
    };
    let pairs = config_delimiter_pairs(state);
    let relative_cursor = byte_off.saturating_sub(state.script_start) as u32;

    fn contains_override(
        cfg: &compilation::parser::ast::ast_concepts::AbstractConfig,
        state: &DocumentState,
        pairs: &HashMap<u32, u32>,
        relative_cursor: u32,
    ) -> bool {
        let Some(name_span) = cfg_kind_name_span(&cfg.kind) else {
            return false;
        };
        if config_block_open_at(state, pairs, name_span.end, relative_cursor).is_none() {
            return false;
        }

        let is_override = matches!(
            &cfg.kind,
            AbstractConfigKind::Root(_, ConfigRootMetadataKind::Override)
                | AbstractConfigKind::Member(
                    _,
                    compilation::parser::ast::ast_concepts::AstConfigMemberMetadataKind::Override(
                        _,
                    ),
                )
        );
        is_override
            || cfg
                .cfg_members
                .iter()
                .any(|child| contains_override(child, state, pairs, relative_cursor))
    }

    main_units.iter().any(|unit| {
        let compilation::semantic::compilation_unit::CompilationUnit::ConfigRoot(impl_id) = unit
        else {
            return false;
        };
        let Some(ast_id) = compiler.impls[impl_id.inner()].ast_id else {
            return false;
        };
        contains_override(ast.get_cfg_root(ast_id), state, &pairs, relative_cursor)
    })
}

fn config_completion_candidate(
    state: &DocumentState,
    compiler: &ScriptCompiler,
    byte_off: usize,
) -> Option<ConfigCompletionCandidate> {
    let pairs = config_delimiter_pairs(state);
    let relative_cursor = byte_off.saturating_sub(state.script_start) as u32;
    let ast = state.asts.first()?.as_ref()?;
    let main_units = state.compilation_syms.first()?.as_ref()?;
    let mut candidates = Vec::new();

    for unit in main_units {
        let compilation::semantic::compilation_unit::CompilationUnit::ConfigRoot(impl_id) = unit
        else {
            continue;
        };
        let impl_hir = &compiler.impls[impl_id.inner()];
        if impl_hir.scope_origin != scopes_concepts::ScopeType::Complex {
            continue;
        }

        let cfg_root = compiler.get_cfg_root(*impl_id);
        let Some(ast_id) = impl_hir.ast_id else {
            continue;
        };
        let kind = &ast.get_cfg_root(ast_id).kind;
        let AbstractConfigKind::Root(_, root_meta) = kind else {
            continue;
        };
        let Some(root_name_span) = cfg_kind_name_span(kind) else {
            continue;
        };
        let Some(open) = config_block_open_at(state, &pairs, root_name_span.end, relative_cursor)
        else {
            continue;
        };

        candidates.push(ConfigCompletionCandidate {
            open,
            name_start: root_name_span.start,
            type_id: matches!(root_meta, ConfigRootMetadataKind::Complex)
                .then(|| config_root_type_id(compiler, cfg_root))
                .flatten(),
            scope_id: matches!(root_meta, ConfigRootMetadataKind::Override)
                .then(|| {
                    cfg_root.linked_sym_id.and_then(|sym_id| {
                        match compiler.syms[sym_id].associated_scope {
                            Some(scopes_concepts::AssociatedScopeKind::Scope(scope_id)) => {
                                Some(scope_id)
                            }
                            _ => None,
                        }
                    })
                })
                .flatten(),
            is_root: true,
            configured_options: configured_option_names(compiler, &cfg_root.stmts),
            configured_members: cfg_root
                .common
                .cfg_membs
                .iter()
                .map(|memb_id| compiler.get_cfg_member(*memb_id).common.name_id)
                .collect(),
        });

        for &memb_id in &cfg_root.common.cfg_membs {
            config_candidate_for_member(
                compiler,
                memb_id,
                state,
                &pairs,
                relative_cursor,
                &mut candidates,
            );
        }
    }

    candidates
        .into_iter()
        .max_by_key(|candidate| (candidate.open, candidate.name_start))
}

fn completion_follows_override(state: &DocumentState, prefix_start: usize) -> bool {
    let relative_start = prefix_start.saturating_sub(state.script_start) as u32;
    let before_prefix = state
        .tokens
        .partition_point(|token| token.span.end <= relative_start);
    let previous = state.tokens[..before_prefix]
        .iter()
        .rfind(|token| !matches!(token.tok, ScriptToken::EOF));

    previous.is_some_and(|token| {
        matches!(
            token.tok,
            ScriptToken::Keyword(lang::keywords::Keyword::Override)
        )
    })
}

/// Extracts the active intrinsic namespace path at a config-member position.
///
/// Use tokens instead of resolved config HIR because an incomplete member at the
/// cursor can prevent core from retaining the surrounding override config. Both
/// braces and shorthand arrows establish config nesting, so this handles paths at
/// any depth, such as `override JAVA { t` and `override JAVA=>types=>j`.
fn override_config_namespace_path(
    state: &DocumentState,
    prefix_start: usize,
) -> Option<Vec<InternedIdUTF8>> {
    let relative_start = prefix_start.saturating_sub(state.script_start) as u32;
    let before_prefix = state
        .tokens
        .partition_point(|token| token.span.end <= relative_start);
    let tokens = &state.tokens[..before_prefix];
    let mut active_delimiters = Vec::new();

    for (index, token) in tokens.iter().enumerate() {
        match token.tok {
            ScriptToken::OCurlyBracket | ScriptToken::NotSlimArrow => {
                active_delimiters.push(index);
            }
            ScriptToken::CCurlyBracket => {
                while let Some(open) = active_delimiters.pop() {
                    if matches!(tokens[open].tok, ScriptToken::OCurlyBracket) {
                        break;
                    }
                }
            }
            _ => {}
        }
    }

    let previous = tokens
        .iter()
        .rposition(|token| !matches!(token.tok, ScriptToken::EOF))?;
    if active_delimiters.last().copied() != Some(previous) {
        return None;
    }

    let root = active_delimiters.iter().rposition(|&open| {
        open >= 2
            && matches!(tokens[open - 1].tok, ScriptToken::Id(_))
            && matches!(
                tokens[open - 2].tok,
                ScriptToken::Keyword(lang::keywords::Keyword::Override)
            )
    })?;

    active_delimiters[root..]
        .iter()
        .map(|&open| match tokens.get(open.checked_sub(1)?)?.tok {
            ScriptToken::Id(ident) => Some(ident.name_id),
            _ => None,
        })
        .collect()
}

fn resolve_intrinsic_config_namespace_path(
    compiler: &ScriptCompiler,
    path: &[InternedIdUTF8],
) -> Option<ScopeId> {
    let (&root, tail) = path.split_first()?;
    let mut scope_id = namespace_scope_of_intrinsic_symbol(compiler, root)?;

    for &name_id in tail {
        let sym_id = scopes::find_sym_id(
            compiler,
            scopes_concepts::AssociatedScopeKind::Scope(scope_id),
            name_id,
            scopes_concepts::ScopeType::Complex,
            scopes_concepts::ScopeLookupPattern::NamespaceOnly,
            scopes_concepts::ScopeLookupPreferenceFlags::none(),
        )?
        .found_sym_id;
        let AssociatedScopeKind::Scope(next_scope_id) = compiler.syms[sym_id].associated_scope?
        else {
            return None;
        };
        scope_id = next_scope_id;
    }

    Some(scope_id)
}

fn override_root_completion_items(
    state: &DocumentState,
    compiler: &ScriptCompiler,
    prefix: &str,
) -> Vec<CompletionItem> {
    let roots: Vec<_> = if let Some(scope_id) = compiler.intrinsic_registry.complex_scope_id {
        compiler.scopes[scope_id]
            .scope
            .table
            .iter_interned()
            .map(|(_, sym_id)| compiler.syms[sym_id].name_id)
            .collect()
    } else {
        // An unfinished `override ` has no resolved config root, so core has not
        // materialized its intrinsic scope yet. These names are stable interner
        // preloads and are the roots core will install once the target parses.
        vec![
            chrn_utils::intern::INTERNED_JAVA_UPPER.into_tagged::<UTF8Tag>(),
            chrn_utils::intern::INTERNED_RUST_UPPER.into_tagged::<UTF8Tag>(),
        ]
    };

    roots
        .into_iter()
        .filter_map(|name_id| {
            let name = state.interner.extract_utf8_str(name_id);
            (prefix.is_empty() || name.starts_with(prefix))
                .then(|| completion_item(name.to_string(), CompletionItemKind::MODULE, false))
        })
        .collect()
}

pub(crate) fn config_completion_items(
    state: &DocumentState,
    compiler: &ScriptCompiler,
    candidate: ConfigCompletionCandidate,
    prefix: &str,
    module_suffix: bool,
) -> Vec<CompletionItem> {
    if let Some(scope_id) = candidate.scope_id {
        return compiler.scopes[scope_id]
            .scope
            .table
            .iter_interned()
            .filter_map(|(_, sym_id)| {
                let sym = &compiler.syms[sym_id];
                let name = state.interner.extract_utf8_str(sym.name_id);
                (prefix.is_empty() || name.starts_with(prefix)).then(|| {
                    completion_item(
                        name.to_string(),
                        symbol_completion_kind(compiler, sym),
                        module_suffix && !is_intrinsic_namespace(compiler, sym),
                    )
                })
            })
            .collect();
    }

    let (members, root_schema_kind) = match candidate.type_id {
        Some(type_id) => match config_type_info(compiler, type_id) {
            Some(info) => info,
            None if !candidate.is_root => (Vec::new(), ConfigSchemaKind::Member),
            None => return Vec::new(),
        },
        None if !candidate.is_root => (Vec::new(), ConfigSchemaKind::Member),
        None => return Vec::new(),
    };

    let schema_kind = if candidate.is_root {
        root_schema_kind
    } else {
        ConfigSchemaKind::Member
    };
    let configured_members = candidate.configured_members;
    let configured_options = candidate.configured_options;
    let mut items = Vec::new();

    for (name_id, kind) in members {
        if configured_members.contains(&name_id) {
            continue;
        }
        let name = state.interner.extract_utf8_str(name_id);
        if prefix.is_empty() || name.starts_with(prefix) {
            items.push(CompletionItem {
                label: name.to_string(),
                kind: Some(kind),
                ..Default::default()
            });
        }
    }

    for option in get_cfg_schema(schema_kind).opt_schema {
        if configured_options.contains(&option.kind.name_id()) {
            continue;
        }
        let name = state.interner.extract_utf8_str(option.kind.name_id());
        if prefix.is_empty() || name.starts_with(prefix) {
            items.push(CompletionItem {
                label: format!("{name} ="),
                kind: Some(CompletionItemKind::PROPERTY),
                insert_text: Some(format!("{name} = ")),
                ..Default::default()
            });
        }
    }

    items
}

/// Accumulates semantic tokens in the delta encoding the LSP protocol requires:
/// each token's position is expressed relative to the previously emitted one.
///
/// Owning the running `(prev_line, prev_start, first)` state here keeps it out of
/// the emit loop, which previously passed all three plus the output vector as
/// `&mut` arguments to a seven-parameter helper on every push.
#[derive(Default)]
struct DeltaTokens {
    tokens: Vec<SemanticToken>,
    prev_line: u32,
    prev_start: u32,
}

impl DeltaTokens {
    /// Emit nonempty single-line tokens in the negotiated UTF-16 position units.
    fn push_span(
        &mut self,
        text: &str,
        start: usize,
        end: usize,
        cursor: &mut crate::text::PositionCursor<'_>,
        token_type: u32,
    ) {
        let mut offset = start;
        for line in crate::text::split_lines(&text[start..end]) {
            let content = crate::text::line_content(line);
            if !content.is_empty() {
                let position = cursor.position_at(offset);
                self.push(position, content.encode_utf16().count() as u32, token_type);
            }
            offset += line.len();
        }
    }

    /// Appends a token at `start_pos`, delta-encoded against the previous one.
    ///
    /// `start_pos` must not precede the previously pushed token.
    fn push(&mut self, start_pos: Position, length: u32, token_type: u32) {
        let delta_line = start_pos.line - self.prev_line;
        let delta_start = if delta_line == 0 {
            start_pos.character - self.prev_start
        } else {
            start_pos.character
        };
        self.prev_line = start_pos.line;
        self.prev_start = start_pos.character;
        self.tokens.push(SemanticToken {
            delta_line,
            delta_start,
            length,
            token_type,
            token_modifiers_bitset: 0,
        });
    }
}

/// Maps a token to a semantic token type index, used to colour-highlight identifiers.
///
/// Returns `None` for identifiers that should not receive semantic highlighting
/// (e.g., unresolved names when no entity is found and the next token is not `(`)
/// so the client falls back to syntactic colouring.
///
/// # Parameters
/// * `compiler`      — Needed to inspect symbol and type information.
/// * `entity`        — The [`SemanticEntity`] at the token offset, if any.
/// * `id`            — The raw interned ID of the identifier token.
/// * `next_is_paren` — Whether the next token is `(`, indicating a call expression.
fn classify_id_token(
    compiler: &ScriptCompiler,
    entity: Option<&SemanticEntity>,
    id: u32,
    next_is_paren: bool,
) -> Option<u32> {
    if let Some(entity) = entity {
        match entity {
            SemanticEntity::Symbol(sym_id) => {
                let sym = &compiler.syms[*sym_id];
                match sym.kind {
                    SymbolKind::Type(tid) => {
                        let ty = &compiler.types[tid].ty;
                        match ty {
                            Type::BuiltinTypeInfo(_)
                            | Type::TypeDef(_)
                            | Type::Struct(_)
                            | Type::Enum(_) => {
                                return Some(SemanticTokenType::Type.as_u32());
                            }
                            Type::Alias(_) => {
                                return Some(SemanticTokenType::Function.as_u32());
                            }
                            Type::Func(func_def) => {
                                return Some(match func_def.builtin_kind.form() {
                                    FuncForm::Call => SemanticTokenType::Function.as_u32(),
                                    FuncForm::Predicate => SemanticTokenType::String.as_u32(),
                                });
                            }
                            Type::Unknown | Type::Boundaries(_) | Type::Deferred(_) => {
                                return Some(SemanticTokenType::Type.as_u32());
                            }
                        }
                    }
                    SymbolKind::Variable(_) => {
                        if next_is_paren {
                            return Some(SemanticTokenType::Function.as_u32());
                        }
                        return Some(SemanticTokenType::Variable.as_u32());
                    }
                    SymbolKind::Namespace => return Some(SemanticTokenType::Keyword.as_u32()),
                    SymbolKind::ExternType(_) => {
                        return Some(SemanticTokenType::Type.as_u32());
                    }
                }
            }
            SemanticEntity::Field { .. }
            | SemanticEntity::Variant { .. }
            | SemanticEntity::ConfigMember { .. }
            | SemanticEntity::ConfigOption { .. } => {
                return Some(SemanticTokenType::Property.as_u32());
            }
            SemanticEntity::Module(_) => return Some(SemanticTokenType::Keyword.as_u32()),
            SemanticEntity::Local { .. } => return Some(SemanticTokenType::Variable.as_u32()),
        }
    }

    if ChBuiltinTypeKind::try_from_interned_id(InternedId::new(id)).is_some() {
        return Some(SemanticTokenType::Type.as_u32());
    }

    if next_is_paren {
        return Some(SemanticTokenType::Function.as_u32());
    }

    None
}

#[tower_lsp::async_trait]
impl LanguageServer for Backend {
    async fn initialize(
        &self,
        params: tower_lsp::lsp_types::InitializeParams,
    ) -> jsonrpc::Result<tower_lsp::lsp_types::InitializeResult> {
        let text_document = params.capabilities.text_document;
        self.definition_link_support.store(
            text_document
                .as_ref()
                .and_then(|capabilities| capabilities.definition.as_ref()?.link_support)
                .unwrap_or(false),
            Ordering::Relaxed,
        );
        self.snippet_support.store(
            text_document
                .and_then(|text_document| text_document.completion)
                .and_then(|completion| completion.completion_item)
                .and_then(|item| item.snippet_support)
                .unwrap_or(false),
            Ordering::Relaxed,
        );
        let server_capabilities = tower_lsp::lsp_types::ServerCapabilities {
            text_document_sync: Some(tower_lsp::lsp_types::TextDocumentSyncCapability::Kind(
                tower_lsp::lsp_types::TextDocumentSyncKind::INCREMENTAL,
            )),
            hover_provider: Some(tower_lsp::lsp_types::HoverProviderCapability::Simple(true)),
            signature_help_provider: Some(tower_lsp::lsp_types::SignatureHelpOptions {
                trigger_characters: Some(vec!["(".into(), ",".into()]),
                retrigger_characters: Some(vec![")".into()]),
                ..Default::default()
            }),
            definition_provider: Some(tower_lsp::lsp_types::OneOf::Left(true)),
            rename_provider: Some(tower_lsp::lsp_types::OneOf::Left(true)),
            references_provider: Some(tower_lsp::lsp_types::OneOf::Left(true)),
            document_highlight_provider: Some(tower_lsp::lsp_types::OneOf::Left(true)),
            completion_provider: Some(tower_lsp::lsp_types::CompletionOptions {
                resolve_provider: Some(false),
                trigger_characters: Some(vec![
                    "@".to_string(),
                    "#".to_string(),
                    ".".to_string(),
                    ":".to_string(),
                    ">".to_string(),
                ]),
                ..Default::default()
            }),
            // advertise semantic tokens for full documents (keywords/strings/numbers)
            semantic_tokens_provider: Some(
                tower_lsp::lsp_types::SemanticTokensServerCapabilities::SemanticTokensOptions(
                    tower_lsp::lsp_types::SemanticTokensOptions {
                        legend: tower_lsp::lsp_types::SemanticTokensLegend {
                            token_types: SemanticTokenType::LEGEND.to_vec(),
                            token_modifiers: vec![],
                        },
                        range: None,
                        full: Some(tower_lsp::lsp_types::SemanticTokensFullOptions::Bool(true)),
                        ..Default::default()
                    },
                ),
            ),
            ..Default::default()
        };

        Ok(tower_lsp::lsp_types::InitializeResult {
            capabilities: server_capabilities,
            server_info: None,
        })
    }

    async fn initialized(&self, _: tower_lsp::lsp_types::InitializedParams) {}

    async fn shutdown(&self) -> jsonrpc::Result<()> {
        Ok(())
    }

    async fn did_open(&self, params: tower_lsp::lsp_types::DidOpenTextDocumentParams) {
        let uri = params.text_document.uri.to_string();
        self.docs
            .write()
            .insert(uri.clone(), Arc::new(params.text_document.text));
        self.invalidate_and_schedule(&uri, Duration::ZERO);
    }

    async fn did_save(&self, params: tower_lsp::lsp_types::DidSaveTextDocumentParams) {
        let uri = params.text_document.uri.to_string();
        {
            let mut docs = self.docs.write();
            let Some(current) = docs.get_mut(&uri) else {
                return;
            };
            if let Some(text) = params.text {
                *current = Arc::new(text);
            }
        }
        self.invalidate_and_schedule(&uri, Duration::ZERO);
    }

    async fn did_close(&self, params: tower_lsp::lsp_types::DidCloseTextDocumentParams) {
        let uri = params.text_document.uri;
        {
            let mut docs = self.docs.write();
            if docs.remove(uri.as_str()).is_none() {
                return;
            }
            // Keep removal serialized with task installation for open documents.
            self.pending_versions.write().remove(uri.as_str());
            if let Some(handle) = self.pending_tasks.write().remove(uri.as_str()) {
                handle.abort();
            }
        }
        self.invalidate_and_schedule(uri.as_str(), Duration::ZERO);
        let mut published = self.diags_cache.lock().await;
        if !self.docs.read().contains_key(uri.as_str()) {
            published.remove(uri.as_str());
            self.client.publish_diagnostics(uri, Vec::new(), None).await;
        }
    }

    async fn did_change(&self, params: tower_lsp::lsp_types::DidChangeTextDocumentParams) {
        let uri = params.text_document.uri;
        match self.apply_content_changes(uri.as_str(), params.content_changes) {
            Ok(true) => self.invalidate_and_schedule(uri.as_str(), Duration::from_millis(150)),
            Ok(false) => {}
            Err(error) => {
                self.client
                    .show_message(tower_lsp::lsp_types::MessageType::ERROR, error)
                    .await;
            }
        }
    }

    async fn hover(
        &self,
        params: tower_lsp::lsp_types::HoverParams,
    ) -> jsonrpc::Result<Option<tower_lsp::lsp_types::Hover>> {
        let uri = params.text_document_position_params.text_document.uri;
        let pos = params.text_document_position_params.position;
        let Some(state_arc) = self.get_state(&uri).await else {
            return Ok(None);
        };
        let state = match state_arc.try_read_for(STATE_LOCK_TIMEOUT) {
            Some(guard) => guard,
            None => return Ok(None),
        };
        Ok(crate::hover::compute_hover(&uri, pos, &state))
    }

    async fn signature_help(
        &self,
        params: tower_lsp::lsp_types::SignatureHelpParams,
    ) -> jsonrpc::Result<Option<tower_lsp::lsp_types::SignatureHelp>> {
        let uri = params.text_document_position_params.text_document.uri;
        let pos = params.text_document_position_params.position;
        let Some(state_arc) = self.get_state(&uri).await else {
            return Ok(None);
        };
        let Some(state) = state_arc.try_read_for(STATE_LOCK_TIMEOUT) else {
            return Ok(None);
        };
        Ok(crate::signature_help::compute_signature_help(&state, pos))
    }

    async fn rename(
        &self,
        params: tower_lsp::lsp_types::RenameParams,
    ) -> jsonrpc::Result<Option<tower_lsp::lsp_types::WorkspaceEdit>> {
        let uri = params.text_document_position.text_document.uri;
        let pos = params.text_document_position.position;
        let new_name = params.new_name;

        let Some(state_arc) = self.get_state(&uri).await else {
            return Ok(None);
        };

        self.preload_definition_file(&state_arc, &uri, pos).await;

        let edit = crate::rename::compute_rename(&uri, pos, new_name, &self.doc_cache);
        Ok(edit)
    }

    async fn references(
        &self,
        params: tower_lsp::lsp_types::ReferenceParams,
    ) -> jsonrpc::Result<Option<Vec<tower_lsp::lsp_types::Location>>> {
        let uri = params.text_document_position.text_document.uri;
        let pos = params.text_document_position.position;

        let Some(state_arc) = self.get_state(&uri).await else {
            return Ok(None);
        };

        self.preload_definition_file(&state_arc, &uri, pos).await;

        let refs = crate::references::compute_references(
            &uri,
            pos,
            &self.doc_cache,
            params.context.include_declaration,
        );
        Ok(refs)
    }

    async fn document_highlight(
        &self,
        params: tower_lsp::lsp_types::DocumentHighlightParams,
    ) -> jsonrpc::Result<Option<Vec<tower_lsp::lsp_types::DocumentHighlight>>> {
        let uri = params.text_document_position_params.text_document.uri;
        let position = params.text_document_position_params.position;
        let Some(state_arc) = self.get_state(&uri).await else {
            return Ok(None);
        };
        let Some(state) = state_arc.try_read_for(STATE_LOCK_TIMEOUT) else {
            return Ok(None);
        };
        Ok(crate::references::compute_document_highlights(
            position, &state,
        ))
    }

    async fn semantic_tokens_full(
        &self,
        params: tower_lsp::lsp_types::SemanticTokensParams,
    ) -> jsonrpc::Result<Option<tower_lsp::lsp_types::SemanticTokensResult>> {
        let uri = params.text_document.uri;
        let Some(state_arc) = self.get_state(&uri).await else {
            return Ok(None);
        };

        let Some(state) = state_arc.try_read_for(STATE_LOCK_TIMEOUT) else {
            return Ok(None);
        };
        let compiler = match &state.compiler {
            Some(c) => c,
            None => return Ok(None),
        };

        let toks_vec = &state.tokens;

        let mut out = DeltaTokens::default();

        // Interleave tokens and comment trivia in strictly increasing file order.
        //
        // The LSP semantic-tokens protocol uses delta encoding, which means every
        // token's position is expressed relative to the *previous* emitted token.
        // If we emitted all regular tokens first and all comment trivia second,
        // a comment on line 0 would be delta-encoded relative to a token on line 10,
        // producing a nonsensical result (saturating arithmetic would place it on
        // line 10 instead of line 0).  The client would then render the comment
        // at the wrong location.
        //
        // To work around this, we merge the two sources into a single file-order
        // pass using two index pointers.  At each step we pick whichever span
        // comes first in the source, skipping non-comment trivia (whitespace,
        // newlines, tabs) which carry no semantic meaning.
        //
        // Both token and trivia spans are relative to the region's `src_bytes`;
        // the comparison below therefore operates in that relative space.  When
        // emitting LSP positions, we add `script_start` to shift the offsets
        // back into the absolute file coordinate system the client expects.
        //
        // Because that merge yields non-decreasing offsets, a single
        // `PositionCursor` can convert them all in one pass over the document;
        // calling `offset_to_position` per token rescanned the whole file each
        // time, which is quadratic in the file size.
        let script_start = state.script_start;
        let mut cursor = crate::text::PositionCursor::new(&state.text);
        let mut tok_idx = 0;
        let mut triv_idx = 0;

        loop {
            let emit_comment = triv_idx < state.trivia.len()
                && (tok_idx >= toks_vec.len()
                    || state.trivia[triv_idx].span.start <= toks_vec[tok_idx].span.start);

            if emit_comment {
                let triv = &state.trivia[triv_idx];
                triv_idx += 1;
                if !triv.kind.is_comment() {
                    continue;
                }
                let abs_start =
                    crate::text::rel_to_abs_offset(triv.span.start, script_start) as usize;
                let abs_end = crate::text::rel_to_abs_offset(triv.span.end, script_start) as usize;
                out.push_span(
                    &state.text,
                    abs_start,
                    abs_end,
                    &mut cursor,
                    SemanticTokenType::Comment.as_u32(),
                );
            } else if tok_idx < toks_vec.len() {
                let st = &toks_vec[tok_idx];
                tok_idx += 1;
                let span = st.span;
                let abs_start = crate::text::rel_to_abs_offset(span.start, script_start) as usize;
                let abs_end = crate::text::rel_to_abs_offset(span.end, script_start) as usize;

                let token_type: u32 = match st.tok {
                    ScriptToken::Def | ScriptToken::End => SemanticTokenType::Macro.as_u32(),
                    ScriptToken::Keyword(_) => SemanticTokenType::Keyword.as_u32(),
                    ScriptToken::Str(_) | ScriptToken::Char(_) => {
                        SemanticTokenType::String.as_u32()
                    }
                    ScriptToken::BoolLiteral(_) => SemanticTokenType::String.as_u32(),
                    ScriptToken::Integer(_) | ScriptToken::Float(_) => {
                        SemanticTokenType::Number.as_u32()
                    }
                    ScriptToken::Id(ident) => {
                        let next_is_paren = tok_idx < toks_vec.len()
                            && matches!(toks_vec[tok_idx].tok, ScriptToken::OParen);
                        let entity = state.get_entity_at_offset(abs_start);
                        if let Some(ty) = classify_id_token(
                            compiler,
                            entity,
                            ident.name_id.inner().id,
                            next_is_paren,
                        ) {
                            ty
                        } else {
                            continue;
                        }
                    }
                    ScriptToken::At => SemanticTokenType::Macro.as_u32(),
                    ScriptToken::HashSymbol => SemanticTokenType::Regexp.as_u32(),
                    ScriptToken::Assign
                    | ScriptToken::EqualTo
                    | ScriptToken::ColonEq
                    | ScriptToken::Comma
                    | ScriptToken::DotRangeInclusive
                    | ScriptToken::Slash
                    | ScriptToken::Percent
                    | ScriptToken::Plus
                    | ScriptToken::Asterisk
                    | ScriptToken::Hyphen
                    | ScriptToken::GreaterOrEq
                    | ScriptToken::LessOrEq
                    | ScriptToken::NotEq
                    | ScriptToken::Ampersand
                    | ScriptToken::And
                    | ScriptToken::Or
                    | ScriptToken::Caret
                    | ScriptToken::ExclamationPoint
                    | ScriptToken::Tilde
                    | ScriptToken::VerticalBar
                    | ScriptToken::Dot
                    | ScriptToken::OParen
                    | ScriptToken::CParen
                    | ScriptToken::OBracket
                    | ScriptToken::CBracket
                    | ScriptToken::OCurlyBracket
                    | ScriptToken::CCurlyBracket
                    | ScriptToken::OAngleBracket
                    | ScriptToken::CAngleBracket
                    | ScriptToken::QuestionMark
                    | ScriptToken::Colon
                    | ScriptToken::SlimArrow
                    | ScriptToken::NotSlimArrow
                    | ScriptToken::StaticAccess => SemanticTokenType::Operator.as_u32(),
                    _ => continue,
                };

                out.push_span(&state.text, abs_start, abs_end, &mut cursor, token_type);
            } else {
                break;
            }
        }

        let sem_toks = tower_lsp::lsp_types::SemanticTokens {
            result_id: None,
            data: out.tokens,
        };

        Ok(Some(tower_lsp::lsp_types::SemanticTokensResult::Tokens(
            sem_toks,
        )))
    }

    async fn goto_definition(
        &self,
        params: tower_lsp::lsp_types::GotoDefinitionParams,
    ) -> jsonrpc::Result<Option<tower_lsp::lsp_types::GotoDefinitionResponse>> {
        let uri = params.text_document_position_params.text_document.uri;
        let pos = params.text_document_position_params.position;

        let Some(state_arc) = self.get_state(&uri).await else {
            return Ok(None);
        };

        let (def_path, def_span, script_start, source_text) = {
            let Some(state) = state_arc.try_read_for(STATE_LOCK_TIMEOUT) else {
                return Ok(None);
            };
            let offset = crate::text::position_to_offset(&state.text, pos);
            if state.offset_in_comment(offset) {
                return Ok(None);
            }
            let Some((path, span, _)) = state
                .get_entity_at_offset(offset)
                .and_then(|entity| state.definition_site(entity))
            else {
                return Ok(None);
            };
            let script_start = state.region_arena[span.region_id].script_start;
            (
                path.to_path_buf(),
                span,
                script_start,
                Arc::clone(&state.text),
            )
        };

        let (target_uri, target_text) = if def_path == crate::analyser::uri_to_path(&uri) {
            (uri.clone(), source_text)
        } else {
            let Ok(target_uri) = Url::from_file_path(&def_path) else {
                return Ok(None);
            };
            let Some(text) = self.definition_file_text(&target_uri, &def_path).await else {
                return Ok(None);
            };
            (target_uri, text)
        };

        let span = crate::text::rel_to_abs_span(def_span, script_start);
        let mut cursor = crate::text::PositionCursor::new(&target_text);
        let target_range = Range::new(
            cursor.position_at(span.start as usize),
            cursor.position_at(span.end as usize),
        );

        if !self.definition_link_support.load(Ordering::Relaxed) {
            return Ok(Some(GotoDefinitionResponse::Scalar(
                tower_lsp::lsp_types::Location::new(target_uri, target_range),
            )));
        }
        Ok(Some(GotoDefinitionResponse::Link(vec![LocationLink {
            origin_selection_range: Some(Range {
                start: pos,
                end: pos,
            }),
            target_uri,
            target_range,
            target_selection_range: target_range,
        }])))
    }

    async fn completion(
        &self,
        params: tower_lsp::lsp_types::CompletionParams,
    ) -> jsonrpc::Result<Option<tower_lsp::lsp_types::CompletionResponse>> {
        let uri = &params.text_document_position.text_document.uri;
        let Some(state_arc) = self.get_state(uri).await else {
            return Ok(None);
        };

        let state_guard = match state_arc.try_read_for(STATE_LOCK_TIMEOUT) {
            Some(g) => g,
            None => return Ok(None),
        };
        let state = &*state_guard;

        let byte_off =
            crate::text::position_to_offset(&state.text, params.text_document_position.position);
        // `>` triggers automatically only as the second character of `=>`.
        if params
            .context
            .as_ref()
            .and_then(|context| context.trigger_character.as_deref())
            == Some(">")
            && !state.text[..byte_off].ends_with("=>")
        {
            return Ok(Some(CompletionResponse::Array(Vec::new())));
        }

        // Determine the script section boundaries from cached state
        let script_start = state.script_start;
        let serial_start = state.serial_start.unwrap_or(state.text.len());
        let in_script_section =
            byte_off >= script_start && (byte_off < serial_start || state.serial_start.is_none());

        // If cursor is outside the script section, return no completions
        if !in_script_section || state.offset_in_comment(byte_off) {
            return Ok(Some(CompletionResponse::Array(Vec::new())));
        }

        let inside_literal = state.get_token_at_offset(byte_off).is_some_and(|token| {
            matches!(token.tok, ScriptToken::Str(_) | ScriptToken::Char(_))
                && byte_off - script_start > token.span.start as usize
        });
        if inside_literal {
            return Ok(Some(CompletionResponse::Array(Vec::new())));
        }

        let (mut start_b, mut end_b) = crate::text::find_word_bounds(&state.text, byte_off);
        // Word bounds include `>` for section names such as `nest->`. A config
        // arrow is a delimiter, including when a prefix directly follows it.
        if start_b > 0
            && start_b < byte_off
            && state.text.as_bytes().get(start_b - 1..start_b + 1) == Some(b"=>")
        {
            start_b += 1;
        }
        let escaped = if let Some((start, end)) = escaped_completion_bounds(state, byte_off) {
            start_b = start;
            end_b = end;
            true
        } else {
            false
        };
        let name_start = if escaped {
            start_b + ESCAPE_PREFIX.len()
        } else {
            start_b
        };
        let prefix = state.text.get(name_start..byte_off).unwrap_or_default();
        let module_suffix = !state.text[end_b..].starts_with("::");
        let snippet_support = self.snippet_support.load(Ordering::Relaxed);

        let edit_range = std::cell::OnceCell::new();
        let set_edit = |item: &mut CompletionItem| {
            let range =
                edit_range.get_or_init(|| completion_edit_range(&state.text, start_b, end_b));
            set_completion_edit(item, *range);
        };
        let set_member_edits = |items: &mut [CompletionItem]| {
            if escaped {
                for item in items.iter_mut() {
                    let insertion = item.insert_text.as_deref().unwrap_or(&item.label);
                    item.insert_text = Some(format!("{ESCAPE_PREFIX}{insertion}"));
                    item.filter_text = Some(format!("{ESCAPE_PREFIX}{}", item.label));
                }
            }
            items.iter_mut().for_each(set_edit);
        };

        // General word bounds include punctuation used by section names and
        // generics. A directive edit covers only the identifier after the hash.
        let directive_name_start = prefix
            .rfind('#')
            .map(|hash| start_b + hash + 1)
            .or_else(|| follows_directive_hash(state, start_b).then_some(start_b));
        if !escaped && let Some(name_start) = directive_name_start {
            let directive_prefix = &state.text[name_start..byte_off];
            let is_ident_char = |c: char| c.is_alphanumeric() || c == '_';
            let mut items = Vec::new();
            if follows_directive_hash(state, name_start)
                && directive_prefix.chars().all(is_ident_char)
            {
                let name_end = state.text[byte_off..]
                    .find(|c| !is_ident_char(c))
                    .map_or(state.text.len(), |end| byte_off + end);
                let has_arguments = has_following_arguments(state, name_end);
                for (name, id) in PRELOADED_STRINGS {
                    if !name.starts_with(directive_prefix) {
                        continue;
                    }
                    let id = id.into_tagged::<UTF8Tag>();
                    if let Some(item) =
                        directive_completion_item(id, name, has_arguments, snippet_support)
                    {
                        items.push(item);
                    }
                }
                if !items.is_empty() {
                    let range = completion_edit_range(&state.text, name_start, name_end);
                    for item in &mut items {
                        set_completion_edit(item, range);
                    }
                }
            }
            return Ok(Some(CompletionResponse::Array(items)));
        }

        let (section, in_condition) = completion_context(state, byte_off);
        let call_completion = in_condition && !has_following_arguments(state, end_b);

        // Single `:` should not trigger completions; only `::` (static access) should.
        // Without this guard, typing the first colon of `::` fires the trigger character
        // and falls through to the normal path, showing irrelevant results.
        if byte_off > 0
            && state.text.as_bytes()[byte_off - 1] == b':'
            && !(byte_off >= 2 && state.text.as_bytes()[byte_off - 2] == b':')
        {
            return Ok(Some(CompletionResponse::Array(Vec::new())));
        }

        let is_dot_completion = start_b > 0 && state.text.as_bytes()[start_b - 1] == b'.';
        let mut dot_target_name = None;
        if is_dot_completion {
            let (t_start, t_end) = crate::text::find_word_bounds(&state.text, start_b - 1);
            if t_start < t_end {
                let target = state
                    .get_symbol_at_offset(t_start)
                    .filter(|(_, start, end)| (*start, *end) == (t_start, t_end))
                    .map(|(id, _, _)| state.interner.extract_utf8_str(id))
                    .unwrap_or(&state.text[t_start..t_end]);
                dot_target_name = Some(target);
            }
        }

        let qualified_items = |compiler: &ScriptCompiler, namespace| {
            let make_item = |id: SymbolId| {
                let sym = &compiler.syms[id];
                let name = state.interner.extract_utf8_str(sym.name_id);
                name.starts_with(prefix).then(|| {
                    symbol_completion_item(
                        compiler,
                        sym,
                        name.to_string(),
                        module_suffix,
                        call_completion,
                        snippet_support,
                    )
                })
            };
            match namespace {
                AssociatedScopeKind::Module(mod_id) if mod_id == ModuleId::new(0) => {
                    reachable_module_symbols(compiler, mod_id)
                        .into_iter()
                        .filter(|id| {
                            compiler.syms[*id].scope_origin != scopes_concepts::ScopeType::Front
                        })
                        .filter_map(make_item)
                        .collect()
                }
                AssociatedScopeKind::Module(mod_id) => compiler.mods[mod_id]
                    .exports
                    .iter()
                    .copied()
                    .filter_map(make_item)
                    .collect(),
                AssociatedScopeKind::Scope(scope_id) => compiler.scopes[scope_id]
                    .scope
                    .table
                    .iter_interned()
                    .filter_map(|(_, id)| make_item(id))
                    .collect(),
            }
        };

        let static_path = static_access_target_path(state, start_b);
        if static_path.is_some() || dot_target_name.is_some() {
            let mut items = Vec::new();
            if let Some(compiler) = &state.compiler {
                let dot_path =
                    dot_target_name.and_then(|name| state.interner.get_interned_id_from_str(name));
                let path = static_path.as_deref().unwrap_or(dot_path.as_slice());
                let allow_intrinsic = cursor_in_override_config(state, compiler, byte_off);
                if let Some(namespace) =
                    resolve_completion_namespace_path(compiler, path, allow_intrinsic)
                {
                    items = qualified_items(compiler, namespace);
                }
            }
            set_member_edits(&mut items);
            return Ok(Some(CompletionResponse::Array(items)));
        }

        // `override` selects a compiler-provided platform namespace. Handle this
        // before the enclosing config candidate can offer schema members/options.
        if let Some(compiler) = &state.compiler
            && completion_follows_override(state, start_b)
        {
            let mut items = override_root_completion_items(state, compiler, prefix);
            set_member_edits(&mut items);
            return Ok(Some(CompletionResponse::Array(items)));
        }

        // Resolve the active override namespace from config delimiters. This is
        // independent of retained config HIR, so partial members work after
        // either braces or arbitrarily nested shorthand arrows.
        if let Some(compiler) = &state.compiler
            && let Some(path) = override_config_namespace_path(state, start_b)
            && let Some(scope_id) = resolve_intrinsic_config_namespace_path(compiler, &path)
        {
            let mut items = qualified_items(compiler, AssociatedScopeKind::Scope(scope_id));
            set_member_edits(&mut items);
            return Ok(Some(CompletionResponse::Array(items)));
        }

        // Config blocks have a type-dependent namespace.  Handle them before the general
        // in-scope completion path so a `complex->` block only offers members of its current
        // struct/enum (plus the options valid for that config schema).
        if let Some(compiler) = &state.compiler
            && let Some(candidate) = config_completion_candidate(state, compiler, byte_off)
        {
            let mut items =
                config_completion_items(state, compiler, candidate, prefix, module_suffix);
            if escaped {
                set_member_edits(&mut items);
            } else {
                for item in &mut items {
                    if item.kind == Some(CompletionItemKind::MODULE) {
                        set_edit(item);
                    }
                }
            }
            return Ok(Some(CompletionResponse::Array(items)));
        }

        // Language keywords and argument annotations (implicit types come from the registry)
        const SUGGESTIONS: &[(&str, CompletionItemKind)] = &[
            ("@def", CompletionItemKind::SNIPPET),
            ("@end", CompletionItemKind::SNIPPET),
            ("bind", CompletionItemKind::KEYWORD),
            ("import", CompletionItemKind::KEYWORD),
            ("export", CompletionItemKind::KEYWORD),
            ("alias", CompletionItemKind::KEYWORD),
            ("let", CompletionItemKind::KEYWORD),
            ("in", CompletionItemKind::KEYWORD),
            ("as", CompletionItemKind::KEYWORD),
            ("front->", CompletionItemKind::KEYWORD),
            ("nest->", CompletionItemKind::KEYWORD),
            ("complex->", CompletionItemKind::KEYWORD),
            ("override", CompletionItemKind::KEYWORD),
            ("struct", CompletionItemKind::KEYWORD),
            ("enum", CompletionItemKind::KEYWORD),
            ("change", CompletionItemKind::KEYWORD),
            ("for", CompletionItemKind::KEYWORD),
            ("virtual", CompletionItemKind::KEYWORD),
            ("List", CompletionItemKind::STRUCT),
            ("Set", CompletionItemKind::STRUCT),
            ("Map", CompletionItemKind::STRUCT),
            ("Tuple", CompletionItemKind::STRUCT),
            ("true", CompletionItemKind::CONSTANT),
            ("false", CompletionItemKind::CONSTANT),
        ];

        let mut items: Vec<CompletionItem> = Vec::new();
        let mut seen = std::collections::HashSet::new();

        if let Some(compiler) = &state.compiler {
            // Follow the active section's lookup order. A source token alone is
            // not evidence that its name is visible here.
            for scope_type in section.accessible_scopes() {
                if *scope_type == scopes_concepts::ScopeType::Core {
                    continue;
                }
                for scope_id in &compiler.mods[ModuleId::new(0)].scopes {
                    let scope = &compiler.scopes[*scope_id].scope;
                    if scope.scope_type != *scope_type {
                        continue;
                    }
                    for (_, sym_id) in scope.table.iter_interned() {
                        let sym = &compiler.syms[sym_id];
                        let name = state.interner.extract_utf8_str(sym.name_id);
                        if (prefix.is_empty() || name.starts_with(prefix)) && seen.insert(name) {
                            items.push(symbol_completion_item(
                                compiler,
                                sym,
                                name.to_string(),
                                module_suffix,
                                call_completion,
                                snippet_support,
                            ));
                        }
                    }
                }
            }

            // Implicit identifiers are visible without exposing core's namespaces.
            for sym_id in compiler.intrinsic_registry.glob_implicit_idents.values() {
                let sym = &compiler.syms[*sym_id];
                let name = state.interner.extract_utf8_str(sym.name_id);
                if (prefix.is_empty() || name.starts_with(prefix)) && seen.insert(name) {
                    items.push(symbol_completion_item(
                        compiler,
                        sym,
                        name.to_string(),
                        module_suffix,
                        call_completion,
                        snippet_support,
                    ));
                }
            }
        }

        // An explicit escape completes only identifier candidates.
        if escaped {
            set_member_edits(&mut items);
            return Ok(Some(CompletionResponse::Array(items)));
        }

        // Preserve existing declaration contents when completing their keyword.
        let declaration_snippet = snippet_support
            && state.text[end_b..]
                .split(['\r', '\n'])
                .next()
                .is_none_or(|rest| rest.trim().is_empty());
        for (label, kind) in SUGGESTIONS {
            if (prefix.is_empty() || label.starts_with(prefix)) && seen.insert(*label) {
                let mut item = completion_item(label.to_string(), *kind, module_suffix);
                if declaration_snippet {
                    let snippet = match *label {
                        "for" | "struct" | "enum" | "override" => {
                            Some(format!("{label} $1 {{\n\t$0\n}}"))
                        }
                        "let" => Some("let $1 = $0".to_string()),
                        "alias" => Some("alias $1($2) = [$0]".to_string()),
                        "import" | "bind" => Some(format!("{label} \"$0\"")),
                        _ => None,
                    };
                    if let Some(snippet) = snippet {
                        item.insert_text = Some(snippet);
                        item.insert_text_format = Some(InsertTextFormat::SNIPPET);
                        set_edit(&mut item);
                    }
                }
                let generic = match *label {
                    "List" | "Set" | "Tuple" => Some(("<..>", "<$0>", "<>")),
                    "Map" => Some(("<.., ..>", "<$1, $2>$0", "<, >")),
                    _ => None,
                };
                if let Some((shape, snippet, plain)) = generic {
                    item.label.push_str(shape);
                    item.filter_text = Some(label.to_string());
                    item.insert_text = Some(format!(
                        "{label}{}",
                        if snippet_support { snippet } else { plain }
                    ));
                    if snippet_support {
                        item.insert_text_format = Some(InsertTextFormat::SNIPPET);
                    }
                }
                if *kind == CompletionItemKind::KEYWORD
                    && !label.ends_with("->")
                    && item.insert_text.is_none()
                    && !state.text[end_b..].starts_with([' ', '\t'])
                {
                    item.insert_text = Some(format!("{label} "));
                    set_edit(&mut item);
                }
                items.push(item);
            }
        }

        for item in &mut items {
            if item.kind == Some(CompletionItemKind::MODULE) {
                set_edit(item);
            }
        }
        Ok(Some(CompletionResponse::Array(items)))
    }
}
