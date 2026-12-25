//! A native merge editor reads the worktree's unmerged index entries.
use crate::git::{git, matching_remote};
use crate::{
    ResultOf,
    actions::{same_pair, stale},
    api::{Api, is_full_sha},
    model::{Mr, Pair},
    tr,
};
use openidea_plugin::{Error, Project, RepositoryStatus, host};

fn native(action: &str) -> ResultOf<()> {
    host::execute_command(action, None)
        .inspect_err(crate::permission_hint)
        .map(|_| ())
        .map_err(|e| match e {
            Error::Denied(_) => tr(
                "Allow ide.commands for Codeup in plugin settings.",
                "请在插件设置中为 Codeup 允许 ide.commands。",
            )
            .into(),
            _ => e.to_string(),
        })
}

fn status(project: &Project) -> ResultOf<RepositoryStatus> {
    let state = project
        .vcs_status()
        .map_err(|e| e.to_string())?
        .ok_or_else(stale)?;
    // The native action runs in the invoking window, without a repository argument.
    if project.vcs_roots().map_err(|e| e.to_string())? != [state.root.as_str()]
        || git(project, &["rev-parse", "--show-toplevel"], None)?
            .stdout
            .trim_end()
            != state.root
    {
        return Err(tr(
            "Open this repository on its own to resolve conflicts.",
            "请单独打开对应的 Git 仓库后解决冲突。",
        )
        .into());
    }
    Ok(state)
}

fn clean(project: &Project, state: &RepositoryStatus) -> ResultOf<()> {
    if state.operation.is_some() || state.branch.is_none() || state.commit.is_none() {
        return Err(tr(
            "Finish the current Git operation and check out a branch first.",
            "请先完成当前 Git 操作，并确保已检出本地分支。",
        )
        .into());
    }
    let editors = host::open_editors()
        .inspect_err(crate::permission_hint)
        .map_err(|e| match e {
            Error::Denied(_) => tr(
                "Allow editor.read to check for unsaved changes.",
                "请为 Codeup 允许 editor.read，以检查未保存的修改。",
            )
            .into(),
            _ => e.to_string(),
        })?;
    let files = git(
        project,
        &[
            "--no-optional-locks",
            "status",
            "--porcelain",
            "--untracked-files=normal",
            "--ignore-submodules=none",
        ],
        None,
    )?;
    if editors.iter().any(|e| e.dirty)
        || state.changed_files != 0
        || files.status != Some(0)
        || !files.stdout.is_empty()
    {
        return Err(tr("Save all editors and commit or stash all changes, including untracked files, before continuing.", "请先保存编辑器内容，并提交或暂存到储藏区（含未跟踪文件），确保工作区干净。").into());
    }
    Ok(())
}

fn on_source(state: &RepositoryStatus, mr: &Mr, pair: &Pair) -> bool {
    state.branch.as_ref() == Some(&mr.source_branch)
        && state.commit.as_ref() == Some(&pair.right.commit_id)
}

fn open_existing(
    project: &Project,
    state: &RepositoryStatus,
    mr: &Mr,
    pair: &Pair,
    target: &str,
) -> ResultOf<bool> {
    if state.operation.as_deref() != Some("merge") || !on_source(state, mr, pair) {
        return Err(stale());
    }
    let head = git(project, &["rev-parse", "--verify", "MERGE_HEAD"], None)?;
    if head.status != Some(0) || head.stdout.trim_end() != target {
        return Err(tr(
            "Another merge is already in progress.",
            "当前正在进行其他合并，请先处理。",
        )
        .into());
    }
    let files = git(project, &["ls-files", "--unmerged", "--", ":/"], None)?;
    if files.status != Some(0) || files.stdout.is_empty() {
        return Err(tr("No unresolved entries found. Check Git status before committing or aborting the merge.", "未找到未解决的冲突，请检查 Git 状态后提交或中止合并。").into());
    }
    native("vcs.resolveConflicts")?;
    Ok(true)
}

// The MR's latest target patch can predate the branch tip. Keep the reviewed
// source fixed, but merge the target advertised by the matching remote.
fn target_tip(project: &Project, remote: &str, mr: &Mr, pair: &Pair) -> ResultOf<String> {
    let source = format!("refs/heads/{}", mr.source_branch);
    let target = format!("refs/heads/{}", mr.target_branch);
    let refs = git(
        project,
        &["ls-remote", "--refs", "--", remote, &source, &target],
        None,
    )?;
    if refs.status != Some(0) {
        return Err(tr(
            "Cannot verify remote branches. Check Git authentication.",
            "无法核对远端分支，请检查 Git 凭据。",
        )
        .into());
    }
    let tip = |name: &str| {
        refs.stdout
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .find(|(sha, path)| *path == name && is_full_sha(sha))
            .map(|(sha, _)| sha)
    };
    if tip(&source) != Some(pair.right.commit_id.as_str()) {
        return Err(stale());
    }
    tip(&target).map(str::to_owned).ok_or_else(stale)
}

