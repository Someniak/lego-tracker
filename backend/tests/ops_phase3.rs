//! Phase 3 operational contract: the Strix workflow pins its actions and only
//! uploads filtered SARIF, raw scan output stays gitignored, and OPS documents
//! monitoring, restore drills and upgrades.
use std::path::{Path, PathBuf};

fn repo_path(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(relative)
}

fn read_repo_file(relative: &str) -> String {
    let path = repo_path(relative);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("read {}: {err}", path.display()))
}

#[test]
fn strix_workflow_is_manual_or_scheduled_pinned_and_uploads_filtered_sarif() {
    let workflow = read_repo_file(".github/workflows/strix.yml");
    let gitignore = read_repo_file(".gitignore");
    let filter_script = read_repo_file("scripts/filter_strix_sarif.py");

    assert!(workflow.contains("workflow_dispatch:"));
    assert!(workflow.contains("schedule:"));
    assert!(workflow.contains("security-events: write"));
    assert!(workflow.contains("STRIX_LLM"));
    assert!(workflow.contains("LLM_API_KEY"));
    assert!(workflow.contains("LLM_API_BASE"));
    assert!(workflow.contains("scripts/filter_strix_sarif.py"));
    assert!(workflow.contains("sarif_file: strix_runs/findings-actionable.sarif"));
    assert!(!workflow.contains("sarif_file: strix_runs/findings.sarif"));

    let mut uses_lines = 0;
    for (number, line) in workflow.lines().enumerate() {
        let trimmed = line.trim();
        let Some(uses) = trimmed.strip_prefix("uses:") else {
            continue;
        };
        uses_lines += 1;
        let (reference, comment) = uses
            .split_once('#')
            .unwrap_or_else(|| panic!("strix.yml:{}: missing version comment: {line}", number + 1));
        let reference = reference.trim();
        let (action, rev) = reference
            .split_once('@')
            .unwrap_or_else(|| panic!("strix.yml:{}: action is not pinned: {line}", number + 1));
        assert!(
            !action.is_empty(),
            "strix.yml:{}: missing action name",
            number + 1
        );
        assert!(
            rev.len() == 40 && rev.chars().all(|ch| ch.is_ascii_hexdigit()),
            "strix.yml:{}: {action} must be pinned to a full 40-char commit SHA, got {rev}",
            number + 1
        );
        assert!(
            !comment.trim().is_empty(),
            "strix.yml:{}: pinned action needs a version comment: {line}",
            number + 1
        );
    }
    assert_eq!(
        uses_lines, 2,
        "strix.yml should pin checkout and upload-sarif"
    );
    assert!(workflow.contains("github/codeql-action/upload-sarif@"));

    assert!(
        gitignore.lines().any(|line| line.trim() == "strix_runs/"),
        "raw Strix runs must stay gitignored"
    );
    assert!(filter_script.contains("filter_actionable"));
    assert!(filter_script.contains("level"));
    assert!(filter_script.contains("none"));
}

#[test]
fn ops_and_security_docs_cover_phase3_operations() {
    let ops = read_repo_file("docs/OPS.MD");
    let security = read_repo_file("docs/SECURITY.MD");
    let arch = read_repo_file("docs/ARCH.MD");

    for needle in [
        "Monitoring and alerting",
        "/api/healthz",
        "max-size",
        "OOMKilled",
        "BACKUP_PING_URL",
        "Strix SARIF tracking",
        "STRIX_LLM",
        "LLM_API_KEY",
        "Pre-upgrade checklist",
        "Restore drill",
        "PRAGMA integrity_check",
    ] {
        assert!(ops.contains(needle), "docs/OPS.MD must mention {needle}");
    }
    for needle in [
        "Changing the password",
        "POST /api/auth/password",
        "password_reused",
    ] {
        assert!(
            security.contains(needle),
            "docs/SECURITY.MD must mention {needle}"
        );
    }
    assert!(arch.contains("/api/auth/password"));
    assert!(arch.contains("Change password"));
}
