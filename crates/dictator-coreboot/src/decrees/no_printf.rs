use dictator_decree_abi::Diagnostics;

use crate::CorebootDecree;
use crate::decrees::support::*;

/// coreboot has no stdio — use `printk(BIOS_*, ...)` instead of `printf()`.
pub(crate) fn check_no_printf(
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
        "printf",
        "no-printf",
        "printf() is not available in coreboot; use printk(BIOS_*, ...)",
    );
}
