//! MCP tool contracts over real stdio, confined to disposable workspaces.

use serde_json::{Value, json};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

async fn request(
    input: &mut ChildStdin,
    output: &mut BufReader<ChildStdout>,
    id: u64,
    method: &str,
    params: Value,
) -> Value {
    let line = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
    input
        .write_all(format!("{line}\n").as_bytes())
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            let mut line = String::new();
            assert!(
                output.read_line(&mut line).await.unwrap() > 0,
                "server exited"
            );
            let mut response: Value = serde_json::from_str(&line).unwrap();
            if response.get("id") == Some(&json!(id)) {
                assert!(response.get("error").is_none(), "{response}");
                return response["result"].take();
            }
        }
    })
    .await
    .expect("MCP response timed out")
}

fn tool_names(result: &Value) -> Vec<&str> {
    result["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect()
}

async fn start_server(workspace: &Path) -> (Child, ChildStdin, BufReader<ChildStdout>) {
    start_server_as(workspace, json!({})).await
}

async fn start_server_as(
    workspace: &Path,
    capabilities: Value,
) -> (Child, ChildStdin, BufReader<ChildStdout>) {
    std::fs::write(workspace.join(".dictate.toml"), "[decree.supreme]\n").unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_dictator"))
        .arg("mcp")
        .current_dir(workspace)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    request(
        &mut input,
        &mut output,
        1,
        "initialize",
        json!({
            "protocolVersion": "2025-11-25",
            "capabilities": capabilities,
            "clientInfo": {"name": "stdio-regression", "version": "1"}
        }),
    )
    .await;
    input
        .write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n")
        .await
        .unwrap();
    (child, input, output)
}

#[tokio::test]
async fn watch_and_unwatch_swap_the_session_catalog() {
    let workspace = tempfile::tempdir().unwrap();
    std::fs::write(workspace.path().join("probe.txt"), "clean\n").unwrap();
    let (mut child, mut input, mut output) = start_server(workspace.path()).await;
    let tools = request(&mut input, &mut output, 2, "tools/list", json!({})).await;
    assert!(tool_names(&tools).contains(&"stalint_watch"));
    assert!(!tool_names(&tools).contains(&"stalint_unwatch"));
    let watched = request(
        &mut input,
        &mut output,
        3,
        "tools/call",
        json!({"name": "stalint_watch", "arguments": {"paths": ["probe.txt"]}}),
    )
    .await;
    assert_ne!(watched["isError"], true, "{watched}");
    let tools = request(&mut input, &mut output, 4, "tools/list", json!({})).await;
    assert!(!tool_names(&tools).contains(&"stalint_watch"));
    assert!(tool_names(&tools).contains(&"stalint_unwatch"));
    let stopped = request(
        &mut input,
        &mut output,
        5,
        "tools/call",
        json!({"name": "stalint_unwatch", "arguments": {}}),
    )
    .await;
    assert_ne!(stopped["isError"], true, "{stopped}");
    let tools = request(&mut input, &mut output, 6, "tools/list", json!({})).await;
    assert!(tool_names(&tools).contains(&"stalint_watch"));
    assert!(!tool_names(&tools).contains(&"stalint_unwatch"));
    child.kill().await.unwrap();
    child.wait().await.unwrap();
}

#[tokio::test]
async fn watch_and_unwatch_swap_the_catalog_of_a_stateless_client() {
    let workspace = tempfile::tempdir().unwrap();
    std::fs::write(workspace.path().join("probe.txt"), "clean\n").unwrap();
    let (mut child, mut input, mut output) = start_server(workspace.path()).await;
    let meta = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {}
    });
    let tools = request(
        &mut input,
        &mut output,
        2,
        "tools/list",
        json!({"_meta": meta}),
    )
    .await;
    assert!(tool_names(&tools).contains(&"stalint_watch"));
    assert!(!tool_names(&tools).contains(&"stalint_unwatch"));
    let watched = request(
        &mut input,
        &mut output,
        3,
        "tools/call",
        json!({
            "name": "stalint_watch",
            "arguments": {"paths": ["probe.txt"]},
            "_meta": meta
        }),
    )
    .await;
    assert_ne!(watched["isError"], true, "{watched}");
    let tools = request(
        &mut input,
        &mut output,
        4,
        "tools/list",
        json!({"_meta": meta}),
    )
    .await;
    assert!(!tool_names(&tools).contains(&"stalint_watch"));
    assert!(tool_names(&tools).contains(&"stalint_unwatch"));
    let stopped = request(
        &mut input,
        &mut output,
        5,
        "tools/call",
        json!({"name": "stalint_unwatch", "arguments": {}, "_meta": meta}),
    )
    .await;
    assert_ne!(stopped["isError"], true, "{stopped}");
    let tools = request(
        &mut input,
        &mut output,
        6,
        "tools/list",
        json!({"_meta": meta}),
    )
    .await;
    assert!(tool_names(&tools).contains(&"stalint_watch"));
    assert!(!tool_names(&tools).contains(&"stalint_unwatch"));
    child.kill().await.unwrap();
    child.wait().await.unwrap();
}