fn switch_source(project: &Project, mr: &Mr, pair: &Pair) -> ResultOf<()> {
    let name = mr.source_branch.as_str();
    let sha = pair.right.commit_id.as_str();
    let branch = git(
        project,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("refs/heads/{name}"),
        ],
        None,
    )?;
    let mut args = vec![
        "switch",
        "--no-guess",
        "--no-overwrite-ignore",
        "--no-recurse-submodules",
    ];
    match branch.status {
        Some(0) if branch.stdout.trim_end() == sha => args.push(name),
        Some(0) => {
            return Err(tr(
                "Local source branch differs from the MR. Synchronize it first.",
                "本地源分支与合并请求的提交不一致，请先同步。",
            )
            .into());
        }
        Some(1) => args.extend(["-c", name, sha]),
        _ => return Err(tr("Cannot check the local branch.", "无法检查本地源分支。").into()),
    }
    if git(project, &args, None)?.status != Some(0) {
        return Err(tr(
            "Cannot switch branches. Check Git status and other worktrees.",
            "切换源分支失败，请检查 Git 状态和其他工作树占用情况。",
        )
        .into());
    }
    Ok(())
}

pub(crate) fn resolve(api: &Api, mr: &Mr, pair: &Pair) -> ResultOf<bool> {
    if !mr.active()
        || mr.conflict_check_status.as_deref() != Some("HAS_CONFLICT")
        || api.repo != mr.target_project_id
        || mr.source_project_id != mr.target_project_id
        || !is_full_sha(&pair.right.commit_id)
        || !is_full_sha(&pair.left.commit_id)
        || mr.source_branch == mr.target_branch
    {
        return Err(stale());
    }
    let project = host::invoking_project().ok_or_else(|| {
        tr(
            "Open the local Git repository first.",
            "请先打开对应的本地 Git 仓库。",
        )
        .to_owned()
    })?;
    if api.checkout.is_some() {
        return Err(tr(
            "Open this repository on its own to resolve conflicts.",
            "请单独打开对应的 Git 仓库后解决冲突。",
        )
        .into());
    }
    for name in [&mr.source_branch, &mr.target_branch] {
        if name.starts_with('-') || name.chars().any(char::is_control) {
            return Err(stale());
        }
        let valid = git(&project, &["check-ref-format", "--branch", name], None)?;
        if valid.status != Some(0) || valid.stdout.trim_end() != name {
            return Err(stale());
        }
    }
    let remote = matching_remote(&project, api)?;
    native("vcs.refresh")?;
    let before = status(&project)?;
    if before.operation.as_deref() == Some("merge") {
        let target = target_tip(&project, &remote, mr, pair)?;
        return open_existing(&project, &before, mr, pair, &target);
    }
    clean(&project, &before)?;
    let target = target_tip(&project, &remote, mr, pair)?;
    let prompt = format!(
        "{} · !{}\n{} {}\n\n{}  {}\n↓\n{}  {}\n\n{}",
        before.root,
        mr.local_id,
        tr("Current branch:", "当前分支："),
        before.branch.as_deref().unwrap_or_default(),
        mr.target_branch,
        &target[..10],
        mr.source_branch,
        &pair.right.commit_id[..10],
        tr(
            "Switch to the source branch (create it if missing), then merge the remote target into it. No automatic commit or push.",
            "将切换到源分支（不存在时新建），再将远端目标分支合入源分支。不会自动提交或推送。"
        )
    );
    if !host::confirm(
        tr("Resolve locally in OpenIDEA", "在 OpenIDEA 本地解决冲突"),
        &prompt,
    )
    .map_err(|e| e.to_string())?
    {
        return Ok(false);
    }

    let live = api.detail(mr)?;
    if !live.active()
        || live.source_project_id != mr.source_project_id
        || live.source_branch != mr.source_branch
        || live.target_branch != mr.target_branch
        || live.conflict_check_status != mr.conflict_check_status
        || !same_pair(pair, &Pair::latest(&api.patches(&live)?)?)
    {
        return Err(stale());
    }
    if target_tip(&project, &remote, mr, pair)? != target {
        return Err(stale());
    }
    if !super::compare(
        &project,
        None,
        || Ok(remote),
        &pair.right.commit_id,
        &target,
    )? {
        return Err(tr(
            "Git found no conflicts. Refresh the request.",
            "本地 Git 未检测到冲突，请刷新合并请求。",
        )
        .into());
    }
    let ready = status(&project)?;
    if ready.branch != before.branch || ready.commit != before.commit || ready.root != before.root {
        return Err(stale());
    }
    clean(&project, &ready)?;
    if !on_source(&ready, mr, pair) {
        switch_source(&project, mr, pair)?;
        native("vcs.refresh")?;
        let switched = status(&project)?;
        if !on_source(&switched, mr, pair) {
            return Err(stale());
        }
        clean(&project, &switched)?;
    }
    let result = git(
        &project,
        &[
            "merge",
            "--no-commit",
            "--no-ff",
            "--no-edit",
            "--no-autostash",
            "--no-overwrite-ignore",
            &target,
        ],
        None,
    )?;
    native("vcs.refresh")?;
    if result.status != Some(1) {
        return Err(tr("Git did not stop on conflicts. Inspect the source branch and Git status before continuing.", "Git 未停在冲突状态，请检查源分支和 Git 状态后再继续。").into());
    }
    open_existing(&project, &status(&project)?, mr, pair, &target)
}
