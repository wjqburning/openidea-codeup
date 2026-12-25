//! Review a selected Codeup source patch without switching the invoking checkout.
use super::{ensure_commits, git_in, matching_remote};
use crate::{
    ResultOf,
    actions::stale,
    api::{Api, is_full_sha},
    model::{Mr, Patch, Side},
    tr,
};
use openidea_plugin::{Project, host};
use std::path::Path;

pub(crate) fn eligible(api: &Api, mr: &Mr, patch: &Patch) -> bool {
    !api.demo()
        && api.repo == mr.target_project_id
        && mr.source_project_id == mr.target_project_id
        && patch.related_merge_item_type == Side::MergeSource
        && !patch.patch_set_biz_id.is_empty()
        && is_full_sha(&patch.commit_id)
}

fn unavailable() -> String {
    tr(
        "Cannot verify the local Git worktrees.",
        "无法核实本地 Git 工作树，请检查项目和 Git 版本。",
    )
    .into()
}

fn occupied(path: &str) -> String {
    format!(
        "{}\n{path}",
        tr(
            "The review worktree has changed or is unavailable. Check its branch, files and Git status. Nothing was reset.",
            "评审工作树有变化或不可用，请检查分支、文件及 Git 状态。未重置任何内容。"
        )
    )
}

fn list(project: &Project, root: &str) -> ResultOf<String> {
    let out = git_in(
        project,
        Some(root),
        &["worktree", "list", "--porcelain", "-z"],
        None,
    )?;
    if out.status != Some(0) || !out.stdout.ends_with("\0\0") {
        return Err(unavailable());
    }
    Ok(out.stdout)
}

fn destination(list: &str, mr: &Mr, sha: &str) -> ResultOf<String> {
    // Use the primary checkout even when invoked from a linked worktree.
    // Never use branch names, MR titles or paths supplied by the WebView.
    let primary = list
        .split('\0')
        .next()
        .and_then(|s| s.strip_prefix("worktree "))
        .ok_or_else(unavailable)?;
    if primary.chars().any(char::is_control) || primary.contains('\u{fffd}') {
        return Err(unavailable());
    }
    let path = Path::new(primary);
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(unavailable)?;
    let folder = format!(
        "{name}-codeup-{}-mr-{}-{}",
        mr.target_project_id,
        mr.local_id,
        &sha[..12]
    );
    path.with_file_name(folder)
        .into_os_string()
        .into_string()
        .map_err(|_| unavailable())
}

fn registered(list: &str, path: &str, sha: &str) -> ResultOf<bool> {
    for entry in list.split("\0\0") {
        let mut fields = entry.split('\0');
        if fields.next().and_then(|s| s.strip_prefix("worktree ")) != Some(path) {
            continue;
        }
        if fields.next().and_then(|s| s.strip_prefix("HEAD ")) != Some(sha)
            || fields.next() != Some("detached")
            || fields.next().is_some()
        {
            return Err(occupied(path));
        }
        return Ok(true);
    }
    Ok(false)
}

fn verify(project: &Project, root: &str, path: &str, sha: &str) -> ResultOf<()> {
    if !registered(&list(project, root)?, path, sha)? {
        return Err(occupied(path));
    }
    let out = git_in(
        project,
        Some(path),
        &[
            "--no-optional-locks",
            "status",
            "--porcelain=v2",
            "--branch",
            "--untracked-files=normal",
            "--ignore-submodules=none",
        ],
        None,
    )?;
    if out.status != Some(0)
        || out.stdout.lines().ne([
            format!("# branch.oid {sha}").as_str(),
            "# branch.head (detached)",
        ])
    {
        return Err(occupied(path));
    }
    Ok(())
}

fn location(api: &Api, mr: &Mr, patch: &Patch) -> ResultOf<(Project, String, String, bool)> {
    if !eligible(api, mr, patch) {
        return Err(stale());
    }
    let project = host::invoking_project().ok_or_else(unavailable)?;
    let repo = match &api.checkout {
        Some(entry) => entry.info(&project)?,
        None => project
            .vcs_repository_at(".")
            .map_err(|e| e.to_string())?
            .ok_or_else(unavailable)?,
    };
    let root = &repo.root;
    let sha = &patch.commit_id;
    let listing = list(&project, root)?;
    let path = destination(&listing, mr, sha)?;
    let reuse = registered(&listing, &path, sha)?;
    Ok((project, repo.root, path, reuse))
}

pub(crate) fn exists(api: &Api, mr: &Mr, patch: &Patch) -> ResultOf<bool> {
    location(api, mr, patch).map(|(_, _, _, reuse)| reuse)
}

pub(crate) fn open(api: &Api, mr: &Mr, patch: &Patch) -> ResultOf<()> {
    let (project, root, path, reuse) = location(api, mr, patch)?;
    let root = root.as_str();
    let sha = &patch.commit_id;
    let message = if reuse {
        tr(
            "Reopen the clean, detached worktree in a new window.",
            "在新窗口重新打开已存在且干净的分离 HEAD 工作树。",
        )
    } else {
        tr(
            "Fetch the commit if missing, create a detached worktree and open it in a new window. Your current branch and files stay unchanged.",
            "如缺少提交将先补取，再创建分离 HEAD 工作树并在新窗口打开。当前分支和文件保持不变。",
        )
    };
    let prompt = format!(
        "!{} · {}\n{sha}\n\n{path}\n\n{message}",
        mr.local_id,
        patch.label()
    );
    if !host::confirm(
        if reuse {
            tr("Open existing worktree", "打开已有工作树")
        } else {
            tr("Review in separate worktree", "在独立工作树中评审")
        },
        &prompt,
    )
    .map_err(|e| e.to_string())?
    {
        return Ok(());
    }

    // Confirm that the selected patch still belongs to this MR. The moving
    // branch tip is not a substitute for the revision the user selected.
    if !api.patches(mr)?.iter().any(|p| {
        p.patch_set_biz_id == patch.patch_set_biz_id
            && p.commit_id == *sha
            && p.related_merge_item_type == Side::MergeSource
    }) {
        return Err(stale());
    }
    let remote = matching_remote(&project, api)?;
    if !reuse {
        ensure_commits(&project, Some(root), || Ok(remote), &[sha])?;
        let add = git_in(
            &project,
            Some(root),
            &["worktree", "add", "--detach", "--", &path, sha],
            None,
        )?;
        if add.status != Some(0) {
            return Err(format!(
                "{}\n{path}",
                tr(
                    "Git could not create the review worktree. Check directory access, existing files and git worktree list.",
                    "Git 无法创建评审工作树，请检查目录权限、已有文件和 git worktree list。"
                )
            ));
        }
    }
    verify(&project, root, &path, sha)?;
    host::open_project(&path, true).map_err(|e| {
        format!(
            "{}\n{path}\n{e}",
            tr(
                "The review worktree is ready. Open it with File > Open.",
                "评审工作树已就绪，请通过「文件 > 打开」打开。"
            )
        )
    })
}
