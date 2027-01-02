//! File length checks for Python sources.

use dictator_decree_abi::Diagnostics;

/// Default maximum allowed code lines per file (excluding comments and blanks).
pub const DEFAULT_MAX_LINES: usize = 380;

pub fn check_file_line_count(source: &str, max_lines: usize, diags: &mut Diagnostics) {
    dictator_supreme::check_file_line_count(
        source,
        max_lines,
        "python/file-too-long",
        "excluding comments and blank lines",
        |trimmed| trimmed.starts_with('#'),
        diags,
    );
}
