//! Output formatting and diagnostic display

use dictator_decree_abi::{Diagnostic, Span};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};

#[derive(Serialize)]
pub struct SerializableDiagnostic {
    pub path: String,
    pub line: usize,
    pub col: usize,
    pub rule: String,
    pub message: String,
    pub enforced: bool,
    pub span: Span,
}

pub fn print_diagnostic(path: &str, source: &str, diag: &Diagnostic) {
    let (line, col) = byte_to_line_col(source, diag.span.start);
    let status = if diag.enforced { "🔧" } else { "❌" };
    println!(
        "{path}:{line}:{col}: {status} {rule}: {msg}",
        rule = diag.rule,
        msg = diag.message
    );
}

/// Emit a GitHub Actions workflow command, which the runner renders as an
/// inline annotation on the pull request diff.
pub fn print_github_annotation(path: &str, source: &str, diag: &Diagnostic) {
    let (line, col) = byte_to_line_col(source, diag.span.start);
    let level = if diag.enforced { "warning" } else { "error" };
    // GitHub matches annotations on repo-relative paths, so "./" must go.
    let path = path.strip_prefix("./").unwrap_or(path);
    // Newlines and carriage returns terminate a workflow command; escape them.
    let message = diag.message.replace('%', "%25").replace(['\n', '\r'], " ");
    println!(
        "::{level} file={path},line={line},col={col},title={rule}::{message}",
        rule = diag.rule
    );
}

/// Print one persona-voiced summary line per decree that flagged violations
/// in this file, e.g. "Beastie is not happy with foo.8 (3 violations)".
pub fn print_persona_summary(
    path: &str,
    diags: &[&Diagnostic],
    personas: &HashMap<String, String>,
) {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for diag in diags {
        let decree_name = diag.rule.split('/').next().unwrap_or(diag.rule.as_str());
        *counts.entry(decree_name).or_insert(0) += 1;
    }

    for (decree_name, count) in counts {
        let persona = personas
            .get(decree_name)
            .map_or("The Dictator", String::as_str);
        let noun = if count == 1 {
            "violation"
        } else {
            "violations"
        };
        println!("{persona} is not happy with {path} ({count} {noun})");
    }
}

pub fn byte_to_line_col(src: &str, byte_idx: usize) -> (usize, usize) {
    // Invalid offsets (including mid-codepoint) report the EOF position.
    let prefix = src.get(..byte_idx).unwrap_or(src);
    let line = prefix.bytes().filter(|&byte| byte == b'\n').count() + 1;
    let current = prefix.rsplit_once('\n').map_or(prefix, |(_, tail)| tail);
    (line, current.chars().count() + 1)
}

#[cfg(test)]
mod tests;
