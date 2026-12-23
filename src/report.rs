use crate::{model::*, tr};
use serde_json::{Value, json};
use std::fmt::Write;

fn count(n: Option<u64>) -> String {
    n.map(|n| n.to_string()).unwrap_or_else(|| "—".into())
}
pub fn state_label(m: &Mr) -> &str {
    match m.state() {
        Some("UNDER_DEV") => tr("Draft", "开发中"),
        Some("UNDER_REVIEW") => tr("In review", "评审中"),
        Some("TO_BE_MERGED") => tr("Ready", "待合并"),
        Some("MERGED") => tr("Merged", "已合并"),
        Some("CLOSED") => tr("Closed", "已关闭"),
        Some("OPENED") => tr("Open", "进行中"),
        Some(s) => s,
        None => tr("Unknown status", "状态未知"),
    }
}

pub fn summary(m: &Mr) -> String {
    let mut details = vec![state_label(m).to_string()];
    let mut yes = 0;
    let mut no = 0;
    let mut waiting = 0;
    let mut commented = 0;
    for p in m.reviewers.iter().flatten() {
        match p.review_opinion_status.as_deref() {
            Some("PASS") => yes += 1,
            Some("NOT_PASS") => no += 1,
            _ if p.has_commented == Some(true) => commented += 1,
            _ if p.has_reviewed == Some(false) => waiting += 1,
            _ => {}
        }
    }
    for (n, label) in [
        (no, tr("rejected", "未通过")),
        (yes, tr("approved", "通过")),
        (commented, tr("commented", "已评论")),
        (waiting, tr("pending", "待评审")),
    ] {
        if n > 0 {
            details.push(format!("{label} {n}"));
        }
    }
    if m.reviewers.as_ref().is_some_and(Vec::is_empty) {
        details.push(tr("Unassigned", "未指派").into());
    } else if yes + no + waiting + commented == 0 {
        details.push(tr("No opinion", "暂无结论").into());
    }
    details.push(format!(
        "{} {}",
        tr("Comments", "评论"),
        count(m.total_comment_count)
    ));
    if let Some(n) = m.un_resolved_comment_count.filter(|n| *n > 0) {
        details.push(format!("{} {n}", tr("Unresolved", "未解决")));
    }
    details.join(" · ")
}

fn check_runs(runs: crate::model::CheckRuns, tasks: &mut Vec<Value>) {
    // The grouped and flat lists are two presentations of the same checks.
    let mut add = |run: crate::model::CheckRun, suite: &str| {
        tasks.push(json!({"name":run.name.as_deref().unwrap_or("Check Run"),
            "state":run.conclusion.or(run.status).as_deref().unwrap_or("—"),
            "tag":suite,"link":run.details_url,"details":""}));
    };
    if let Some(flat) = runs.tiled_check_runs.filter(|r| !r.is_empty()) {
        for run in flat {
            add(run, "Check Run");
        }
        return;
    }
    for suite in runs.grouped_check_runs.into_iter().flatten() {
        let group = suite.name.as_deref().unwrap_or("Check Suite");
        for run in suite.check_runs.into_iter().flatten() {
            add(run, group);
        }
    }
}

#[cfg(test)]
pub fn overview(api: &crate::api::Api, m: &Mr, pair: &Pair) -> Value {
    check_report(m, pair, || api.ci(m, pair))
}

