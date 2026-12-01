//! Localized UI titles and compact timeline metadata for native agent tools
//! across English (`lang_id = 0`) and Chinese (`lang_id = 1`).

use serde_json::Value;

use crate::studio_abi::{STEP_KIND_CMD, STEP_KIND_TOOL};

const STEP_KIND_READ: i64 = STEP_KIND_TOOL;
const STEP_KIND_EDIT: i64 = STEP_KIND_TOOL;
const STEP_KIND_SEARCH: i64 = STEP_KIND_TOOL;
const STEP_KIND_VERIFY: i64 = STEP_KIND_CMD;

#[inline]
fn t2<'a>(lang_id: i32, en: &'a str, zh: &'a str) -> &'a str {
    match lang_id {
        1 => zh,
        _ => en,
    }
}

pub(in crate::agent) fn describe_tool_localized(name: &str, args: &Value, lang_id: i32) -> String {
    let p = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
    let q = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
    let cmd = args.get("command").and_then(|v| v.as_str()).unwrap_or("");
    match name {
        "list_project_files" => {
            let sub = args.get("subdir").and_then(|v| v.as_str()).unwrap_or("");
            if sub.is_empty() {
                t2(lang_id, "Listing project files…", "列出项目文件…").to_string()
            } else {
                format!(
                    "{} {sub}…",
                    t2(lang_id, "Listing files in", "列出目录文件")
                )
            }
        }
        "search_project" => format!(
            "{} «{q}»…",
            t2(lang_id, "Searching", "搜索")
        ),
        "find_references" => {
            let sym = args.get("symbol").and_then(|v| v.as_str()).unwrap_or("");
            format!(
                "{} {sym}…",
                t2(lang_id, "Finding references to", "查找引用")
            )
        }
        "get_file_outline" => format!(
            "{} {p}…",
            t2(lang_id, "Reading outline", "读取大纲")
        ),
        "read_project_file" => format!(
            "{} {p}…",
            t2(lang_id, "Reading", "读取")
        ),
        "get_symbol" => {
            let sym = args.get("name").and_then(|v| v.as_str()).unwrap_or("");
            format!(
                "{} {sym} ({p})…",
                t2(lang_id, "Reading symbol", "读取符号")
            )
        }
        "replace_symbol" => {
            let sym = args.get("name").and_then(|v| v.as_str()).unwrap_or("");
            format!(
                "{} {sym} ({p})…",
                t2(lang_id, "Updating symbol", "更新符号")
            )
        }
        "apply_patch" => t2(
            lang_id,
            "Applying multi-file patch…",
            "应用多文件补丁…",
        )
        .to_string(),
        "edit_project_file" => format!(
            "{} {p}…",
            t2(lang_id, "Editing", "编辑")
        ),
        "batch_edit_project_file" => {
            let cnt = args
                .get("edits")
                .and_then(|v| v.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
            match lang_id {
                1 => format!("批量编辑 {p}（{cnt} 处修改）…"),
                _ => format!("Batch editing {p} ({cnt} edits)…"),
            }
        }
        "write_project_file" => format!(
            "{} {p}…",
            t2(lang_id, "Writing", "写入")
        ),
        "delete_project_file" => format!(
            "{} {p}…",
            t2(lang_id, "Deleting", "删除")
        ),
        "move_project_file" => {
            let from = args.get("from").and_then(|v| v.as_str()).unwrap_or("");
            let to = args.get("to").and_then(|v| v.as_str()).unwrap_or("");
            format!(
                "{} {from} → {to}…",
                t2(lang_id, "Moving", "移动")
            )
        }
        "read_infimum_guide" => t2(
            lang_id,
            "Reading Infimum Lang reference…",
            "阅读 Infimum Lang 参考文档…",
        )
        .to_string(),
        "read_infimum_std" => {
            let f = args.get("file").and_then(|v| v.as_str()).unwrap_or("list");
            format!(
                "{} {f}…",
                t2(lang_id, "Reading std/", "读取 std/")
            )
        }
        "read_infimum_template" => {
            let k = args.get("kind").and_then(|v| v.as_str()).unwrap_or("list");
            format!(
                "{} {k}…",
                t2(lang_id, "Reading starter template", "读取胶囊模板")
            )
        }
        "verify_infimum_file" => format!(
            "{} {p}…",
            t2(lang_id, "Verifying (Z3)", "Z3 形式验证")
        ),
        "compile_infimum_wasm" => format!(
            "{} {p}…",
            t2(lang_id, "Compiling .ifw", "编译 .ifw")
        ),
        "run_infimum_capsule" => format!(
            "{} {p}…",
            t2(
                lang_id,
                "Running capsule in infimum-web",
                "在 infimum-web 中运行胶囊"
            )
        ),
        "cargo_check" => {
            let act = args.get("action").and_then(|v| v.as_str()).unwrap_or("check");
            let pkg = args.get("package").and_then(|v| v.as_str()).unwrap_or("");
            if pkg.is_empty() {
                format!("cargo {act}…")
            } else {
                format!("cargo {act} -p {pkg}…")
            }
        }
        "git_tool" => {
            let sub = args.get("subcommand").and_then(|v| v.as_str()).unwrap_or("status");
            format!("git {sub}…")
        }
        "gh_cli" => {
            if args.get("wait_ci").and_then(|v| v.as_bool()).unwrap_or(false) {
                t2(
                    lang_id,
                    "Waiting for GitHub Actions CI…",
                    "等待 GitHub Actions CI…",
                )
                .to_string()
            } else {
                let first = args
                    .get("args")
                    .and_then(|v| v.as_array())
                    .and_then(|a| a.first())
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                format!("gh {first}…")
            }
        }
        "wrangler_cli" => {
            let first = args
                .get("args")
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
                .and_then(|v| v.as_str())
                .unwrap_or("");
            format!("wrangler {first}…")
        }
        "web_fetch" => {
            let url = args.get("url").and_then(|v| v.as_str()).unwrap_or("");
            let short: String = url.chars().take(48).collect();
            format!(
                "{} {short}…",
                t2(lang_id, "Fetching", "抓取")
            )
        }
        "web_search" => {
            let short: String = q.chars().take(48).collect();
            format!(
                "{} «{short}»…",
                t2(lang_id, "Searching web", "网络搜索")
            )
        }
        "run_project_command" => {
            let short: String = cmd.chars().take(48).collect();
            format!(
                "{} `{short}`…",
                t2(lang_id, "Running", "执行命令")
            )
        }
        _ => format!(
            "{} {name}…",
            t2(lang_id, "Calling", "调用")
        ),
    }
}

/// Maps a tool invocation into a structured `(step_kind, title, detail)` triple
/// for the interactive Worklog / Timeline panel, localized by `lang_id`.
pub(in crate::agent) fn describe_tool_step(
    name: &str,
    args: &Value,
    lang_id: i32,
) -> (i64, String, String) {
    let p = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
    let q = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
    let cmd = args.get("command").and_then(|v| v.as_str()).unwrap_or("");
    match name {
        "list_project_files" => {
            let sub = args.get("subdir").and_then(|v| v.as_str()).unwrap_or(".");
            let pat = args.get("pattern").and_then(|v| v.as_str()).unwrap_or("");
            let detail = if pat.is_empty() {
                sub.to_string()
            } else {
                format!("{sub} ({pat})")
            };
            (
                STEP_KIND_SEARCH,
                t2(lang_id, "List project files", "列出项目文件").to_string(),
                detail,
            )
        }
        "search_project" => {
            let sub = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            let detail = if sub.is_empty() {
                format!("«{q}»")
            } else {
                format!("«{q}» in {sub}")
            };
            (
                STEP_KIND_SEARCH,
                t2(lang_id, "Search code", "搜索代码").to_string(),
                detail,
            )
        }
        "find_references" => {
            let sym = args.get("symbol").and_then(|v| v.as_str()).unwrap_or("");
            let sub = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            let detail = if sub.is_empty() {
                sym.to_string()
            } else {
                format!("{sym} in {sub}")
            };
            (
                STEP_KIND_SEARCH,
                t2(lang_id, "Find references", "查找引用 (AST)").to_string(),
                detail,
            )
        }
        "get_file_outline" => (
            STEP_KIND_READ,
            t2(lang_id, "File outline", "文件大纲").to_string(),
            p.to_string(),
        ),
        "read_project_file" => {
            let s = args.get("start_line").and_then(|v| v.as_u64());
            let e = args.get("end_line").and_then(|v| v.as_u64());
            let detail = match (s, e) {
                (Some(a), Some(b)) => format!("{p}:{a}-{b}"),
                (Some(a), None) => format!("{p}:{a}+"),
                _ => p.to_string(),
            };
            (
                STEP_KIND_READ,
                t2(lang_id, "Read file", "读取文件").to_string(),
                detail,
            )
        }
        "get_symbol" => {
            let sym = args.get("name").and_then(|v| v.as_str()).unwrap_or("");
            (
                STEP_KIND_READ,
                t2(lang_id, "Read symbol", "读取符号").to_string(),
                format!("{p} :: {sym}"),
            )
        }
        "replace_symbol" => {
            let sym = args.get("name").and_then(|v| v.as_str()).unwrap_or("");
            (
                STEP_KIND_EDIT,
                t2(lang_id, "Update symbol", "更新符号").to_string(),
                format!("{p} :: {sym}"),
            )
        }
        "apply_patch" => {
            let dry = args.get("dry_run").and_then(|v| v.as_bool()).unwrap_or(false);
            let files: Vec<&str> = args
                .get("patch")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .lines()
                .filter_map(|l| l.strip_prefix("+++ "))
                .map(|s| s.trim_start_matches("b/"))
                .filter(|s| *s != "/dev/null")
                .take(3)
                .collect();
            let detail = if files.is_empty() {
                "unified diff".to_string()
            } else {
                files.join(", ")
            };
            let title = if dry {
                t2(lang_id, "Validate patch", "校验补丁")
            } else {
                t2(lang_id, "Apply patch", "应用补丁")
            };
            (STEP_KIND_EDIT, title.to_string(), detail)
        }
        "edit_project_file" => (
            STEP_KIND_EDIT,
            t2(lang_id, "Edit file", "编辑文件").to_string(),
            p.to_string(),
        ),
        "batch_edit_project_file" => {
            let cnt = args
                .get("edits")
                .and_then(|v| v.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
            let detail = match lang_id {
                1 => format!("{p}（{cnt} 处）"),
                _ => format!("{p} ({cnt} edits)"),
            };
            (
                STEP_KIND_EDIT,
                t2(lang_id, "Batch edit", "批量编辑").to_string(),
                detail,
            )
        }
        "write_project_file" => (
            STEP_KIND_EDIT,
            t2(lang_id, "Write file", "写入文件").to_string(),
            p.to_string(),
        ),
        "delete_project_file" => (
            STEP_KIND_EDIT,
            t2(lang_id, "Delete file", "删除文件").to_string(),
            p.to_string(),
        ),
        "move_project_file" => {
            let from = args.get("from").and_then(|v| v.as_str()).unwrap_or("");
            let to = args.get("to").and_then(|v| v.as_str()).unwrap_or("");
            (
                STEP_KIND_EDIT,
                t2(lang_id, "Move file", "移动文件").to_string(),
                format!("{from} → {to}"),
            )
        }
        "read_infimum_guide" => (
            STEP_KIND_READ,
            t2(lang_id, "Infimum Lang reference", "Infimum Lang 参考文档").to_string(),
            "INFIMUM_LANG_GUIDE.md".to_string(),
        ),
        "read_infimum_std" => {
            let f = args.get("file").and_then(|v| v.as_str()).unwrap_or("list");
            (
                STEP_KIND_READ,
                t2(lang_id, "Read std module", "读取 std 模块").to_string(),
                f.to_string(),
            )
        }
        "read_infimum_template" => {
            let k = args.get("kind").and_then(|v| v.as_str()).unwrap_or("list");
            (
                STEP_KIND_READ,
                t2(lang_id, "Capsule template", "胶囊模板").to_string(),
                k.to_string(),
            )
        }
        "verify_infimum_file" => (
            STEP_KIND_VERIFY,
            t2(lang_id, "Z3 verification", "Z3 形式验证").to_string(),
            p.to_string(),
        ),
        "compile_infimum_wasm" => (
            STEP_KIND_VERIFY,
            t2(lang_id, "Compile .ifw", "编译 .ifw").to_string(),
            p.to_string(),
        ),
        "run_infimum_capsule" => (
            STEP_KIND_VERIFY,
            t2(lang_id, "Run capsule", "运行胶囊").to_string(),
            p.to_string(),
        ),
        "cargo_check" => {
            let act = args.get("action").and_then(|v| v.as_str()).unwrap_or("check");
            let pkg = args.get("package").and_then(|v| v.as_str()).unwrap_or("");
            let flt = args.get("filter").and_then(|v| v.as_str()).unwrap_or("");
            let mut detail = format!("cargo {act}");
            if args.get("workspace").and_then(|v| v.as_bool()).unwrap_or(false) && pkg.is_empty() {
                detail.push_str(" --workspace");
            }
            if !pkg.is_empty() {
                detail.push_str(&format!(" -p {pkg}"));
            }
            if args.get("all_targets").and_then(|v| v.as_bool()).unwrap_or(false) {
                detail.push_str(" --all-targets");
            }
            if !flt.is_empty() {
                detail.push_str(&format!(" {flt}"));
            }
            let title = match act {
                "test" => t2(lang_id, "Cargo tests", "Cargo 测试"),
                "clippy" => "Cargo clippy",
                "build" => t2(lang_id, "Cargo build", "Cargo 构建"),
                _ => t2(lang_id, "Cargo check", "Cargo 检查"),
            };
            (STEP_KIND_VERIFY, title.to_string(), detail)
        }
        "git_tool" => {
            let sub = args.get("subcommand").and_then(|v| v.as_str()).unwrap_or("status");
            let cwd = args.get("cwd").and_then(|v| v.as_str()).unwrap_or("");
            let detail = if cwd.is_empty() {
                format!("git {sub}")
            } else {
                format!("{cwd}: git {sub}")
            };
            (STEP_KIND_CMD, format!("Git {sub}"), detail)
        }
        "gh_cli" => {
            let cwd = args.get("cwd").and_then(|v| v.as_str()).unwrap_or("");
            if args.get("wait_ci").and_then(|v| v.as_bool()).unwrap_or(false) {
                (
                    STEP_KIND_CMD,
                    "GitHub Actions CI".to_string(),
                    if cwd.is_empty() {
                        "wait_ci".to_string()
                    } else {
                        cwd.to_string()
                    },
                )
            } else {
                let first = args
                    .get("args")
                    .and_then(|v| v.as_array())
                    .and_then(|a| a.first())
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let detail = if cwd.is_empty() {
                    format!("gh {first}")
                } else {
                    format!("{cwd}: gh {first}")
                };
                (STEP_KIND_CMD, "GitHub CLI".to_string(), detail)
            }
        }
        "wrangler_cli" => {
            let first = args
                .get("args")
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
                .and_then(|v| v.as_str())
                .unwrap_or("");
            (STEP_KIND_CMD, "Cloudflare Wrangler".to_string(), format!("wrangler {first}"))
        }
        "web_fetch" => {
            let url = args.get("url").and_then(|v| v.as_str()).unwrap_or("");
            (
                STEP_KIND_SEARCH,
                t2(lang_id, "Fetch URL", "抓取网页").to_string(),
                url.chars().take(72).collect(),
            )
        }
        "web_search" => (
            STEP_KIND_SEARCH,
            t2(lang_id, "Web search", "网络搜索").to_string(),
            format!("«{}»", q.chars().take(64).collect::<String>()),
        ),
        "run_project_command" => {
            let short: String = cmd.chars().take(80).collect();
            (
                STEP_KIND_CMD,
                t2(lang_id, "Run command", "执行终端命令").to_string(),
                short,
            )
        }
        _ => (
            STEP_KIND_CMD,
            format!("{} {name}", t2(lang_id, "Tool", "工具")),
            String::new(),
        ),
    }
}
