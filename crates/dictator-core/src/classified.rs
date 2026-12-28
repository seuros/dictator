//! Classified-material detection: files whose contents must never be inspected,
//! quoted in snippets, or auto-fixed.

use camino::Utf8Path;

/// Rule id emitted for classified files
pub const CLASSIFIED_RULE: &str = "supreme/classified";

const CLASSIFIED_EXTENSIONS: &[&str] = &[
    "pem", "key", "enc", "p12", "pfx", "der", "jks", "keystore", "kdbx", "keytab",
];

const CLASSIFIED_FILENAMES: &[&str] = &[
    "master.key",
    "credentials.yml.enc",
    "secrets.yml",
    "id_rsa",
    "id_ed25519",
    "id_ecdsa",
    "id_dsa",
    ".netrc",
    ".pgpass",
    ".npmrc",
];

// Committed placeholders are lintable
const TEMPLATE_SUFFIXES: &[&str] = &[".example", ".sample", ".template", ".dist"];

/// True when a file's contents are secret material
#[must_use]
pub fn is_classified(path: &Utf8Path) -> bool {
    let Some(name) = path.file_name() else {
        return false;
    };
    if name.rfind('.').is_some_and(|dot| {
        TEMPLATE_SUFFIXES
            .iter()
            .any(|suffix| name[dot..].eq_ignore_ascii_case(suffix))
    }) {
        return false;
    }
    if CLASSIFIED_FILENAMES
        .iter()
        .any(|filename| name.eq_ignore_ascii_case(filename))
        || name
            .get(..4)
            .is_some_and(|s| s.eq_ignore_ascii_case(".env"))
    {
        return true;
    }
    path.extension().is_some_and(|ext| {
        CLASSIFIED_EXTENSIONS
            .iter()
            .any(|candidate| ext.eq_ignore_ascii_case(candidate))
    })
}

#[cfg(test)]
mod tests;
