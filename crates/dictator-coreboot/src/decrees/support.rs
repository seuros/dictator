pub(crate) use dictator_decree_abi::c_source::{find_bare_call, sanitize_code_line};
use dictator_decree_abi::{Decree, Diagnostic, Diagnostics, Span};

use crate::CorebootDecree;

pub(crate) fn push_diag(
    decree: &CorebootDecree,
    diags: &mut Diagnostics,
    rule: &str,
    message: String,
    line_offset: usize,
    start_col: usize,
    end_col: usize,
) {
    let start = line_offset + start_col;
    let end = line_offset + end_col.max(start_col + 1);

    diags.push(Diagnostic {
        rule: decree.rule(rule),
        message,
        span: Span::new(start, end),
        enforced: true,
    });
}

pub(crate) fn flag_bare_call(
    decree: &CorebootDecree,
    clean: &str,
    offset: usize,
    diags: &mut Diagnostics,
    name: &str,
    rule: &str,
    message: &str,
) {
    if let Some(col) = find_bare_call(clean, name) {
        push_diag(
            decree,
            diags,
            rule,
            message.to_string(),
            offset,
            col,
            col + name.len(),
        );
    }
}
