//! Use real Git in a disposable checkout. Both network boundaries stay local.
use super::*;
use crate::conflict::resolve;
use openidea_plugin::{ProcessOutput, RepositoryInfo, RepositoryStatus};
use serde_json::json;
use std::{
    cell::Cell,
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
    rc::Rc,
};

struct Checkout(PathBuf);

impl Drop for Checkout {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

impl Checkout {
    fn run(&self, args: &[&str], input: Option<&str>) -> ProcessOutput {
        let mut git = Command::new("git");
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("GIT_") {
                git.env_remove(key);
            }
        }
        let mut child = git
            .current_dir(&self.0)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_ALLOW_PROTOCOL", "file")
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
            ])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        if let Some(input) = input {
            child
                .stdin
                .take()
                .unwrap()
                .write_all(input.as_bytes())
                .unwrap();
        }
        let out = child.wait_with_output().unwrap();
        ProcessOutput {
            status: out.status.code(),
            stdout: String::from_utf8(out.stdout).unwrap(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        }
    }
    fn git(&self, args: &[&str]) -> String {
        let out = self.run(args, None);
        assert_eq!(out.status, Some(0), "{args:?}: {}", out.stderr);
        out.stdout.trim_end().to_owned()
    }
    fn commit(&self, content: &str) -> String {
        fs::write(self.0.join("file.txt"), content).unwrap();
        self.git(&["add", "file.txt"]);
        self.git(&["commit", "-m", content]);
        self.git(&["rev-parse", "HEAD"])
    }
}