const DIRTY: &str = "x   \n";

async fn stateless_fix(
    input: &mut ChildStdin,
    output: &mut BufReader<ChildStdout>,
    id: u64,
    capabilities: Value,
    resume: Option<(&Value, Value)>,
) -> Value {
    let mut params = json!({
        "name": "dictator",
        "arguments": {},
        "_meta": {
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientCapabilities": capabilities
        }
    });
    if let Some((asked, answers)) = resume {
        params["requestState"] = asked["requestState"].clone();
        params["inputResponses"] = answers;
    }
    request(input, output, id, "tools/call", params).await
}

#[tokio::test]
async fn stateless_fix_waits_for_the_confirmation_it_asked_for() {
    let elicitation = json!({"elicitation": {"form": {}}});
    let accept = json!({"action": "accept", "content": {"approve": true}});
    for (answer, fixed) in [(accept, true), (json!({"action": "decline"}), false)] {
        let workspace = tempfile::tempdir().unwrap();
        let probe = workspace.path().join("probe.txt");
        std::fs::write(&probe, DIRTY).unwrap();
        let (_child, mut input, mut output) = start_server(workspace.path()).await;
        let asked = stateless_fix(&mut input, &mut output, 2, elicitation.clone(), None).await;
        assert_eq!(asked["resultType"], "input_required", "{asked}");
        assert!(asked["inputRequests"]["confirm"].is_object(), "{asked}");
        assert_eq!(std::fs::read_to_string(&probe).unwrap(), DIRTY);
        let resume = Some((&asked, json!({"confirm": answer})));
        let result = stateless_fix(&mut input, &mut output, 3, elicitation.clone(), resume).await;
        assert_eq!(result["isError"] == true, !fixed, "{result}");
        assert_eq!(std::fs::read_to_string(&probe).unwrap() != DIRTY, fixed);
    }
}

#[tokio::test]
async fn stateless_fix_refuses_an_approval_of_other_violations() {
    let elicitation = json!({"elicitation": {"form": {}}});
    let workspace = tempfile::tempdir().unwrap();
    let probe = workspace.path().join("probe.txt");
    std::fs::write(&probe, DIRTY).unwrap();
    let (_child, mut input, mut output) = start_server(workspace.path()).await;
    let asked = stateless_fix(&mut input, &mut output, 2, elicitation.clone(), None).await;
    assert_eq!(asked["resultType"], "input_required", "{asked}");
    let changed = DIRTY.repeat(2);
    std::fs::write(&probe, &changed).unwrap();
    let accept = json!({"action": "accept", "content": {"approve": true}});
    let resume = Some((&asked, json!({"confirm": accept})));
    let result = stateless_fix(&mut input, &mut output, 3, elicitation, resume).await;
    assert_eq!(result["isError"], true, "{result}");
    assert_eq!(std::fs::read_to_string(&probe).unwrap(), changed);
}

