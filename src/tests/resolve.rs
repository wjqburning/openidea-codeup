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
