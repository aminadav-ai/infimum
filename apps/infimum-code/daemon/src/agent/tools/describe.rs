//! Localized UI titles and compact timeline metadata for native agent tools
//! across English (`lang_id = 0`), Russian (`lang_id = 1`), and Chinese (`lang_id = 2`).

use serde_json::Value;

use crate::studio_abi::{STEP_KIND_CMD, STEP_KIND_TOOL};

const STEP_KIND_READ: i64 = STEP_KIND_TOOL;
const STEP_KIND_EDIT: i64 = STEP_KIND_TOOL;
const STEP_KIND_SEARCH: i64 = STEP_KIND_TOOL;
const STEP_KIND_VERIFY: i64 = STEP_KIND_CMD;

#[inline]
fn t3<'a>(lang_id: i32, en: &'a str, ru: &'a str, zh: &'a str) -> &'a str {
    match lang_id {
        1 => ru,
        2 => zh,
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
                t3(
                    lang_id,
                    "Listing project files…",
                    "Изучаю структуру проекта…",
                    "列出项目文件…",
                )
                .to_string()
            } else {
                format!(
                    "{} {sub}…",
                    t3(lang_id, "Listing files in", "Изучаю файлы в", "列出目录文件")
                )
            }
        }
        "search_project" => format!(
            "{} «{q}»…",
            t3(lang_id, "Searching", "Ищу", "搜索")
        ),
        "find_references" => {
            let sym = args.get("symbol").and_then(|v| v.as_str()).unwrap_or("");
            format!(
                "{} {sym}…",
                t3(
                    lang_id,
                    "Finding references to",
                    "Ищу упоминания",
                    "查找引用"
                )
            )
        }
        "get_file_outline" => format!(
            "{} {p}…",
            t3(lang_id, "Reading outline", "Читаю структуру", "读取大纲")
        ),
        "read_project_file" => format!(
            "{} {p}…",
            t3(lang_id, "Reading", "Читаю", "读取")
        ),
        "get_symbol" => {
            let sym = args.get("name").and_then(|v| v.as_str()).unwrap_or("");
            format!(
                "{} {sym} ({p})…",
                t3(lang_id, "Reading symbol", "Читаю символ", "读取符号")
            )
        }
        "replace_symbol" => {
            let sym = args.get("name").and_then(|v| v.as_str()).unwrap_or("");
            format!(
                "{} {sym} ({p})…",
                t3(lang_id, "Updating symbol", "Обновляю символ", "更新符号")
            )
        }
        "apply_patch" => t3(
            lang_id,
            "Applying multi-file patch…",
            "Применяю патч…",
            "应用多文件补丁…",
        )
        .to_string(),
        "edit_project_file" => format!(
            "{} {p}…",
            t3(lang_id, "Editing", "Редактирую", "编辑")
        ),
        "batch_edit_project_file" => {
            let cnt = args
                .get("edits")
                .and_then(|v| v.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
            match lang_id {
                1 => format!("Пакетно редактирую {p} ({cnt} правок)…"),
                2 => format!("批量编辑 {p}（{cnt} 处修改）…"),
                _ => format!("Batch editing {p} ({cnt} edits)…"),
            }
        }
        "write_project_file" => format!(
            "{} {p}…",
            t3(lang_id, "Writing", "Записываю", "写入")
        ),
        "delete_project_file" => format!(
            "{} {p}…",
            t3(lang_id, "Deleting", "Удаляю", "删除")
        ),
        "move_project_file" => {
            let from = args.get("from").and_then(|v| v.as_str()).unwrap_or("");
            let to = args.get("to").and_then(|v| v.as_str()).unwrap_or("");
            format!(
                "{} {from} → {to}…",
                t3(lang_id, "Moving", "Перемещаю", "移动")
            )
        }
        "read_infimum_guide" => t3(
            lang_id,
            "Reading Infimum Lang reference…",
            "Читаю справочник Infimum Lang…",
            "阅读 Infimum Lang 参考文档…",
        )
        .to_string(),
        "read_infimum_std" => {
            let f = args.get("file").and_then(|v| v.as_str()).unwrap_or("list");
            format!(
                "{} {f}…",
                t3(lang_id, "Reading std/", "Читаю std/", "读取 std/")
            )
        }
        "read_infimum_template" => {
            let k = args.get("kind").and_then(|v| v.as_str()).unwrap_or("list");
            format!(
                "{} {k}…",
                t3(
                    lang_id,
                    "Reading starter template",
                    "Читаю шаблон капсулы",
                    "读取胶囊模板"
                )
            )
        }
        "verify_infimum_file" => format!(
            "{} {p}…",
            t3(lang_id, "Verifying (Z3)", "Верифицирую (Z3)", "Z3 形式验证")
        ),
        "compile_infimum_wasm" => format!(
            "{} {p}…",
            t3(lang_id, "Compiling .ifw", "Компилирую .ifw", "编译 .ifw")
        ),
        "run_infimum_capsule" => format!(
            "{} {p}…",
            t3(
                lang_id,
                "Running capsule in infimum-web",
                "Запускаю капсулу в infimum-web",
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
                t3(
                    lang_id,
                    "Waiting for GitHub Actions CI…",
                    "Ожидаю GitHub Actions CI…",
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
                t3(lang_id, "Fetching", "Загружаю", "抓取")
            )
        }
        "web_search" => {
            let short: String = q.chars().take(48).collect();
            format!(
                "{} «{short}»…",
                t3(lang_id, "Searching web", "Ищу в интернете", "网络搜索")
            )
        }
        "run_project_command" => {
            let short: String = cmd.chars().take(48).collect();
            format!(
                "{} `{short}`…",
                t3(lang_id, "Running", "Выполняю", "执行命令")
            )
        }
        _ => format!(
            "{} {name}…",
            t3(lang_id, "Calling", "Вызываю", "调用")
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
                t3(
                    lang_id,
                    "List project files",
                    "Обзор файлов проекта",
                    "列出项目文件",
                )
                .to_string(),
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
                t3(lang_id, "Search code", "Поиск по коду", "搜索代码").to_string(),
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
                t3(lang_id, "Find references", "Поиск ссылок (AST)", "查找引用 (AST)").to_string(),
                detail,
            )
        }
        "get_file_outline" => (
            STEP_KIND_READ,
            t3(lang_id, "File outline", "Структура файла", "文件大纲").to_string(),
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
                t3(lang_id, "Read file", "Чтение файла", "读取文件").to_string(),
                detail,
            )
        }
        "get_symbol" => {
            let sym = args.get("name").and_then(|v| v.as_str()).unwrap_or("");
            (
                STEP_KIND_READ,
                t3(lang_id, "Read symbol", "Чтение символа", "读取符号").to_string(),
                format!("{p} :: {sym}"),
            )
        }
        "replace_symbol" => {
            let sym = args.get("name").and_then(|v| v.as_str()).unwrap_or("");
            (
                STEP_KIND_EDIT,
                t3(lang_id, "Update symbol", "Замена символа", "更新符号").to_string(),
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
                t3(lang_id, "Validate patch", "Проверка патча", "校验补丁")
            } else {
                t3(lang_id, "Apply patch", "Патч (unified diff)", "应用补丁")
            };
            (STEP_KIND_EDIT, title.to_string(), detail)
        }
        "edit_project_file" => (
            STEP_KIND_EDIT,
            t3(lang_id, "Edit file", "Правка файла", "编辑文件").to_string(),
            p.to_string(),
        ),
        "batch_edit_project_file" => {
            let cnt = args
                .get("edits")
                .and_then(|v| v.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
            let detail = match lang_id {
                1 => format!("{p} ({cnt} правок)"),
                2 => format!("{p}（{cnt} 处）"),
                _ => format!("{p} ({cnt} edits)"),
            };
            (
                STEP_KIND_EDIT,
                t3(lang_id, "Batch edit", "Пакетная правка", "批量编辑").to_string(),
                detail,
            )
        }
        "write_project_file" => (
            STEP_KIND_EDIT,
            t3(lang_id, "Write file", "Запись файла", "写入文件").to_string(),
            p.to_string(),
        ),
        "delete_project_file" => (
            STEP_KIND_EDIT,
            t3(lang_id, "Delete file", "Удаление файла", "删除文件").to_string(),
            p.to_string(),
        ),
        "move_project_file" => {
            let from = args.get("from").and_then(|v| v.as_str()).unwrap_or("");
            let to = args.get("to").and_then(|v| v.as_str()).unwrap_or("");
            (
                STEP_KIND_EDIT,
                t3(lang_id, "Move file", "Перемещение файла", "移动文件").to_string(),
                format!("{from} → {to}"),
            )
        }
        "read_infimum_guide" => (
            STEP_KIND_READ,
            t3(
                lang_id,
                "Infimum Lang reference",
                "Справочник Infimum Lang",
                "Infimum Lang 参考文档",
            )
            .to_string(),
            "INFIMUM_LANG_GUIDE.md".to_string(),
        ),
        "read_infimum_std" => {
            let f = args.get("file").and_then(|v| v.as_str()).unwrap_or("list");
            (
                STEP_KIND_READ,
                t3(lang_id, "Read std module", "Чтение модуля std/", "读取 std 模块").to_string(),
                f.to_string(),
            )
        }
        "read_infimum_template" => {
            let k = args.get("kind").and_then(|v| v.as_str()).unwrap_or("list");
            (
                STEP_KIND_READ,
                t3(lang_id, "Capsule template", "Шаблон капсулы", "胶囊模板").to_string(),
                k.to_string(),
            )
        }
        "verify_infimum_file" => (
            STEP_KIND_VERIFY,
            t3(lang_id, "Z3 verification", "Верификация Z3", "Z3 形式验证").to_string(),
            p.to_string(),
        ),
        "compile_infimum_wasm" => (
            STEP_KIND_VERIFY,
            t3(lang_id, "Compile .ifw", "Компиляция .ifw", "编译 .ifw").to_string(),
            p.to_string(),
        ),
        "run_infimum_capsule" => (
            STEP_KIND_VERIFY,
            t3(lang_id, "Run capsule", "Запуск капсулы", "运行胶囊").to_string(),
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
                "test" => t3(lang_id, "Cargo tests", "Тесты Cargo", "Cargo 测试"),
                "clippy" => "Cargo clippy",
                "build" => t3(lang_id, "Cargo build", "Сборка Cargo", "Cargo 构建"),
                _ => t3(lang_id, "Cargo check", "Проверка Cargo", "Cargo 检查"),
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
                t3(lang_id, "Fetch URL", "Загрузка URL", "抓取网页").to_string(),
                url.chars().take(72).collect(),
            )
        }
        "web_search" => (
            STEP_KIND_SEARCH,
            t3(lang_id, "Web search", "Поиск в интернете", "网络搜索").to_string(),
            format!("«{}»", q.chars().take(64).collect::<String>()),
        ),
        "run_project_command" => {
            let short: String = cmd.chars().take(80).collect();
            (
                STEP_KIND_CMD,
                t3(lang_id, "Run command", "Команда терминала", "执行终端命令").to_string(),
                short,
            )
        }
        _ => (
            STEP_KIND_CMD,
            format!("{} {name}", t3(lang_id, "Tool", "Инструмент", "工具")),
            String::new(),
        ),
    }
}