#[tokio::test]
async fn stateless_fix_refuses_an_approval_of_another_file() {
    let elicitation = json!({"elicitation": {"form": {}}});
    let workspace = tempfile::tempdir().unwrap();
    let root = workspace.path().canonicalize().unwrap();
    let git = std::process::Command::new("git")
        .args(["init", "--quiet"])
        .current_dir(&root)
        .status()
        .unwrap();
    assert!(git.success());
    std::fs::create_dir_all(root.join(".git/info")).unwrap();
    std::fs::write(root.join(".git/info/exclude"), ".dictate.toml\n").unwrap();
    std::fs::write(root.join("a.txt"), DIRTY).unwrap();
    let (_child, mut input, mut output) = start_server(&root).await;
    let asked = stateless_fix(&mut input, &mut output, 2, elicitation.clone(), None).await;
    assert_eq!(asked["resultType"], "input_required", "{asked}");
    let message = asked["inputRequests"]["confirm"]["params"]["message"].as_str();
    assert!(message.unwrap().contains("a.txt"), "{asked}");
    std::fs::rename(root.join("a.txt"), root.join("b.txt")).unwrap();
    let accept = json!({"confirm": {"action": "accept", "content": {"approve": true}}});
    let result = stateless_fix(
        &mut input,
        &mut output,
        3,
        elicitation,
        Some((&asked, accept)),
    )
    .await;
    assert_eq!(result["isError"], true, "{result}");
    assert_eq!(std::fs::read_to_string(root.join("b.txt")).unwrap(), DIRTY);
}

#[tokio::test]
async fn stateless_fix_covers_the_files_and_violations_past_the_preview() {
    let elicitation = json!({"elicitation": {"form": {}}});
    let accept = json!({"confirm": {"action": "accept", "content": {"approve": true}}});
    let first_page = DIRTY.repeat(10);
    for change in ["none", "rename", "rewrite"] {
        let workspace = tempfile::tempdir().unwrap();
        let root = workspace.path().canonicalize().unwrap();
        std::fs::write(root.join("a.txt"), &first_page).unwrap();
        std::fs::write(root.join("y.txt"), DIRTY).unwrap();
        let (_child, mut input, mut output) = start_server(&root).await;
        let asked = stateless_fix(&mut input, &mut output, 2, elicitation.clone(), None).await;
        let message = asked["inputRequests"]["confirm"]["params"]["message"].as_str();
        let message = message.unwrap_or_else(|| panic!("{asked}"));
        assert!(message.contains("\"total\": 11"), "{message}");
        assert!(message.contains("\"returned\": 10"), "{message}");
        assert!(
            message.contains("a.txt") && message.contains("y.txt"),
            "{message}"
        );
        let last = if change == "rename" { "z.txt" } else { "y.txt" };
        let after = if change == "rewrite" {
            "\nx   \n"
        } else {
            DIRTY
        };
        std::fs::rename(root.join("y.txt"), root.join(last)).unwrap();
        std::fs::write(root.join(last), after).unwrap();
        let resume = Some((&asked, accept.clone()));
        let result = stateless_fix(&mut input, &mut output, 3, elicitation.clone(), resume).await;
        assert_eq!(
            result["isError"] == true,
            change != "none",
            "{change}: {result}"
        );
        let fixed =
            |file: &str, dirty: &str| std::fs::read_to_string(root.join(file)).unwrap() != dirty;
        assert_eq!(fixed("a.txt", &first_page), change == "none", "{change}");
        assert_eq!(fixed(last, after), change == "none", "{change}");
    }
}

