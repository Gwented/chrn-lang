use compilation::{parser::ast::ast_concepts::AstInfo, chrn_compiler::ChrnCompiler};

pub struct ScriptPrinter<'a> {
    ast_info: &'a AstInfo,
    chrn_compiler: &'a ChrnCompiler,
    indent: u32,
}

impl ScriptPrinter<'_> {
    pub fn new<'a>(
        ast_info: &'a AstInfo,
        chrn_compiler: &'a ChrnCompiler,
    ) -> ScriptPrinter<'a> {
        ScriptPrinter {
            ast_info,
            chrn_compiler,
            indent: 0,
        }
    }

    // Needs to exist for correctness assurance reasons mostly
    pub fn fmt_details(&mut self) -> String {
        let mut details = String::new();
        for module in &self.chrn_compiler.mods.items {
            todo!("Hi modules")
        }
        panic!();
    }

    pub fn increase_indent(&mut self) {
        self.indent += 4;
    }

    pub fn decrease_indent(&mut self) {
        self.indent -= 4;
    }
}
