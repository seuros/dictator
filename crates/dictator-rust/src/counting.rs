//! File line counting (excluding comments and blank lines).

use dictator_decree_abi::Diagnostics;

/// Rule 1: File line count (ignoring comments and blank lines)
pub fn check_file_line_count(source: &str, max_lines: usize, diags: &mut Diagnostics) {
    dictator_supreme::check_file_line_count(
        source,
        max_lines,
        "rust/file-too-long",
        "excl. comments/blanks",
        dictator_supreme::is_slash_comment_line,
        diags,
    );
}

#[cfg(test)]
mod tests;