#[tokio::test]
async fn stateless_fix_asks_roots_once_then_the_confirmation() {
    let capabilities = json!({"roots": {}, "elicitation": {"form": {}}});
    let workspace = tempfile::tempdir().unwrap();
    let root = workspace.path().canonicalize().unwrap();
    std::fs::write(root.join("probe.txt"), DIRTY).unwrap();
    let (_child, mut input, mut output) = start_server(&root).await;
    let asked = stateless_fix(&mut input, &mut output, 2, capabilities.clone(), None).await;
    assert_eq!(
        asked["inputRequests"]["roots"]["method"], "roots/list",
        "{asked}"
    );
    let roots = json!({"roots": {"roots": [{"uri": format!("file://{}", root.display())}]}});
    let resume = Some((&asked, roots));
    let asked = stateless_fix(&mut input, &mut output, 3, capabilities.clone(), resume).await;
    assert!(asked["inputRequests"]["roots"].is_null(), "{asked}");
    assert!(asked["inputRequests"]["confirm"].is_object(), "{asked}");
    let accept = json!({"confirm": {"action": "accept", "content": {"approve": true}}});
    let resume = Some((&asked, accept));
    let result = stateless_fix(&mut input, &mut output, 4, capabilities, resume).await;
    assert_ne!(result["isError"], true, "{result}");
    assert!(result["inputRequests"].is_null(), "{result}");
    assert_ne!(
        std::fs::read_to_string(root.join("probe.txt")).unwrap(),
        DIRTY
    );
}

#[tokio::test]
async fn stateless_fix_runs_unconfirmed_for_a_client_without_elicitation() {
    let workspace = tempfile::tempdir().unwrap();
    let probe = workspace.path().join("probe.txt");
    std::fs::write(&probe, DIRTY).unwrap();
    let (_child, mut input, mut output) = start_server(workspace.path()).await;
    let result = stateless_fix(&mut input, &mut output, 2, json!({}), None).await;
    assert_ne!(result["isError"], true, "{result}");
    assert_ne!(result["resultType"], "input_required", "{result}");
    assert_ne!(std::fs::read_to_string(&probe).unwrap(), DIRTY);
}

#[tokio::test]
async fn session_fix_asks_roots_once_then_the_confirmation() {
    let workspace = tempfile::tempdir().unwrap();
    let root = workspace.path().canonicalize().unwrap();
    std::fs::write(root.join("probe.txt"), DIRTY).unwrap();
    let capabilities = json!({"roots": {}, "elicitation": {"form": {}}});
    let (_child, mut input, mut output) = start_server_as(&root, capabilities).await;
    let call = json!({
        "jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": {"name": "dictator", "arguments": {}}
    });
    input
        .write_all(format!("{call}\n").as_bytes())
        .await
        .unwrap();
    let mut asked = Vec::new();
    let result = tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            let mut line = String::new();
            assert!(output.read_line(&mut line).await.unwrap() > 0);
            let mut message: Value = serde_json::from_str(&line).unwrap();
            let answer = match message["method"].as_str() {
                Some("roots/list") => {
                    json!({"roots": [{"uri": format!("file://{}", root.display())}]})
                }
                Some("elicitation/create") => {
                    assert_eq!(
                        std::fs::read_to_string(root.join("probe.txt")).unwrap(),
                        DIRTY
                    );
                    json!({"action": "accept", "content": {"approve": true}})
                }
                _ if message["id"] == 2 => return message["result"].take(),
                _ => continue,
            };
            asked.push(message["method"].as_str().unwrap().to_owned());
            let reply = json!({"jsonrpc": "2.0", "id": message["id"], "result": answer});
            input
                .write_all(format!("{reply}\n").as_bytes())
                .await
                .unwrap();
        }
    })
    .await
    .expect("MCP response timed out");
    assert_ne!(result["isError"], true, "{result}");
    assert_eq!(asked, ["roots/list", "elicitation/create"]);
    assert_ne!(
        std::fs::read_to_string(root.join("probe.txt")).unwrap(),
        DIRTY
    );
}

