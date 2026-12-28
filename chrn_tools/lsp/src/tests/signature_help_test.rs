use tokio::runtime::Builder;
use tower_lsp::lsp_types::{Documentation, MarkupKind, ParameterLabel};

use crate::tests::session::{Session, TempWorkspace, hover_text, position_of};

#[test]
fn signature_help_uses_the_enclosing_call_and_active_argument() {
    Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("signature_help");
            let uri = workspace.uri("main.chrn");
            let src = "// 😀\n@def\n#max_numeric_bits(128)\n\
                       let magnitude = core::math::abs(-42)\n\
                       let nested = abs(abs(-8))\n\
                       let checked = static_assert(true)\n\
                       // abs(-1)\n@end\nserialized: abs(-2)\n";
            let mut session = Session::new().await;
            let options = session
                .initialize_result()
                .capabilities
                .signature_help_provider
                .as_ref()
                .expect("server advertises signature help");
            assert_eq!(
                options.trigger_characters.as_deref(),
                Some(&["(".into(), ",".into()][..])
            );
            session.open(&uri, src).await;

            for (needle, label, active, param, description) in [
                (
                    "128",
                    "#max_numeric_bits(bits: u32)",
                    0,
                    "bits: u32",
                    "numeric bit limit",
                ),
                (
                    "-42",
                    "abs(x: Numeric) -> Numeric",
                    0,
                    "x: Numeric",
                    "absolute value",
                ),
                (
                    "abs(-8)",
                    "abs(x: Numeric) -> Numeric",
                    0,
                    "x: Numeric",
                    "absolute value",
                ),
                (
                    "-8",
                    "abs(x: Numeric) -> Numeric",
                    0,
                    "x: Numeric",
                    "absolute value",
                ),
                (
                    "))",
                    "abs(x: Numeric) -> Numeric",
                    0,
                    "x: Numeric",
                    "absolute value",
                ),
                (
                    "true",
                    "static_assert(cond: bool) -> bool",
                    0,
                    "cond: bool",
                    "compile time",
                ),
            ] {
                let help = session
                    .signature_help(&uri, position_of(src, needle, 0))
                    .await
                    .unwrap_or_else(|| panic!("expected signature at {needle}"));
                let signature = &help.signatures[0];
                assert_eq!(signature.label, label, "{needle}");
                assert_eq!(help.active_parameter, Some(active), "{needle}");
                let params = signature.parameters.as_ref().expect("parameter labels");
                assert_eq!(
                    params[active as usize].label,
                    ParameterLabel::Simple(param.into())
                );
                let Some(Documentation::MarkupContent(doc)) = &signature.documentation else {
                    panic!("expected Markdown for {label}");
                };
                assert_eq!(doc.kind, MarkupKind::Markdown);
                assert!(doc.value.contains(description), "{label}");
            }

            let mut outer_close = position_of(src, "))", 0);
            outer_close.character += 1;
            let help = session
                .signature_help(&uri, outer_close)
                .await
                .expect("outer call");
            assert_eq!(help.signatures[0].label, "abs(x: Numeric) -> Numeric");
            assert_eq!(help.active_parameter, Some(0));
            outer_close.character += 1;
            assert!(session.signature_help(&uri, outer_close).await.is_none());

            for marker in ["// abs(", "serialized: abs("] {
                let mut position = position_of(src, marker, 0);
                position.character += marker.len() as u32;
                assert!(
                    session.signature_help(&uri, position).await.is_none(),
                    "{marker}"
                );
            }

            for (name, signature) in [
                ("abs(-42)", "abs(x: Numeric) -> Numeric"),
                ("static_assert(true)", "static_assert(cond: bool) -> bool"),
                ("max_numeric_bits", "#max_numeric_bits(bits: u32)"),
            ] {
                let hover = session
                    .hover(&uri, position_of(src, name, 0))
                    .await
                    .expect("call hover");
                assert!(hover_text(&hover).starts_with(&format!("```chrn\n{signature}\n```")));
            }
        });
}

#[test]
fn signature_help_works_before_the_call_is_complete() {
    Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let workspace = TempWorkspace::new("unfinished_signature_help");
            let uri = workspace.uri("main.chrn");
            let mut session = Session::new().await;
            let src = "let magnitude = abs(";
            session.open(&uri, src).await;
            for (src, marker, label, active) in [
                (src, "abs(", "abs(x: Numeric) -> Numeric", Some(0)),
                (
                    "let magnitude = abs()",
                    "abs(",
                    "abs(x: Numeric) -> Numeric",
                    Some(0),
                ),
                (
                    "#max_numeric_bits(",
                    "bits(",
                    "#max_numeric_bits(bits: u32)",
                    Some(0),
                ),
                (
                    "let magnitude = core::math::abs(",
                    "abs(",
                    "abs(x: Numeric) -> Numeric",
                    Some(0),
                ),
                (
                    "let logarithm = core::math::ilog(2, abs(-8),",
                    "abs(-8),",
                    "ilog(base: Integer, x: Integer) -> Integer",
                    None,
                ),
                (
                    "let logarithm = core::math::ilog([1, 2],",
                    "2],",
                    "ilog(base: Integer, x: Integer) -> Integer",
                    Some(1),
                ),
            ] {
                session.change_full(&uri, src).await;
                let mut position = position_of(src, marker, 0);
                position.character += marker.len() as u32;
                let help = session
                    .signature_help(&uri, position)
                    .await
                    .unwrap_or_else(|| panic!("expected signature for {src}"));
                assert_eq!(help.signatures[0].label, label, "{src}");
                assert_eq!(help.active_parameter, active, "{src}");
            }
        });
}
