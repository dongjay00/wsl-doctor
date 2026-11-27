use probe::StaticSnapshot;

use super::{Check, Outcome};
use crate::finding::{EvidenceValue, Finding, Severity};

/// Files on a Windows drive (`/mnt/c/...`) are reached from WSL2 through a
/// network-like file share, so builds, `git status` and editors are much slower.
pub struct MntCRepo;

impl Check for MntCRepo {
    fn id(&self) -> &'static str {
        "mnt-c-repo"
    }

    fn outcomes(&self) -> &'static [Outcome] {
        &[
            Outcome {
                name: "repo-on-windows-drive",
                evidence: &["cwd", "git_root"],
            },
            Outcome {
                name: "on-windows-drive",
                evidence: &["cwd"],
            },
            Outcome {
                name: "ok",
                evidence: &["cwd"],
            },
        ]
    }

    fn run(&self, snapshot: &StaticSnapshot) -> Finding {
        let loc = &snapshot.work_location;
        let path = |p: &std::path::Path| EvidenceValue::Text(p.display().to_string());
        let finding = match (loc.on_windows_mount, &loc.git_root) {
            (true, Some(root)) => Finding::new(self.id(), Severity::Warn)
                .outcome("repo-on-windows-drive")
                .evidence("git_root", path(root)),
            (true, None) => Finding::new(self.id(), Severity::Info).outcome("on-windows-drive"),
            (false, _) => Finding::new(self.id(), Severity::Ok),
        };
        finding.evidence("cwd", path(&loc.cwd))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::{assert_declared, healthy_snapshot};
    use crate::finding::{EvidenceValue, Fix, Severity};
    use probe::WorkLocation;

    fn at(cwd: &str, git_root: Option<&str>, on_windows_mount: bool) -> StaticSnapshot {
        StaticSnapshot {
            work_location: WorkLocation {
                cwd: cwd.into(),
                git_root: git_root.map(Into::into),
                on_windows_mount,
            },
            ..healthy_snapshot()
        }
    }

    fn text(f: &Finding, key: &str) -> Option<String> {
        f.evidence
            .iter()
            .find(|e| e.key == key)
            .and_then(|e| match &e.value {
                EvidenceValue::Text(t) => Some(t.clone()),
                _ => None,
            })
    }

    #[test]
    fn repository_on_a_windows_drive_is_a_warning() {
        let f = MntCRepo.run(&at("/mnt/c/src/app/lib", Some("/mnt/c/src/app"), true));

        assert_eq!(f.severity, Severity::Warn);
        assert_eq!(f.outcome, "repo-on-windows-drive");
        assert_eq!(text(&f, "git_root").as_deref(), Some("/mnt/c/src/app"));
        assert_eq!(
            f.fix,
            Fix::None,
            "moving a repository is the user's decision"
        );
    }

    #[test]
    fn windows_drive_outside_a_repository_is_info() {
        let f = MntCRepo.run(&at("/mnt/c/Users/user/Downloads", None, true));

        assert_eq!(f.severity, Severity::Info);
        assert_eq!(f.outcome, "on-windows-drive");
        assert_eq!(
            text(&f, "cwd").as_deref(),
            Some("/mnt/c/Users/user/Downloads")
        );
    }

    #[test]
    fn linux_filesystem_is_ok_with_or_without_a_repository() {
        for git_root in [Some("/home/user/proj"), None] {
            let f = MntCRepo.run(&at("/home/user/proj", git_root, false));

            assert_eq!(f.severity, Severity::Ok, "{git_root:?}");
            assert_eq!(f.fix, Fix::None);
        }
    }

    #[test]
    fn every_finding_matches_the_declared_outcomes() {
        for snapshot in [
            at("/mnt/c/src/app", Some("/mnt/c/src/app"), true),
            at("/mnt/d/tmp", None, true),
            at("/home/user", None, false),
            at("/home/user/proj", Some("/home/user/proj"), false),
        ] {
            assert_declared(&MntCRepo, &MntCRepo.run(&snapshot));
        }
    }
}
