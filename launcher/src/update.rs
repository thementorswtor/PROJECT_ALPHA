//! "Is there something newer?" against GitHub (public API, no token): the newest release, and the
//! commits on GitHub that this repository does not have yet. Nothing is downloaded: the launcher
//! only says so and opens the page.
use std::path::Path;

pub const REPO: &str = "thementorswtor/PROJECT_ALPHA";
pub const REPO_URL: &str = "https://github.com/thementorswtor/PROJECT_ALPHA";
/// A generic name (no version, nothing about the PC).
const AGENT: &str = "ProjectAlpha-Launcher";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    /// A release newer than this launcher: (tag, page).
    pub release: Option<(String, String)>,
    /// Commits on GitHub's branch that the local repository lacks, and the page that lists them.
    pub commits_ahead: Option<u64>,
    pub commits_url: String,
    pub branch: String,
}

impl Info {
    pub fn has_news(&self) -> bool {
        self.release.is_some() || self.commits_ahead.is_some_and(|n| n > 0)
    }
}

/// `v0.10.2` -> (0, 10, 2).
pub fn parse_version(v: &str) -> Option<(u64, u64, u64)> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let v = v.split(['-', '+']).next()?;
    let mut it = v.split('.').map(|p| p.parse::<u64>().ok());
    Some((it.next()??, it.next().flatten().unwrap_or(0), it.next().flatten().unwrap_or(0)))
}

pub fn newer(remote: &str, local: &str) -> bool {
    matches!((parse_version(remote), parse_version(local)), (Some(r), Some(l)) if r > l)
}

/// The local repository's branch and commit, read from `.git` (no git needed): HEAD, a loose
/// ref or packed-refs; a worktree's `.git` file is followed.
pub fn local_head(repo: &Path) -> Option<(String, String)> {
    let mut git = repo.join(".git");
    if git.is_file() {
        let text = std::fs::read_to_string(&git).ok()?;
        let dir = text.trim().strip_prefix("gitdir:")?.trim().to_string();
        git = repo.join(dir);
    }
    let head = std::fs::read_to_string(git.join("HEAD")).ok()?;
    let head = head.trim();
    let Some(r) = head.strip_prefix("ref:") else { return Some((String::new(), head.to_string())) };
    let r = r.trim();
    let branch = r.strip_prefix("refs/heads/").unwrap_or(r).to_string();
    // A worktree keeps its refs in the common folder.
    let common = std::fs::read_to_string(git.join("commondir")).ok().map(|c| git.join(c.trim())).unwrap_or_else(|| git.clone());
    for base in [&git, &common] {
        if let Ok(sha) = std::fs::read_to_string(base.join(r)) {
            return Some((branch, sha.trim().to_string()));
        }
        if let Ok(packed) = std::fs::read_to_string(base.join("packed-refs")) {
            if let Some(sha) = packed_ref(&packed, r) {
                return Some((branch, sha));
            }
        }
    }
    None
}

pub fn packed_ref(packed: &str, name: &str) -> Option<String> {
    packed.lines().find_map(|l| {
        let (sha, n) = l.trim().split_once(' ')?;
        (n == name && sha.len() == 40).then(|| sha.to_string())
    })
}

fn get(url: &str) -> Result<serde_json::Value, String> {
    match ureq::get(url).set("User-Agent", AGENT).set("Accept", "application/vnd.github+json").timeout(std::time::Duration::from_secs(20)).call() {
        Ok(r) => r.into_json().map_err(|e| e.to_string()),
        Err(ureq::Error::Status(code, _)) => Err(format!("status {code}")),
        Err(e) => Err(explain(&e.to_string())),
    }
}

pub fn explain(e: &str) -> String {
    if e.contains("403") || e.contains("429") {
        t!("limite de consultas do GitHub atingido; tente de novo em uma hora", "GitHub's request limit reached; try again in an hour").into()
    } else if e.to_ascii_lowercase().contains("dns") || e.contains("Connection Failed") || e.to_ascii_lowercase().contains("timed out") {
        tf!("sem conexão com o GitHub ({e})", "no connection to GitHub ({e})")
    } else {
        e.to_string()
    }
}

/// A launcher release: it carries the launcher's zip (`ProjectAlpha-<version>.zip`). Releases of
/// victory.exe alone (date tags such as v2026.11.28.03) are not, so they never look newer.
fn is_launcher_release(json: &serde_json::Value) -> bool {
    json["assets"].as_array().is_some_and(|a| {
        a.iter().filter_map(|x| x["name"].as_str()).any(|n| {
            let n = n.to_ascii_lowercase();
            n.starts_with("projectalpha") && n.ends_with(".zip")
        })
    })
}

/// The newest launcher release (GitHub's list is newest first; drafts and pre-releases skipped),
/// when it is newer than `local_version`: (tag, page).
pub fn pick_release(list: &serde_json::Value, local_version: &str) -> Option<(String, String)> {
    let r = list.as_array()?.iter().find(|r| r["draft"].as_bool() != Some(true) && r["prerelease"].as_bool() != Some(true) && is_launcher_release(r))?;
    let tag = r["tag_name"].as_str()?;
    newer(tag, local_version).then(|| (tag.to_string(), r["html_url"].as_str().unwrap_or(REPO_URL).to_string()))
}