pub(crate) fn check_report(
    m: &Mr,
    pair: &Pair,
    load: impl FnOnce() -> crate::ResultOf<Ci>,
) -> Value {
    let mut tasks = Vec::new();
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{}  ·  {}",
        tr("Current merge requirements", "当前合并条件"),
        match m.all_requirements_pass {
            Some(true) => tr("All passed", "全部通过"),
            Some(false) => tr("Not satisfied", "尚未满足"),
            None => tr("Unknown", "未提供完整结果"),
        }
    );
    let _ = writeln!(
        out,
        "{}  {}",
        tr("Conflict check", "冲突检测"),
        m.conflict_check_status.as_deref().unwrap_or("—")
    );
    if m.conflict_check_status.as_deref() == Some("HAS_CONFLICT") {
        let _ = writeln!(
            out,
            "{}",
            tr("Blocked by merge conflicts", "阻断原因 · 存在合并冲突")
        );
    }
    let _ = writeln!(
        out,
        "{}  {}",
        tr("Unresolved comments", "未解决评论"),
        count(m.un_resolved_comment_count)
    );
    if m.all_requirements_pass == Some(false) {
        let _ = writeln!(
            out,
            "{}",
            tr(
                "See Codeup for the full rules. Only explicit required checks are marked below.",
                "完整规则请在云效查看。下方仅标出云效明确要求的检查。"
            )
        );
    }
    let _ = writeln!(out, "\nCI  ·  {}", pair.right.label());
    if pair.right.related_merge_item_type != Side::MergeSource {
        out.push_str(tr(
            "Select a source patch to see CI.",
            "选择源版本后可查看 CI。",
        ));
        return json!({"summary":out,"tasks":tasks});
    }
    let mut running = false;
    match load() {
        Err(e) => return json!({"summary":out,"error":e,"tasks":tasks}),
        Ok(ci)
            if ci.item_count == Some(0)
                && ci.check_runs.as_ref().is_none_or(|r| {
                    r.tiled_check_runs.as_ref().is_none_or(Vec::is_empty)
                        && r.grouped_check_runs.as_ref().is_none_or(Vec::is_empty)
                })
                && ci.check_list.as_ref().is_none_or(Vec::is_empty)
                && ci.commit_statuses.as_ref().is_none_or(Vec::is_empty) =>
        {
            out.push_str(tr("No runs for this version", "当前版本暂无运行结果"));
        }
        Ok(ci) => {
            let _ = writeln!(out, "{}", ci.status.as_deref().unwrap_or("—"));
            if ci.latest == Some(false) {
                let _ = writeln!(
                    out,
                    "{}",
                    tr("Results for an earlier version", "非最新版本的检查结果")
                );
            }
            if let Some(runs) = ci.check_runs {
                let groups = runs.grouped_check_runs.as_ref().map_or(0, Vec::len);
                if groups > 0 {
                    let _ = writeln!(out, "{} {groups}", tr("Check suites", "检查组"));
                }
                check_runs(runs, &mut tasks);
            }
            if let Some(s) = ci.check_stat_info {
                running = s.running_count.is_some_and(|n| n > 0);
                for (name, n) in [
                    (tr("Passed", "通过"), s.success_count),
                    (tr("Failed", "失败"), s.failure_count),
                    (tr("Running", "运行中"), s.running_count),
                    (tr("Errors", "异常"), s.error_count),
                    (tr("Not started", "未运行"), s.in_progress_count),
                ] {
                    if let Some(n) = n {
                        let _ = write!(out, "{name} {n}   ");
                    }
                }
                out.push('\n');
            }
            for task in ci
                .check_list
                .into_iter()
                .flatten()
                .chain(ci.commit_statuses.into_iter().flatten())
            {
                let state = task.state.as_deref().unwrap_or("—");
                let tag = match (task.required, state) {
                    (Some(true), "FAIL" | "failed" | "error" | "ERROR") => {
                        tr("Required · failed", "必需检查未通过")
                    }
                    (Some(true), "running" | "pending" | "RUNNING" | "PENDING") => {
                        tr("Required · waiting", "等待必需检查")
                    }
                    (Some(true), _) => tr("Required", "必需"),
                    (Some(false), _) => tr("Optional", "可选"),
                    _ => tr("Requirement unknown", "未标明是否必需"),
                };
                let name = task
                    .task_name
                    .or(task.context)
                    .unwrap_or_else(|| "—".into());
                let mut details = String::new();
                if let Some(name) = task.trigger_user.and_then(|u| u.name.or(u.username)) {
                    let _ = writeln!(details, "{} {name}", tr("Triggered by", "触发人"));
                }
                if let Some(id) = task.pipeline_id {
                    let _ = writeln!(details, "  {} #{id}", tr("Pipeline", "流水线"));
                }
                if let Some(time) = task.consume_time {
                    let _ = writeln!(details, "  {} {time}", tr("Duration", "耗时"));
                }
                for (key, n) in [
                    (tr("Blocker", "阻塞"), task.blocker_count),
                    (tr("Critical", "严重"), task.critical_count),
                    (tr("Major", "主要"), task.major_count),
                ] {
                    if let Some(n) = n {
                        let _ = writeln!(details, "  {key} {n}");
                    }
                }
                for g in task.gate_list.into_iter().flatten() {
                    let _ = writeln!(
                        details,
                        "  {} {} {} {}",
                        tr("Threshold", "阈值"),
                        g.gate_type,
                        g.math_symbols,
                        g.rule_count
                    );
                }
                for line in [task.description, task.target_url.clone()]
                    .into_iter()
                    .flatten()
                {
                    let _ = writeln!(details, "  {line}");
                }
                let tag = if task.invalid == Some(true) {
                    tr("Invalidated", "已失效")
                } else {
                    tag
                };
                tasks.push(
                    json!({"name":name,"state":state,"tag":tag,"invalid":task.invalid,
                    "link":task.build_url.or(task.target_url),"details":details.trim()}),
                );
            }
        }
    }
    json!({"summary":out.trim(),"tasks":tasks,"running":running})
}
pub fn comments(items: &[Comment]) -> String {
    fn append(out: &mut String, items: &[Comment], depth: usize) {
        for item in items {
            let prefix = "  ".repeat(depth);
            let state = match item.resolved {
                Some(true) => tr("Resolved", "已解决"),
                Some(false) => tr("Open", "未解决"),
                None => "",
            };
            let _ = writeln!(
                out,
                "{prefix}{}  {state}  {}{}\n{prefix}{}\n",
                item.author.name,
                item.path.as_deref().unwrap_or_default(),
                item.line_number
                    .map(|n| format!(":{n}"))
                    .unwrap_or_default(),
                item.plain_text()
            );
            if let Some(children) = &item.child_comments_list {
                append(out, children, depth + 1)
            }
        }
    }
    if items.is_empty() {
        return tr("No comments", "暂无评论").into();
    }
    let mut text = String::new();
    append(&mut text, items, 0);
    text
}
