//! Operational contract tests.
//!
//! Pin the claims `docs/OPS.MD`, `AGENTS.md`, `renovate.json`, the Dockerfile
//! and CI make about the container image and local gates: `sqlite3` is present
//! for the documented backup targets, release builds honour `Cargo.lock`, CI
//! actions are pinned to full commit SHAs, `make lint` covers formatting, and
//! the stale "no CI" / GHCR publish claims have not crept back in.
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

fn docker_stage<'a>(dockerfile: &'a str, name: &str) -> Vec<&'a str> {
    let marker = format!(" AS {name}");
    let mut lines = dockerfile.lines().skip_while(|line| {
        !(line.trim_start().starts_with("FROM ") && line.trim_end().ends_with(&marker))
    });
    let header = lines
        .next()
        .unwrap_or_else(|| panic!("Dockerfile has no stage named {name}"));
    let mut body = vec![header];
    for line in lines {
        if line.trim_start().starts_with("FROM ") {
            break;
        }
        body.push(line);
    }
    body
}

fn make_recipe<'a>(makefile: &'a str, target: &str) -> Vec<&'a str> {
    let prefix = format!("{target}:");
    let mut lines = makefile
        .lines()
        .skip_while(|line| !line.starts_with(&prefix));
    lines
        .next()
        .unwrap_or_else(|| panic!("Makefile has no {target} target"));
    lines.take_while(|line| line.starts_with('\t')).collect()
}

#[test]
fn docker_images_install_sqlite3_and_build_locked() {
    let dockerfile = read_repo_file("docker/Dockerfile");

    for stage in ["backend", "runtime"] {
        let lines = docker_stage(&dockerfile, stage);
        assert!(
            lines
                .iter()
                .any(|line| { line.contains("apt-get install") && line.contains("sqlite3") }),
            "Dockerfile stage `{stage}` must install sqlite3 for the backup targets"
        );
    }

    let release_builds: Vec<&str> = dockerfile
        .lines()
        .filter(|line| line.contains("cargo build --release"))
        .collect();
    assert!(
        release_builds.len() >= 2,
        "Dockerfile should run both release build stages"
    );
    for build in release_builds {
        assert!(
            build.contains("--locked"),
            "Docker release build must pass --locked like CI: {build}"
        );
    }
}

#[test]
fn ci_actions_are_pinned_to_full_commit_shas() {
    let ci = read_repo_file(".github/workflows/ci.yml");
    let mut uses_lines = 0;

    for (number, line) in ci.lines().enumerate() {
        let trimmed = line.trim();
        let Some(uses) = trimmed.strip_prefix("uses:") else {
            continue;
        };
        uses_lines += 1;

        let (reference, comment) = uses
            .split_once('#')
            .unwrap_or_else(|| panic!("ci.yml:{}: missing version comment: {line}", number + 1));
        let reference = reference.trim();
        let (action, rev) = reference
            .split_once('@')
            .unwrap_or_else(|| panic!("ci.yml:{}: action is not pinned: {line}", number + 1));
        assert!(
            !action.is_empty(),
            "ci.yml:{}: missing action name",
            number + 1
        );
        assert!(
            rev.len() == 40 && rev.chars().all(|ch| ch.is_ascii_hexdigit()),
            "ci.yml:{}: {action} must be pinned to a full 40-char commit SHA, got {rev}",
            number + 1
        );
        assert!(
            !comment.trim().is_empty(),
            "ci.yml:{}: pinned action needs a version comment: {line}",
            number + 1
        );
    }

    assert_eq!(
        uses_lines, 4,
        "ci.yml should pin all four action references"
    );
}

#[test]
fn make_lint_checks_formatting_and_clippy_and_gates_use_the_lockfile() {
    let makefile = read_repo_file("Makefile");

    let lint = make_recipe(&makefile, "lint");
    let lint_text = lint.join("\n");
    assert!(
        lint_text.contains("cd backend"),
        "make lint must run in backend: {lint_text}"
    );
    assert!(
        lint_text.contains("fmt --check"),
        "make lint must check formatting like CI: {lint_text}"
    );
    assert!(
        lint_text.contains("clippy --all-targets --locked") && lint_text.contains("-D warnings"),
        "make lint must run locked clippy with warnings denied: {lint_text}"
    );

    let test_backend = make_recipe(&makefile, "test-backend").join("\n");
    assert!(
        test_backend.contains("test --locked"),
        "make test-backend must use --locked like CI: {test_backend}"
    );

    let build = make_recipe(&makefile, "build").join("\n");
    assert!(
        build.contains("build --release --locked"),
        "make build must use --locked like the Dockerfile and CI: {build}"
    );
}

#[test]
fn docs_and_config_describe_current_ci_without_stale_claims() {
    let ops = read_repo_file("docs/OPS.MD");
    let agents = read_repo_file("AGENTS.md");
    let renovate = read_repo_file("renovate.json");

    for (name, text) in [
        ("docs/OPS.MD", &ops),
        ("AGENTS.md", &agents),
        ("renovate.json", &renovate),
    ] {
        let lower = text.to_ascii_lowercase();
        assert!(
            !lower.contains("no ci"),
            "{name} still claims there is no CI"
        );
        assert!(
            !lower.contains("push to ghcr"),
            "{name} still claims CI pushes an image to GHCR"
        );
    }

    assert!(
        ops.contains(".github/workflows/ci.yml"),
        "docs/OPS.MD should name the actual CI workflow"
    );
    assert!(
        ops.contains("does not build or\npublish a container image")
            || ops.contains("does not build or publish a container image"),
        "docs/OPS.MD should state that CI does not publish an image"
    );
    assert!(
        ops.contains("Nothing is automerged"),
        "docs/OPS.MD should keep the manual-merge rule"
    );
    assert!(
        renovate
            .to_ascii_lowercase()
            .contains("nothing is automerged"),
        "renovate.json should keep the manual-merge rule"
    );
    assert!(
        agents
            .to_ascii_lowercase()
            .contains("nothing is automerged"),
        "AGENTS.md should keep the manual-merge rule"
    );
}
