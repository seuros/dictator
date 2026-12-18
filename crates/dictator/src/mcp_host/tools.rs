//! Tool implementations - macro-based tools here, stateful tools in submodules

mod occupy;
mod stalint_unwatch;
mod stalint_watch;

pub use occupy::OccupyTool;
pub use stalint_unwatch::StalintUnwatchTool;
pub use stalint_watch::StalintWatchTool;

use mcp_host::prelude::*;
use mcp_host::protocol::elicitation::ElicitationSchema;
use mcp_host::protocol::types::{ElicitationAction, InputRequest, JsonRpcResponse};
use serde_json::Value;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};

use crate::mcp::handlers::{handle_dictator, handle_stalint};
use crate::mcp::state::{DEFAULT_STALINT_LIMIT, ServerState};
use crate::mcp::utils::{GitScope, collect_files, git_changed_files};
use crate::mcp_host::config_exists;

const NO_ROOTS_MESSAGE: &str =
    "No workspace roots configured. Tools hidden until roots are available.";
const NO_ROOTS_STATELESS_MESSAGE: &str =
    "No workspace roots configured. Configure a root or pass `workspace`.";
const SHOWN_PATHS: usize = 20;
const ROOTS: &str = "roots";
const ROOTS_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
const CONFIRM: &str = "confirm";

#[derive(serde::Serialize, serde::Deserialize)]
enum Asked {
    Roots { confirm: bool },
    Confirmation { dirs: Vec<String>, shown: u64 },
}

/// Arguments for the stalint tool
#[derive(Debug, Default, serde::Deserialize, schemars::JsonSchema)]
pub struct StalintParams {
    /// Lint only files staged for commit (default: all uncommitted changes)
    #[serde(default)]
    pub staged: bool,
    /// Workspace root to scope linting to (default: client roots or CWD)
    #[serde(default)]
    pub workspace: Option<String>,
    /// Pass the previous page's nextCursor with the same workspace and staged settings.
    pub cursor: Option<String>,
}

/// Arguments for the dictator (auto-fix) tool
#[derive(Debug, Default, serde::Deserialize, schemars::JsonSchema)]
pub struct DictatorParams {
    /// Workspace root to scope auto-fix to (default: client roots or CWD)
    #[serde(default)]
    pub workspace: Option<String>,
}

/// Canonicalize and validate a caller-supplied workspace override.
fn validate_workspace(workspace: Option<&str>) -> Result<Option<String>, ToolError> {
    let Some(ws) = workspace else {
        return Ok(None);
    };
    let canonical = std::fs::canonicalize(ws)
        .map_err(|e| ToolError::Execution(format!("workspace '{ws}' is not accessible: {e}")))?;
    if !canonical.is_dir() {
        return Err(ToolError::Execution(format!(
            "workspace '{ws}' is not a directory"
        )));
    }
    Ok(Some(canonical.to_string_lossy().into_owned()))
}

/// The directories to lint or fix: the workspace override, else the client's roots, else
/// CWD. `None` when the client has roots and was not `asked` for them yet; empty when it
/// answered with no roots, which callers treat as "unavailable". A client that was asked
/// and failed or stayed silent gets CWD.
fn scope_dirs(
    ctx: &Ctx<'_>,
    workspace: Option<&str>,
    answers: &Answers,
    asked: bool,
) -> Option<Vec<String>> {
    if let Some(ws) = workspace {
        return Some(vec![ws.to_string()]);
    }
    match answers.roots(ROOTS) {
        Some(roots) => Some(
            roots
                .iter()
                .map(|r| {
                    // Strip file:// or file:/// prefix; leave other URIs as-is
                    if let Some(p) = r.uri.strip_prefix("file://") {
                        p.to_string()
                    } else {
                        r.uri.clone()
                    }
                })
                .collect(),
        ),
        None if !asked && ctx.supports_roots() => None,
        None => Some(
            std::env::current_dir()
                .ok()
                .map(|p| p.to_string_lossy().to_string())
                .into_iter()
                .collect(),
        ),
    }
}

/// Narrow `dirs` to uncommitted files wherever a directory sits inside a git repo.
///
/// - Each directory inside a git repo is replaced by its uncommitted
///   (staged/unstaged/untracked) file list; directories outside a repo are kept as-is,
///   preserving the old whole-tree behavior there.
/// - Returns `None` when there is no directory to scope to (caller should hide tools and
///   bail out).
/// - Returns `Some(vec![])` when every directory is a clean git repo — callers must treat
///   that as "nothing to do", not as "no scope, so scan everything".
fn changed_paths(dirs: &[String], scope: GitScope) -> Option<Vec<String>> {
    if dirs.is_empty() {
        return None;
    }

    let mut scoped = Vec::new();
    let mut any_git = false;
    for dir in dirs {
        match git_changed_files(std::path::Path::new(dir), scope) {
            Some(files) => {
                any_git = true;
                scoped.extend(files.into_iter().map(|p| p.to_string_lossy().into_owned()));
            }
            None => scoped.push(dir.clone()),
        }
    }

    Some(if any_git { scoped } else { dirs.to_vec() })
}

