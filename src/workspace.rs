//! Resolve local checkouts from the host's trusted Git mappings. WebViews
//! carry opaque checkout ids, never arbitrary paths or repository URLs.
use crate::{
    ResultOf,
    api::{Project, remote_path},
    tr,
};
use openidea_plugin::{Invocation, RepositoryInfo};
use sha2::{Digest, Sha256};
use std::path::Path;

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Checkout {
    pub id: String,
    pub root: String,
    pub path: String,
}

pub(crate) fn remote(remotes: &[(String, String)]) -> Option<&str> {
    remotes
        .iter()
        .filter_map(|(name, url)| Some((name != "origin", remote_path(url)?)))
        .min_by_key(|(other, _)| *other)
        .map(|(_, path)| path)
}

impl Checkout {
    pub fn from(info: RepositoryInfo) -> Option<Self> {
        let path = remote(&info.remotes)?.to_owned();
        let id = format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&(&info.root, &path)).unwrap())
        );
        Some(Self {
            id,
            root: info.root,
            path,
        })
    }

    pub fn label(&self) -> &str {
        self.path
            .split_once('/')
            .map_or(&self.path[..], |(_, path)| path)
    }

    pub fn directory(&self) -> &str {
        Path::new(&self.root)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(self.label())
    }

    pub fn caption(&self) -> String {
        let label = self.label();
        let dir = self.directory();
        if label.rsplit('/').next() == Some(dir) {
            label.to_owned()
        } else {
            format!("{dir} · {label}")
        }
    }

    pub fn info(&self, project: &openidea_plugin::Project) -> ResultOf<RepositoryInfo> {
        let base = project.root().map_err(|e| e.to_string())?;
        let path = if Path::new(&base).starts_with(&self.root) {
            "."
        } else {
            &self.root
        };
        project
            .vcs_repository_at(path)
            .map_err(|e| e.to_string())?
            .filter(|info| info.root == self.root && remote(&info.remotes) == Some(&self.path))
            .ok_or_else(stale)
    }
}

pub(crate) fn stale() -> String {
    tr(
        "Repository mapping changed. Refresh the list.",
        "仓库映射已变化，请刷新列表。",
    )
    .into()
}

#[derive(Default)]
pub(crate) struct Workspace {
    pub entries: Vec<Checkout>,
    pub selected: Option<String>,
}

impl Workspace {
    pub fn current(&self) -> Option<&Checkout> {
        self.entries
            .iter()
            .find(|r| Some(&r.id) == self.selected.as_ref())
    }

    pub fn discover(ctx: &Invocation) -> ResultOf<Self> {
        let mut workspace = Self::default();
        if cfg!(feature = "preview") {
            return Ok(workspace);
        }
        let Some(project) = ctx.project() else {
            return Ok(workspace);
        };
        let base = project.root().map_err(|e| e.to_string())?;
        let roots = project.vcs_roots().map_err(|e| e.to_string())?;
        // Keep the single-repository path, including projects opened below the root.
        if roots.iter().all(|root| Path::new(&base).starts_with(root)) {
            return Ok(workspace);
        }
        for root in roots {
            let path = if Path::new(&base).starts_with(&root) {
                "."
            } else {
                &root
            };
            if let Some(info) = project.vcs_repository_at(path).map_err(|e| e.to_string())?
                && info.root == root
                && let Some(entry) = Checkout::from(info)
            {
                workspace.entries.push(entry);
            }
        }
        if let [entry] = workspace.entries.as_slice()
            && Path::new(&base).starts_with(&entry.root)
        {
            return Ok(Self::default());
        }
        workspace.entries.sort_by(|a, b| a.root.cmp(&b.root));
        workspace.selected = workspace.entries.first().map(|r| r.id.clone());
        if workspace.entries.len() > 1
            && let Some(editor) = ctx.editor()
            && let Some(id) = workspace.for_file(ctx, &editor.path())
        {
            workspace.selected = Some(id);
        }
        Ok(workspace)
    }

    pub fn for_file(&self, ctx: &Invocation, path: &str) -> Option<String> {
        let info = ctx.project()?.vcs_repository_at(path).ok()??;
        self.entries
            .iter()
            .find(|r| r.root == info.root && remote(&info.remotes) == Some(&r.path))
            .map(|r| r.id.clone())
    }

    pub fn select(&mut self, id: &str) -> ResultOf<()> {
        if !self.entries.iter().any(|r| r.id == id) {
            return Err(stale());
        }
        self.selected = Some(id.into());
        Ok(())
    }

    pub fn project(&self, ctx: &Invocation) -> ResultOf<Option<Project>> {
        #[cfg(feature = "preview")]
        if !cfg!(test) {
            return Ok(Some(Project::Sample));
        }
        let checkout = self.current().cloned();
        let repo = if let Some(entry) = &checkout {
            entry.path.clone()
        } else {
            let Some(project) = ctx.project() else {
                return Ok(None);
            };
            let remotes = project.vcs_remotes().map_err(|e| e.to_string())?;
            let Some(path) = remote(&remotes) else {
                return Ok(None);
            };
            path.to_owned()
        };
        Ok(Some(Project::Connected { repo, checkout }))
    }
}

pub(crate) fn branch(api: &crate::api::Api) -> ResultOf<(String, String, Option<String>)> {
    let project = openidea_plugin::host::invoking_project().ok_or_else(crate::workspace::stale)?;
    let info = match &api.checkout {
        Some(entry) => entry.info(&project)?,
        None => project
            .vcs_repository_at(".")
            .map_err(|e| e.to_string())?
            .ok_or_else(crate::workspace::stale)?,
    };
    let path = crate::workspace::remote(&info.remotes).ok_or_else(crate::workspace::stale)?;
    let name = info
        .branch
        .filter(|n| !n.is_empty())
        .ok_or_else(|| tr("Check out a branch first.", "请先切换到一个 Git 分支。").to_owned())?;
    Ok((path.to_owned(), name, info.commit))
}
