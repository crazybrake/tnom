use std::process::Command;

/// The short hash of HEAD, with "-dirty" for changes in the tree.
fn build_id() -> String {
    let git = |args: &[&str]| {
        Command::new("git")
            .args(args)
            .output()
            .ok()
            .filter(|output| output.status.success())
            .and_then(|output| String::from_utf8(output.stdout).ok())
    };
    let Some(hash) = git(&["rev-parse", "--short=10", "HEAD"]) else {
        return "unknown".to_owned();
    };
    let dirty = git(&["status", "--porcelain"])
        .is_some_and(|text| !text.trim().is_empty());
    let hash = hash.trim();
    if dirty {
        format!("{hash}-dirty")
    } else {
        hash.to_owned()
    }
}

fn main() {
    // Only the refs: the git calls of this script touch .git and its
    // index, so a watch of those would build again at each run. A tree
    // that becomes dirty with no new source keeps its old mark.
    // A worktree has a .git file; resolve its real metadata paths.
    let branch = Command::new("git")
        .args(["symbolic-ref", "--quiet", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok());
    let mut names = vec!["HEAD", "packed-refs"];
    if let Some(branch) = &branch {
        names.push(branch.trim());
    }
    for name in names {
        if let Ok(output) = Command::new("git")
            .args(["rev-parse", "--git-path", name])
            .output()
        {
            if output.status.success() {
                let path = String::from_utf8_lossy(&output.stdout);
                let path = path.trim();
                // a missing file (no packed-refs yet) would count as
                // changed at each build
                if std::path::Path::new(path).exists() {
                    println!("cargo:rerun-if-changed={path}");
                }
            }
        }
    }
    println!("cargo:rustc-env=IM_BUILD={}", build_id());
}