#[tokio::test]
async fn session_without_a_roots_answer_falls_back_to_the_working_directory() {
    for (tool, silent) in [("stalint", false), ("dictator", false), ("stalint", true)] {
        let workspace = tempfile::tempdir().unwrap();
        let root = workspace.path().canonicalize().unwrap();
        std::fs::write(root.join("probe.txt"), DIRTY).unwrap();
        let (_child, mut input, mut output) = start_server_as(&root, json!({"roots": {}})).await;
        let call = json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": {"name": tool, "arguments": {}}
        });
        input
            .write_all(format!("{call}\n").as_bytes())
            .await
            .unwrap();
        let mut asked = 0;
        let result = tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                let mut line = String::new();
                assert!(output.read_line(&mut line).await.unwrap() > 0);
                let mut message: Value = serde_json::from_str(&line).unwrap();
                if message["id"] == 2 && message["method"].is_null() {
                    return message["result"].take();
                }
                if message["method"] != "roots/list" {
                    continue;
                }
                asked += 1;
                if !silent {
                    let reply = json!({
                        "jsonrpc": "2.0", "id": message["id"],
                        "error": {"code": -32603, "message": "no roots today"}
                    });
                    input
                        .write_all(format!("{reply}\n").as_bytes())
                        .await
                        .unwrap();
                }
            }
        })
        .await
        .expect("MCP response timed out");
        assert_eq!(asked, 1, "{tool}");
        assert_ne!(result["isError"], true, "{tool}: {result}");
        let fixed = std::fs::read_to_string(root.join("probe.txt")).unwrap() != DIRTY;
        if tool == "dictator" {
            assert!(fixed, "{result}");
        } else {
            assert!(
                result.to_string().contains("trailing-whitespace"),
                "{result}"
            );
        }
    }
}

#[tokio::test]
async fn stalint_cursor_reaches_the_remaining_findings() {
    let workspace = tempfile::tempdir().unwrap();
    for file in ["b.txt", "a.txt"] {
        std::fs::write(workspace.path().join(file), "x   \n".repeat(8)).unwrap();
    }
    let (_child, mut input, mut output) = start_server(workspace.path()).await;
    let tools = request(&mut input, &mut output, 2, "tools/list", json!({})).await;
    let stalint = tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "stalint")
        .unwrap();
    assert!(stalint["inputSchema"]["properties"].get("cursor").is_some());

    let call = |args: Value| json!({"name": "stalint", "arguments": args});
    let first = request(&mut input, &mut output, 3, "tools/call", call(json!({}))).await;
    let first = &first["structuredContent"]["structuredContent"];
    assert_eq!(first["total"], 16);
    assert_eq!(first["returned"], 10);
    let cursor = first["nextCursor"].as_str().unwrap();
    let last = request(
        &mut input,
        &mut output,
        4,
        "tools/call",
        call(json!({"cursor": cursor})),
    )
    .await;
    let last = &last["structuredContent"]["structuredContent"];
    assert_eq!(last["returned"], 6);
    assert!(last.get("nextCursor").is_none());
    let findings: Vec<_> = [first, last]
        .into_iter()
        .flat_map(|page| page["violations"].as_array().unwrap())
        .map(|v| (v["file"].as_str().unwrap(), v["line"].as_u64().unwrap()))
        .collect();
    let expected: Vec<_> = ["a.txt", "b.txt"]
        .into_iter()
        .flat_map(|file| (1..=8).map(move |line| (file, line)))
        .collect();
    assert_eq!(findings, expected);

    let invalid = request(
        &mut input,
        &mut output,
        5,
        "tools/call",
        call(json!({"cursor": "not-a-cursor"})),
    )
    .await;
    assert_eq!(invalid["isError"], true, "{invalid}");
}