/// Looks on GitHub. `head`: the local branch and commit. With a repository (the launcher built
/// from source) what matters is the commits it lacks (pulling brings the launcher too); without
/// one (the release zip) it is a newer launcher release.
pub fn check(head: Option<(String, String)>) -> Result<Info, String> {
    let api = format!("https://api.github.com/repos/{REPO}");
    let mut info = Info::default();
    let mut errors = Vec::new();
    if head.is_none() {
        match get(&format!("{api}/releases?per_page=20")) {
            Ok(j) => info.release = pick_release(&j, env!("CARGO_PKG_VERSION")),
            Err(e) => errors.push(e),
        }
    }
    if let Some((branch, sha)) = head {
        let mut branches = vec![branch.clone()];
        if let Ok(repo) = get(&api) {
            if let Some(d) = repo["default_branch"].as_str() {
                if !branches.iter().any(|b| b == d) {
                    branches.push(d.to_string());
                }
            }
        }
        for b in branches.into_iter().filter(|b| !b.is_empty()) {
            match get(&format!("{api}/compare/{sha}...{b}")) {
                Ok(j) => {
                    info.commits_ahead = j["ahead_by"].as_u64();
                    info.commits_url = format!("{REPO_URL}/commits/{b}");
                    info.branch = b;
                    break;
                }
                Err(e) if e == "status 404" => continue, // branch (or the local commit) unknown to GitHub
                Err(e) => {
                    errors.push(e);
                    break;
                }
            }
        }
    }
    if info.commits_url.is_empty() {
        info.commits_url = format!("{REPO_URL}/commits");
    }
    if !errors.is_empty() && info.release.is_none() && info.commits_ahead.is_none() {
        return Err(errors.remove(0));
    }
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(parse_version("v0.10.2"), Some((0, 10, 2)));
        assert_eq!(parse_version("1.2-beta"), Some((1, 2, 0)));
        assert_eq!(parse_version("x"), None);
        assert!(newer("v0.2.0", "0.1.9"));
        assert!(!newer("v0.1.0", "0.1.0"));
        assert!(!newer("nightly", "0.1.0"));
    }

    #[test]
    fn releases() {
        use serde_json::json;
        let zip = |v: &str| json!([{ "name": format!("ProjectAlpha-{v}.zip") }]);
        let launcher = json!({ "tag_name": "v9.0.0", "html_url": "https://github.com/x/y/releases/tag/v9.0.0", "draft": false, "assets": zip("v9.0.0") });
        let runtime_only = json!({ "tag_name": "v2026.11.28.03", "draft": false, "assets": [{ "name": "victory.exe" }] });
        assert_eq!(pick_release(&json!([launcher.clone()]), "0.1.0"), Some(("v9.0.0".into(), "https://github.com/x/y/releases/tag/v9.0.0".into())));
        assert_eq!(pick_release(&json!([launcher.clone()]), "9.0.0"), None);
        // a release of victory.exe alone (a date tag) is skipped, never "newer"
        assert_eq!(pick_release(&json!([runtime_only.clone()]), "0.1.0"), None);
        assert_eq!(pick_release(&json!([runtime_only, launcher.clone()]), "0.1.0").map(|r| r.0), Some("v9.0.0".into()));
        let draft = json!({ "tag_name": "v10.0.0", "draft": true, "assets": zip("v10.0.0") });
        let pre = json!({ "tag_name": "v10.0.0", "prerelease": true, "assets": zip("v10.0.0") });
        assert_eq!(pick_release(&json!([draft, pre, launcher]), "0.1.0").map(|r| r.0), Some("v9.0.0".into()), "drafts and pre-releases skipped");
        assert_eq!(pick_release(&json!([]), "0.1.0"), None);
    }

    #[test]
    fn git_heads() {
        let d = std::env::temp_dir().join(format!("pa-git-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let sha = "0123456789abcdef0123456789abcdef01234567";
        std::fs::create_dir_all(d.join(".git/refs/heads")).unwrap();
        std::fs::write(d.join(".git/HEAD"), "ref: refs/heads/scarlett-work\n").unwrap();
        std::fs::write(d.join(".git/packed-refs"), format!("# pack-refs with: peeled\n{sha} refs/heads/scarlett-work\n")).unwrap();
        assert_eq!(local_head(&d), Some(("scarlett-work".into(), sha.into())));
        std::fs::write(d.join(".git/refs/heads/scarlett-work"), format!("{}\n", sha.replace('0', "f"))).unwrap();
        assert_eq!(local_head(&d).unwrap().1, sha.replace('0', "f"), "a loose ref wins");
        std::fs::write(d.join(".git/HEAD"), format!("{sha}\n")).unwrap();
        assert_eq!(local_head(&d), Some((String::new(), sha.into())), "detached");
        assert!(local_head(&d.join("nope")).is_none());
        let _ = std::fs::remove_dir_all(d);
    }
}
