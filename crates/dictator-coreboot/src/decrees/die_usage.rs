use dictator_decree_abi::Diagnostics;

use crate::CorebootDecree;
use crate::decrees::support::*;

/// `die()` halts the system immediately. It must only be used for
/// unrecoverable programmer errors, never for recoverable runtime conditions.
pub(crate) fn check_die_usage(
    decree: &CorebootDecree,
    clean: &str,
    offset: usize,
    diags: &mut Diagnostics,
) {
    flag_bare_call(
        decree,
        clean,
        offset,
        diags,
        "die",
        "die-usage",
        "die() halts the system; use only for unrecoverable errors",
    );
}