#[test]
fn resolve_only_the_confirmed_pair_in_a_clean_checkout() {
    let path = std::env::temp_dir().join(format!(
        "codeup-resolve-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&path).unwrap();
    let repo = Rc::new(Checkout(path.canonicalize().unwrap()));
    repo.git(&["init", "-b", "main"]);
    let base = repo.commit("base");
    repo.git(&["switch", "-c", "feature/checkout"]);
    let source = repo.commit("source");
    repo.git(&["switch", "main"]);
    let target = repo.commit("target");
    let url = "https://codeup.aliyun.com/sample/team/demo.git";
    repo.git(&["remote", "add", "origin", url]);

    let (host, api) = wire();
    let host = Rc::new(host.with_capabilities(&[
        "project.read",
        "editor.read",
        "vcs.read",
        "process:git",
        "ide.commands",
        "secrets",
        "net:openapi-rdc.aliyuncs.com",
    ]));
    let root = repo.0.to_str().unwrap().to_string();
    host.set_project_root(Some(&root));
    host.set_vcs_repositories(vec![RepositoryInfo {
        root: root.clone(),
        ..Default::default()
    }]);
    host.set_vcs_remotes(&[("origin", url)]);
    let host_ref = Rc::downgrade(&host);
    let work = repo.clone();
    host.on_command("vcs.refresh", move |_| {
        host_ref
            .upgrade()
            .unwrap()
            .set_vcs_status(Some(RepositoryStatus {
                root: root.clone(),
                branch: Some(work.git(&["branch", "--show-current"])),
                commit: Some(work.git(&["rev-parse", "HEAD"])),
                operation: work
                    .0
                    .join(".git/MERGE_HEAD")
                    .exists()
                    .then(|| "merge".into()),
                ..Default::default()
            }));
        Ok(None)
    });
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    host.on_command("vcs.resolveConflicts", move |_| {
        count.set(count.get() + 1);
        Ok(None)
    });
    let work = repo.clone();
    host.on_process("git", move |args, input| {
        let mut args = args.iter().map(String::as_str).collect::<Vec<_>>();
        if args.contains(&"ls-remote") {
            let remote = args.iter().position(|s| *s == "origin").unwrap();
            args[remote] = ".";
        }
        Ok(work.run(&args, input))
    });
    let patches = json!([
        {"versionNo":1,"commitId":source,"patchSetBizId":"s","relatedMergeItemType":"MERGE_SOURCE"},
        {"versionNo":1,"commitId":base,"patchSetBizId":"t","relatedMergeItemType":"MERGE_TARGET"}
    ]);
    let pair =
        Pair::latest(&serde_json::from_value::<Vec<Patch>>(patches.clone()).unwrap()).unwrap();
    let mr: Mr =
        serde_json::from_value(sample::response("/changeRequests/41", None).unwrap()).unwrap();
    host.on_fetch(move |request| {
        assert!(request.body.is_none());
        let data = if request.url.ends_with("/repositories/7") {
            json!({"id":7,"webUrl":"https://codeup.aliyun.com/sample/team/demo"})
        } else if request.url.ends_with("/diffs/patches") {
            patches.clone()
        } else {
            assert!(request.url.ends_with("/changeRequests/41"));
            sample::response("/changeRequests/41", None).unwrap()
        };
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&data).unwrap(),
        })
    });
    let start = || resolve(&api, &mr, &pair);
    assert!(!start().unwrap());
    fs::write(repo.0.join("new"), "untracked").unwrap();
    assert!(start().is_err());
    fs::remove_file(repo.0.join("new")).unwrap();
    host.open_editor("file.txt", "text", "target", &[]);
    host.type_in_editor("unsaved");
    assert!(start().is_err());
    host.open_editor("file.txt", "text", "target", &[]);
    let mut stale = pair.clone();
    stale.right.patch_set_biz_id = "old".into();
    host.answer_next_prompt(Some(&[]));
    assert!(resolve(&api, &mr, &stale).is_err());
    assert_eq!(repo.git(&["branch", "--show-current"]), "main");
    assert_eq!(calls.get(), 0);
    host.answer_next_prompt(Some(&[]));
    assert!(start().unwrap());
    assert_eq!(repo.git(&["rev-parse", "HEAD"]), source);
    assert_eq!(repo.git(&["rev-parse", "MERGE_HEAD"]), target);
    assert_eq!(repo.git(&["show", ":2:file.txt"]), "source");
    assert_eq!(repo.git(&["show", ":3:file.txt"]), "target");
    assert!(start().unwrap());
    assert_eq!(calls.get(), 2);
    assert_eq!(
        host.process_runs()
            .iter()
            .filter(|r| r.args.iter().any(|s| s == "merge"))
            .count(),
        1
    );
    repo.git(&["merge", "--abort"]);
    assert_eq!(repo.git(&["status", "--porcelain"]), "");
    assert_eq!(repo.git(&["rev-parse", "main"]), target);
    assert!(host.opened_urls().is_empty());
}

