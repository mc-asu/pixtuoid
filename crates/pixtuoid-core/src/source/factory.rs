//! The jobs the software factory plugin keeps in a repo,
//! `.factory/jobs/<job>/state.json`. One that passed its checks waits for its
//! user to start the delivery, which no turn of its session may ask for.

use std::path::{Path, PathBuf};

/// Bounds one job's state file, which is well under 1 KiB.
const MAX_STATE_BYTES: u64 = 64 * 1024;
/// Bounds a `HEAD` and a worktree's `.git` file, each one line.
const MAX_GIT_LINE_BYTES: u64 = 8 * 1024;

/// What a job that waits for its delivery asks its user for.
const DELIVER: &str = "ready for /factory:deliver";
/// The `status` of one.
const ACCEPTED: &str = "abnahme";

/// What the job on the branch checked out in `folder` waits on its user for. A
/// folder also holds the jobs its branch merged, so the branch picks the one.
pub(crate) fn asks(folder: &Path) -> Option<String> {
    let jobs = std::fs::read_dir(folder.join(".factory/jobs")).ok()?;
    let branch = branch(folder)?;
    jobs.flatten()
        .filter_map(|job| {
            let state = job.path().join("state.json");
            let bytes = crate::source::read_bounded_bytes(&state, MAX_STATE_BYTES).ok()?;
            serde_json::from_slice::<serde_json::Value>(&bytes).ok()
        })
        .any(|state| {
            let is = |key, value| state.get(key).and_then(|v| v.as_str()) == Some(value);
            is("branch", branch.as_str()) && is("status", ACCEPTED)
        })
        .then(|| DELIVER.to_owned())
}

/// The branch checked out in `folder`, a repo's or a linked worktree's root.
fn branch(folder: &Path) -> Option<String> {
    let line = |path: &Path| {
        let bytes = crate::source::read_bounded_bytes(path, MAX_GIT_LINE_BYTES).ok()?;
        Some(String::from_utf8(bytes).ok()?.trim_end().to_owned())
    };
    let git = folder.join(".git");
    let git: PathBuf = match line(&git) {
        // A worktree's is a file naming its own folder
        // (<https://git-scm.com/docs/gitrepository-layout>).
        Some(link) => folder.join(link.strip_prefix("gitdir: ")?),
        None => git,
    };
    let head = line(&git.join("HEAD"))?;
    Some(head.strip_prefix("ref: refs/heads/")?.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: PathBuf, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn job(folder: &Path, name: &str, status: &str, branch: &str) {
        let state = serde_json::json!({ "status": status, "branch": branch });
        let path = folder.join(".factory/jobs").join(name).join("state.json");
        write(path, &state.to_string());
    }

    #[test]
    fn an_accepted_job_of_the_checked_out_branch_waits_for_its_delivery() {
        let repo = tempfile::tempdir().unwrap();
        let repo = repo.path();
        assert_eq!(asks(repo), None, "no factory");
        write(repo.join(".git/HEAD"), "ref: refs/heads/factory/b\n");
        job(repo, "a", "abnahme", "factory/a");
        job(repo, "b", "bau", "factory/b");
        assert_eq!(asks(repo), None, "another branch's, and one in the making");
        job(repo, "b", "abnahme", "factory/b");
        assert_eq!(asks(repo).as_deref(), Some(DELIVER));
        job(repo, "b", "ausgeliefert", "factory/b");
        assert_eq!(asks(repo), None, "delivered");

        let tree = repo.join("tree");
        job(&tree, "a", "abnahme", "factory/a");
        write(tree.join(".git"), "gitdir: ../.git/worktrees/tree\n");
        write(
            repo.join(".git/worktrees/tree/HEAD"),
            "ref: refs/heads/factory/a\n",
        );
        assert_eq!(asks(&tree).as_deref(), Some(DELIVER), "a linked worktree");
        write(repo.join(".git/worktrees/tree/HEAD"), "0123abcd\n");
        assert_eq!(asks(&tree), None, "no branch checked out");
    }
}
