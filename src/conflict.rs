//! Creation only previews a merge. The explicit detail action can start one locally.
mod resolve;
use crate::{
    ResultOf,
    api::{Api, is_full_sha},
    git::{ensure_commits, git_in, matching_remote},
    tr,
};
use openidea_plugin::Project;
pub(crate) use resolve::resolve;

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
    ensure_commits(project, root, remote, tips)?;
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
