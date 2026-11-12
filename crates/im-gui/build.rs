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
    // cargo ignores a missing path here, so a tree with no .git is ok.
    println!("cargo:rerun-if-changed=../../.git/HEAD");
    println!("cargo:rerun-if-changed=../../.git/index");
    println!("cargo:rustc-env=IM_BUILD={}", build_id());
}