async fn resolve_paths(
    ctx: &Ctx<'_>,
    scope: GitScope,
    workspace: Option<&str>,
) -> Result<Option<Vec<String>>, ToolError> {
    drive(ctx, |at: Option<()>, answers| async move {
        Ok(match scope_dirs(ctx, workspace, &answers, at.is_some()) {
            Some(dirs) => Step::Done(changed_paths(&dirs, scope)),
            None => Step::ask((), ROOTS, InputRequest::Roots).best_effort(ROOTS, ROOTS_TIMEOUT),
        })
    })
    .await
}

fn no_roots_message(ctx: &Ctx<'_>) -> &'static str {
    if ctx.session.is_stateless() {
        NO_ROOTS_STATELESS_MESSAGE
    } else {
        NO_ROOTS_MESSAGE
    }
}

fn confirmed(answers: &Answers) -> Result<(), ToolError> {
    let Some(answer) = answers.elicitation(CONFIRM) else {
        return Err(ToolError::Execution("confirmation unavailable".into()));
    };
    let approved = answer
        .content
        .and_then(|content| content.get("approve")?.as_bool());
    match answer.action {
        ElicitationAction::Accept if approved == Some(true) => Ok(()),
        ElicitationAction::Cancel => Err(ToolError::Execution("confirmation cancelled".into())),
        _ => Err(ToolError::Execution("confirmation declined".into())),
    }
}

pub(super) fn extract_tool_result(
    response: JsonRpcResponse,
    handler_name: &str,
) -> Result<Value, ToolError> {
    if let Some(error) = response.error {
        return Err(ToolError::Execution(error.message));
    }

    response
        .result
        .ok_or_else(|| ToolError::Execution(format!("No result from {handler_name} handler")))
}

pub(super) fn result_output(result: Value) -> ToolResult {
    ToolOutput::structured(result)
        .map_err(|error| ToolError::Internal(format!("structured output failed: {error}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn result_output_keeps_json_as_structured_payload() {
        let output = result_output(serde_json::json!({ "status": "ok", "count": 2 }))
            .expect("object result should be structured");
        let ToolOutput::Structured(payload) = output else {
            panic!("result was downgraded to text content");
        };
        assert_eq!(payload["status"], "ok");
        assert_eq!(payload["count"], 2);
    }

    #[test]
    fn result_output_rejects_non_object_payloads() {
        assert!(result_output(serde_json::json!([1, 2, 3])).is_err());
    }
}

/// Simple tools using macro-based registration
pub struct DictatorTools {
    pub state: Arc<Mutex<ServerState>>,
}

#[mcp_router]
impl DictatorTools {
    /// Run structural linting checks on files (read-only analysis)
    #[mcp_tool(
        name = "stalint",
        title = "Structural Lint",
        visible = "config_exists()",
        read_only = true,
        idempotent = true,
        asks(roots, optional)
    )]
    async fn stalint(&self, ctx: Ctx<'_>, params: Parameters<StalintParams>) -> ToolResult {
        let workspace = validate_workspace(params.0.workspace.as_deref())?;
        let scope = if params.0.staged {
            GitScope::Staged
        } else {
            GitScope::Uncommitted
        };
        let paths = match resolve_paths(&ctx, scope, workspace.as_deref()).await? {
            Some(p) => p,
            None => {
                // Client supports roots but returned empty — hide both tools
                ctx.session.batch(|batch| {
                    batch.hide_tool("stalint");
                    batch.hide_tool("dictator");
                });
                return result_output(serde_json::json!({
                    "status": "unavailable",
                    "message": no_roots_message(&ctx)
                }));
            }
        };

        if paths.is_empty() {
            if params.0.cursor.is_some() {
                return Err(ToolError::InvalidArguments(
                    "No files remain in scope; restart stalint without a cursor".into(),
                ));
            }
            let scope_word = if params.0.staged {
                "staged"
            } else {
                "uncommitted"
            };
            return result_output(serde_json::json!({
                "status": "clean",
                "scope": scope_word,
                "violations": []
            }));
        }

        if params.0.staged {
            let espionage = paths.iter().any(|p| {
                dictator_core::classified::is_classified(camino::Utf8Path::new(p.as_str()))
            });
            self.state
                .lock()
                .unwrap()
                .record_classified_staged(espionage);
        }

        let args = Some(serde_json::json!({
            "paths": paths, "workspace": workspace, "cursor": params.0.cursor,
        }));
        let response = handle_stalint(Value::Null, args, Arc::clone(&self.state), ctx.progress());
        let mut result = extract_tool_result(response, "stalint")?;

        // Staged classified files are a commit-in-progress leak: escalate
        if params.0.staged
            && let Some(violations) = result
                .pointer_mut("/structuredContent/violations")
                .and_then(Value::as_array_mut)
        {
            for violation in violations {
                if violation["rule"] == dictator_core::classified::CLASSIFIED_RULE {
                    violation["message"] = Value::String(
                        "classified material staged for commit — unstage immediately".to_string(),
                    );
                }
            }
        }
        result_output(result)
    }

    /// Auto-fix structural violations (requires write permissions)
    #[mcp_tool(
        name = "dictator",
        title = "Dictator Auto-Fix",
        visible = "config_exists()",
        destructive = true,
        asks(form, roots, optional)
    )]
    async fn dictator(&self, ctx: Ctx<'_>, params: Parameters<DictatorParams>) -> ToolResult {
        let can_write = self.state.lock().unwrap().can_write;
        if !can_write {
            return Err(ToolError::Execution(
                "Write operations disabled in read-only mode".to_string(),
            ));
        }

        let workspace = validate_workspace(params.0.workspace.as_deref())?;
        let (ctx, workspace) = (&ctx, workspace.as_deref());
        drive(ctx, |at: Option<Asked>, answers| async move {
            let (dirs, approved, confirm) = match at {
                Some(Asked::Confirmation { dirs, shown }) => (dirs, Some(shown), true),
                at => {
                    // Owed since the call began, whatever its retries declare.
                    let confirm = matches!(at, Some(Asked::Roots { confirm: true }))
                        || ctx.supports_elicitation();
                    match scope_dirs(ctx, workspace, &answers, at.is_some()) {
                        Some(dirs) => (dirs, None, confirm),
                        None => {
                            let asked = Asked::Roots { confirm };
                            return Ok(Step::ask(asked, ROOTS, InputRequest::Roots)
                                .best_effort(ROOTS, ROOTS_TIMEOUT));
                        }
                    }
                }
            };
            let Some(paths) = changed_paths(&dirs, GitScope::Uncommitted) else {
                // Client supports roots but returned empty — hide both tools
                ctx.session.batch(|batch| {
                    batch.hide_tool("stalint");
                    batch.hide_tool("dictator");
                });
                return Ok(Step::Done(result_output(serde_json::json!({
                    "status": "unavailable",
                    "message": no_roots_message(ctx)
                }))?));
            };
            // The fixer gets the files the approval covers, never a directory to walk again.
            let mut paths: Vec<String> = paths
                .iter()
                .flat_map(|path| collect_files(std::path::Path::new(path)))
                .map(|file| std::fs::canonicalize(&file).unwrap_or(file))
                .map(|file| file.to_string_lossy().into_owned())
                .collect();
            paths.sort_unstable();
            paths.dedup();

            if paths.is_empty() {
                return Ok(Step::Done(result_output(serde_json::json!({
                    "status": "clean",
                    "fixed": []
                }))?));
            }

            if confirm {
                let args = Some(serde_json::json!({
                    "paths": paths, "workspace": workspace, "limit": usize::MAX,
                }));
                let mut lint =
                    handle_stalint(Value::Null, args, Arc::clone(&self.state), None).result;
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                (&paths, lint.as_ref().map(Value::to_string)).hash(&mut hasher);
                let shown = hasher.finish();

                let Some(approved) = approved else {
                    if let Some(found) = lint
                        .as_mut()
                        .and_then(|lint| lint.pointer_mut("/structuredContent"))
                    {
                        let returned = found["violations"].as_array_mut().map(|violations| {
                            violations.truncate(DEFAULT_STALINT_LIMIT);
                            violations.len()
                        });
                        found["returned"] = serde_json::json!(returned);
                    }
                    let lint_summary = lint
                        .and_then(|r| serde_json::to_string_pretty(&r).ok())
                        .unwrap_or_else(|| "unknown violations".to_string());
                    let mut files = paths[..paths.len().min(SHOWN_PATHS)].join("\n");
                    if paths.len() > SHOWN_PATHS {
                        files.push_str(&format!("\n... and {} more", paths.len() - SHOWN_PATHS));
                    }
                    let message = format!(
                        "dictator will auto-fix the following violations:\n\n\
                         {lint_summary}\n\nin:\n\n{files}\n\nConfirm?"
                    );
                    let schema = ElicitationSchema::confirm_with_field("approve");
                    let checkpoint = Asked::Confirmation { dirs, shown };
                    return Ok(Step::ask(checkpoint, CONFIRM, form(message, &schema)));
                };
                confirmed(&answers)?;
                // A checkpoint is replayable: the approval only covers what was shown.
                if approved != shown {
                    return Err(ToolError::Execution(
                        "files or violations changed since they were confirmed; \
                         call dictator again"
                            .into(),
                    ));
                }
            }

            let args = Some(serde_json::json!({ "paths": paths, "workspace": workspace }));
            let response =
                handle_dictator(Value::Null, args, Arc::clone(&self.state), ctx.progress());
            let result = extract_tool_result(response, "dictator")?;
            Ok(Step::Done(result_output(result)?))
        })
        .await
    }
}
