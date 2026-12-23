//! Discover repository templates on the default branch and pin the selected blob.
use super::{Api, Blob, MAX_DESCRIPTION_CHARS, Repo, enc};
use crate::{ResultOf, reads::Read, tr};
use serde::Deserialize;

#[derive(Deserialize)]
struct TemplateEntry {
    id: String,
    name: String,
    path: String,
    #[serde(rename = "type")]
    kind: String,
    mode: String,
    #[serde(default, rename = "isLFS")]
    is_lfs: bool,
}

pub(crate) struct TemplateCatalog {
    pub reference: String,
    pub files: Vec<TemplateFile>,
}

#[derive(serde::Serialize, Clone)]
pub(crate) struct TemplateFile {
    pub path: String,
    #[serde(skip)]
    blob_id: String,
}

impl Api {
    pub async fn templates(&self, io: &Read) -> ResultOf<TemplateCatalog> {
        let repo = self.repo;
        let _task = io.task(tr("Load merge request templates", "加载合并请求模板"))?;
        let info: Repo = self.read_get(io, &format!("repositories/{repo}")).await?;
        let reference = info
            .default_branch
            .filter(|name| !name.is_empty())
            .ok_or_else(|| {
                tr(
                    "The repository has no default branch.",
                    "代码库没有默认分支。",
                )
                .to_owned()
            })?;
        let mut files = Vec::new();
        for root in self.template_entries(io, &reference, "").await? {
            if root.kind != "tree" {
                continue;
            }
            let gitlab = match root.name.to_ascii_lowercase().as_str() {
                ".gitlab" => true,
                ".aliyun" | ".github" | ".gitee" => false,
                _ => continue,
            };
            let folder = if gitlab {
                "merge_request_templates"
            } else {
                "pull_request_template"
            };
            for child in self.template_entries(io, &reference, &root.path).await? {
                if child.kind == "tree" && child.name.eq_ignore_ascii_case(folder) {
                    files.extend(
                        self.template_entries(io, &reference, &child.path)
                            .await?
                            .into_iter()
                            .filter(|file| {
                                if gitlab {
                                    file.name.eq_ignore_ascii_case("default.md")
                                } else {
                                    file.name.to_ascii_lowercase().ends_with(".md")
                                }
                            }),
                    );
                } else if !gitlab && child.name.eq_ignore_ascii_case("pull_request_template.md") {
                    files.push(child);
                }
            }
        }
        let mut files: Vec<_> = files
            .into_iter()
            .filter(|entry| {
                entry.kind == "blob"
                    && matches!(entry.mode.as_str(), "100644" | "100755")
                    && !entry.is_lfs
                    && !entry.id.is_empty()
            })
            .map(|entry| TemplateFile {
                path: entry.path,
                blob_id: entry.id,
            })
            .collect();
        files.sort_by(|a, b| a.path.cmp(&b.path));
        files.dedup_by(|a, b| a.path == b.path);
        Ok(TemplateCatalog { reference, files })
    }

    async fn template_entries(
        &self,
        io: &Read,
        reference: &str,
        directory: &str,
    ) -> ResultOf<Vec<TemplateEntry>> {
        let repo = self.repo;
        let entries: Vec<TemplateEntry> = self
            .read_get(
                io,
                &format!(
                    "repositories/{repo}/files/tree?type=DIRECT&ref={}&path={}",
                    enc(reference),
                    enc(directory)
                ),
            )
            .await?;
        Ok(entries
            .into_iter()
            .filter(|file| {
                !file.name.is_empty()
                    && !matches!(file.name.as_str(), "." | "..")
                    && !file.name.contains(['/', '\\', '\0'])
                    && file
                        .path
                        .rsplit_once('/')
                        .unwrap_or(("", file.path.as_str()))
                        == (directory, file.name.as_str())
            })
            .collect())
    }

    pub async fn template_text(
        &self,
        io: &Read,
        reference: &str,
        file: &TemplateFile,
    ) -> ResultOf<String> {
        let repo = self.repo;
        let blob: Blob = self
            .read_get(
                io,
                &format!(
                    "repositories/{repo}/files/{}?ref={}",
                    enc(&file.path),
                    enc(reference)
                ),
            )
            .await?;
        if blob.blob_id != file.blob_id {
            return Err(tr(
                "The template changed. Reopen the template menu to reload it.",
                "模板已更新，请重新打开模板菜单以加载最新版本。",
            )
            .into());
        }
        let text = Self::decode(blob)?;
        if text.chars().count() > MAX_DESCRIPTION_CHARS {
            return Err(tr(
                "The template exceeds the description limit.",
                "模板超过描述的字数限制。",
            )
            .into());
        }
        Ok(text)
    }
}