#[test]
fn review_worktree_pins_the_patch_and_preserves_both_checkouts() {
    use crate::git::worktree::{eligible, open};
    let temp = std::env::temp_dir().join(format!("codeup-review-{:x}", getrandom::u64().unwrap()));
    fs::create_dir(&temp).unwrap();
    let parent = Checkout(temp.canonicalize().unwrap());
    let path = parent.0.join("review fixture");
    fs::create_dir(&path).unwrap();
    let repo = Rc::new(Checkout(path));
    repo.git(&["init", "-b", "main"]);
    let source = repo.commit("reviewed");
    let current = repo.commit("newer");
    let url = "https://codeup.aliyun.com/sample/team/demo.git";
    repo.git(&["remote", "add", "origin", url]);
    fs::write(repo.0.join("file.txt"), "staged").unwrap();
    repo.git(&["add", "file.txt"]);
    fs::write(repo.0.join("file.txt"), "unsaved local work").unwrap();
    let (host, api) = wire();
    let host = host.with_capabilities(&[
        "project.read",
        "vcs.read",
        "process:git",
        "secrets",
        "net:openapi-rdc.aliyuncs.com",
    ]);
    let root = repo.0.to_str().unwrap();
    host.set_project_root(Some(root));
    host.set_vcs_repositories(vec![RepositoryInfo {
        root: root.into(),
        remotes: vec![("origin".into(), url.into())],
        ..Default::default()
    }]);
    host.set_vcs_remotes(&[("origin", url)]);
    let work = repo.clone();
    host.on_process("git", move |args, input| {
        let args = args.iter().map(String::as_str).collect::<Vec<_>>();
        Ok(work.run(&args, input))
    });
    let patches = json!([
        {"versionNo":1,"commitId":source,"patchSetBizId":"s","relatedMergeItemType":"MERGE_SOURCE"},
        {"versionNo":2,"commitId":current,"patchSetBizId":"s2","relatedMergeItemType":"MERGE_SOURCE"}
    ]);
    let patch: Patch = serde_json::from_value(patches[0].clone()).unwrap();
    let mut mr: Mr =
        serde_json::from_value(sample::response("/changeRequests/41", None).unwrap()).unwrap();
    host.on_fetch(move |req| {
        assert!(req.body.is_none());
        assert!(
            req.url
                .starts_with("https://openapi-rdc.aliyuncs.com/oapi/v1/")
        );
        let body = if req.url.ends_with("/repositories/7") {
            json!({"id":7,"webUrl":"https://codeup.aliyun.com/sample/team/demo"})
        } else {
            assert!(req.url.ends_with("/diffs/patches"));
            patches.clone()
        };
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&body).unwrap(),
        })
    });
    let mut invalid = patch.clone();
    invalid.related_merge_item_type = Side::MergeTarget;
    assert!(!eligible(&api, &mr, &invalid));
    invalid = patch.clone();
    invalid.commit_id = "--force".into();
    assert!(open(&api, &mr, &invalid).is_err());
    mr.source_project_id = 99;
    assert!(open(&api, &mr, &patch).is_err());
    mr.source_project_id = mr.target_project_id;
    assert!(host.process_runs().is_empty());
    open(&api, &mr, &patch).unwrap(); // Cancel the native prompt.
    assert!(host.opened_projects().is_empty());
    invalid = patch.clone();
    invalid.patch_set_biz_id = "gone".into();
    host.answer_next_prompt(Some(&[]));
    assert!(open(&api, &mr, &invalid).is_err());
    let review = || {
        host.answer_next_prompt(Some(&[]));
        open(&api, &mr, &patch)
    };
    repo.git(&[
        "remote",
        "set-url",
        "origin",
        "https://codeup.aliyun.com/sample/another.git",
    ]);
    assert!(review().is_err());
    assert_eq!(
        repo.git(&["worktree", "list", "--porcelain"])
            .matches("worktree ")
            .count(),
        1
    );
    repo.git(&["remote", "set-url", "origin", url]);
    review().unwrap();
    let (dest, new_window) = host.opened_projects().pop().unwrap();
    assert!(new_window);
    assert_eq!(PathBuf::from(&dest).parent().unwrap(), parent.0);
    assert_eq!(repo.git(&["-C", &dest, "rev-parse", "HEAD"]), source);
    assert_eq!(repo.git(&["-C", &dest, "branch", "--show-current"]), "");
    review().unwrap();
    assert_eq!(host.opened_projects(), vec![(dest.clone(), true); 2]);
    let file = PathBuf::from(&dest).join("file.txt");
    fs::write(&file, "keep this").unwrap();
    assert!(review().is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "keep this");
    assert_eq!(host.opened_projects().len(), 2);
    assert_eq!(repo.git(&["branch", "--show-current"]), "main");
    assert_eq!(repo.git(&["rev-parse", "HEAD"]), current);
    assert_eq!(repo.git(&["show", ":file.txt"]), "staged");
    assert_eq!(
        fs::read_to_string(repo.0.join("file.txt")).unwrap(),
        "unsaved local work"
    );
    assert_eq!(
        repo.git(&["worktree", "list", "--porcelain"])
            .matches("worktree ")
            .count(),
        2
    );
}
