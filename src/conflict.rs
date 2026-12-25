//! Creation only previews a merge. The explicit detail action can start one locally.
mod resolve;
use crate::{
    ResultOf,
    api::{Api, is_full_sha, remote_path},
    tr,
};
use openidea_plugin::{
    Error, ProcessOutput, Project,
    host::{self, Command},
};
pub(crate) use resolve::resolve;

fn git(project: &Project, args: &[&str], input: Option<&str>) -> ResultOf<ProcessOutput> {
    git_in(project, None, args, input)
}

fn git_in(
    project: &Project,
    root: Option<&str>,
    args: &[&str],
    input: Option<&str>,
) -> ResultOf<ProcessOutput> {
    let mut cmd = Command::new("git").args(["--no-lazy-fetch", "--no-replace-objects"]);
    if let Some(root) = root {
        cmd = cmd.args(["-C", root]);
    }
    if matches!(args[0], "switch" | "merge") {
        cmd = cmd.args(["-c", "rerere.enabled=false"]);
    } else {
        cmd = cmd.args(["-c", "core.hooksPath=/dev/null"]);
    }
    cmd = cmd.args(args);
    if matches!(args[0], "fetch" | "ls-remote") {
        cmd = cmd.env("GIT_TERMINAL_PROMPT", "0");
    }
    host::run_command(&cmd, Some(project), input)
        .inspect_err(crate::permission_hint)
        .map_err(|error| match error {
            Error::Denied(_) => tr(
                "Allow process:git for Codeup in plugin settings in a trusted project.",
                "请在受信任项目的插件设置中为 Codeup 允许 process:git。",
            )
            .into(),
            _ => error.to_string(),
        })
}

fn missing<'a>(project: &Project, root: Option<&str>, tips: &[&'a str]) -> ResultOf<Vec<&'a str>> {
    let input = format!("{}\n", tips.join("\n"));
    let output = git_in(project, root, &["cat-file", "--batch-check"], Some(&input))?;
    let mut lines = output.stdout.lines();
    let mut missing = Vec::new();
    if output.status == Some(0) {
        for &sha in tips {
            let fields: Vec<_> = lines
                .next()
                .unwrap_or_default()
                .split_whitespace()
                .collect();
            match fields.as_slice() {
                [id, "commit", _] if *id == sha => (),
                [id, "missing"] if *id == sha => missing.push(sha),
                _ => return Err(tr("Invalid Git commit.", "本地 Git 无法确认分支提交。").into()),
            }
        }
        return Ok(missing);
    }
    Err(tr(
        "Cannot read commits in this Git project.",
        "无法读取当前项目的 Git 提交。",
    )
    .into())
}

fn matching_remote(project: &Project, api: &Api) -> ResultOf<String> {
    let mut remotes = match &api.checkout {
        Some(entry) => entry.info(project)?.remotes,
        None => project.vcs_remotes().map_err(|e| e.to_string())?,
    };
    remotes.retain(|(_, url)| remote_path(url).is_some());
    let mismatch = || {
        tr(
            "No matching Codeup remote in this project.",
            "当前项目没有匹配的 Codeup 远端。",
        )
        .to_owned()
    };
    if remotes.is_empty() {
        return Err(mismatch());
    }
    let path = api.repository_path()?;
    let (name, _) = remotes
        .iter()
        .filter(|(_, url)| remote_path(url) == Some(&path))
        .min_by_key(|(name, _)| name != "origin")
        .ok_or_else(mismatch)?;
    // The IDE's VCS root may differ from the process working directory.
    let url = git_in(
        project,
        api.checkout.as_ref().map(|r| r.root.as_str()),
        &["remote", "get-url", "--", name],
        None,
    )?;
    if url.status != Some(0) || remote_path(url.stdout.trim_end()) != Some(&path) {
        return Err(mismatch());
    }

    Ok(name.clone())
}

fn fetch(project: &Project, root: Option<&str>, name: &str, missing: &[&str]) -> ResultOf<()> {
    // Explicit object IDs and an empty refmap prevent configured tracking updates.
    let mut args = vec![
        "fetch",
        "--no-tags",
        "--no-recurse-submodules",
        "--no-write-fetch-head",
        "--refmap=",
        "--no-prune",
        "--no-auto-maintenance",
        "--no-write-commit-graph",
        "--",
        name,
    ];
    args.extend_from_slice(missing);
    let result = git_in(project, root, &args, None)?;
    if result.status != Some(0) {
        // Transport diagnostics may include credentials.
        return Err(tr(
            "Git fetch failed. Check authentication and branch tips.",
            "Git fetch 失败，请检查 Git 凭据和分支是否已更新。",
        )
        .into());
    }
    Ok(())
}

pub(crate) fn check(project: &Project, api: &Api, target: &str, source: &str) -> ResultOf<bool> {
    let info = api.checkout.as_ref().map(|r| r.info(project)).transpose()?;
    compare(
        project,
        info.as_ref().map(|r| r.root.as_str()),
        || matching_remote(project, api),
        target,
        source,
    )
}

fn compare(
    project: &Project,
    root: Option<&str>,
    remote: impl FnOnce() -> ResultOf<String>,
    target: &str,
    source: &str,
) -> ResultOf<bool> {
    let pair = [target, source];
    let tips = if target == source {
        &pair[..1]
    } else {
        &pair[..]
    };
    let absent = missing(project, root, tips)?;
    if !absent.is_empty() {
        fetch(project, root, &remote()?, &absent)?;
        if !missing(project, root, tips)?.is_empty() {
            return Err(tr(
                "Commits still missing after fetch.",
                "补取后仍缺少提交，请刷新分支。",
            )
            .into());
        }
    }
    // Apple Git 2.54 can crash with --quiet on a conflicted merge. Require
    // the result tree ID as well as the exit code before reporting a verdict.
    let result = git_in(
        project,
        root,
        &[
            "merge-tree",
            "--write-tree",
            "--name-only",
            "--no-messages",
            target,
            source,
        ],
        None,
    )?;
    let has_tree = result.stdout.lines().next().is_some_and(is_full_sha);
    match result.status {
        Some(0) if has_tree => Ok(false),
        Some(1) if has_tree => Ok(true),
        Some(129) => Err(tr(
            "Update Git to support merge-tree --write-tree.",
            "请升级 Git 以支持 merge-tree --write-tree。",
        )
        .into()),
        _ => Err(tr(
            "Git merge-tree could not compare these commits.",
            "Git merge-tree 无法比较这两个提交。",
        )
        .into()),
    }
}
