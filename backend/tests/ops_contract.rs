//! Operational contract tests.
//!
//! Pin the claims `docs/OPS.MD`, `AGENTS.md`, `renovate.json`, the Dockerfile
//! and workflows make about the container image and local gates: `sqlite3` is
//! present for the documented backup targets, release builds honour
//! `Cargo.lock`, workflow actions are pinned to full commit SHAs, the release
//! workflow publishes the runtime image to GHCR, `make lint` covers formatting,
//! and stale "no CI" claims have not crept back in.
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
    assert!(
        !repo_path("Dockerfile").exists(),
        "docker/Dockerfile is the canonical image; the stale top-level Dockerfile must not return"
    );
}

fn assert_actions_pinned(workflow: &str, text: &str) -> usize {
    let mut uses_lines = 0;

    for (number, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        let Some(uses) = trimmed.strip_prefix("uses:") else {
            continue;
        };
        uses_lines += 1;

        let (reference, comment) = uses.split_once('#').unwrap_or_else(|| {
            panic!("{workflow}:{}: missing version comment: {line}", number + 1)
        });
        let reference = reference.trim();
        let (action, rev) = reference
            .split_once('@')
            .unwrap_or_else(|| panic!("{workflow}:{}: action is not pinned: {line}", number + 1));
        assert!(
            !action.is_empty(),
            "{workflow}:{}: missing action name",
            number + 1
        );
        assert!(
            rev.len() == 40 && rev.chars().all(|ch| ch.is_ascii_hexdigit()),
            "{workflow}:{}: {action} must be pinned to a full 40-char commit SHA, got {rev}",
            number + 1
        );
        assert!(
            !comment.trim().is_empty(),
            "{workflow}:{}: pinned action needs a version comment: {line}",
            number + 1
        );
    }

    uses_lines
}

#[test]
fn workflow_actions_are_pinned_to_full_commit_shas() {
    for (workflow, expected) in [
        (".github/workflows/ci.yml", 4),
        (".github/workflows/release.yml", 5),
        (".github/workflows/diagrams.yml", 1),
    ] {
        let text = read_repo_file(workflow);
        let uses_lines = assert_actions_pinned(workflow, &text);
        assert_eq!(
            uses_lines, expected,
            "{workflow} should pin all {expected} action references"
        );
    }
}

#[test]
fn release_workflow_publishes_the_runtime_image_to_ghcr() {
    let release = read_repo_file(".github/workflows/release.yml");

    for needle in [
        "\"v*\"",
        "packages: write",
        "ghcr.io/someniak/lego-tracker",
        "file: docker/Dockerfile",
        "target: runtime",
        "push: true",
        "docker/build-push-action@",
    ] {
        assert!(
            release.contains(needle),
            "release.yml must contain {needle:?} for the documented GHCR delivery"
        );
    }
}

#[test]
fn production_backup_and_compose_guardrails_are_present() {
    let makefile = read_repo_file("Makefile");
    let compose = read_repo_file("docker/docker-compose.prod.yml");

    let backup = make_recipe(&makefile, "server-backup").join("\n");
    assert!(
        backup.contains("sqlite3 /data/lego.db \".backup"),
        "make server-backup must use sqlite3 .backup on the prod database: {backup}"
    );
    assert!(
        backup.contains("backups/"),
        "make server-backup must write into ./backups: {backup}"
    );
    assert!(
        makefile.contains("prod-up: pull-image"),
        "make prod-up must deploy the published GHCR image instead of building locally"
    );

    for needle in [
        "image: caddy:",
        "expose:",
        "- \"${WEB_PORT:-5001}:443\"",
        "mem_limit: 128m",
        "max-size: \"10m\"",
        "max-file: \"3\"",
    ] {
        assert!(
            compose.contains(needle),
            "docker-compose.prod.yml must keep production guardrail {needle:?}"
        );
    }
    assert!(
        !compose.contains("${WEB_PORT:-5001}:8000"),
        "the app HTTP port must not be published directly in prod"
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
fn architecture_diagrams_have_sources_and_rendered_exports() {
    let arch = read_repo_file("docs/ARCH.MD");
    let makefile = read_repo_file("Makefile");
    let script = read_repo_file("scripts/render-diagrams.sh");

    for needle in [
        "## Architecture views",
        "### System context",
        "### Application architecture",
        "### Runtime architecture",
        "### Deployment architecture",
        "### Delivery and CI/CD",
        "### Observability",
        "### Operations and backup",
        "### Data model",
        "### Key runtime flows",
        "```mermaid",
    ] {
        assert!(
            arch.contains(needle),
            "docs/ARCH.MD should contain {needle:?}"
        );
    }
    assert!(makefile.contains("diagrams:"));
    assert!(makefile.contains("diagrams-check:"));
    assert!(script.contains("minlag/mermaid-cli"));
    assert!(script.contains("--check"));

    for source in [
        "archi-system-context",
        "archi-application",
        "archi-runtime",
        "archi-deployment",
        "archi-delivery",
        "archi-observability",
        "archi-operations",
        "archi-data-model",
    ] {
        assert!(
            repo_path(&format!("docs/arch/architecture/{source}.mmd")).is_file(),
            "missing Mermaid source {source}.mmd"
        );
        assert!(
            repo_path(&format!("docs/arch/exports/{source}.svg")).is_file(),
            "missing rendered SVG {source}.svg"
        );
    }
    for flow in [
        "flows-overview",
        "flows-auth-session",
        "flows-catalog-lookup",
        "flows-price-rescan",
    ] {
        assert!(
            repo_path(&format!("docs/arch/flows/{flow}.mmd")).is_file(),
            "missing Mermaid source {flow}.mmd"
        );
        assert!(
            repo_path(&format!("docs/arch/exports/{flow}.svg")).is_file(),
            "missing rendered SVG {flow}.svg"
        );
    }
}

#[test]
fn kubernetes_chart_and_docs_are_present() {
    let chart = read_repo_file("charts/lego-tracker/Chart.yaml");
    let values = read_repo_file("charts/lego-tracker/values.yaml");
    let deployment = read_repo_file("charts/lego-tracker/templates/deployment.yaml");
    let docs = read_repo_file("docs/KUBERNETES.MD");
    let ci = read_repo_file(".github/workflows/ci.yml");
    let readme = read_repo_file("README.md");

    assert!(chart.contains("name: lego-tracker"));
    assert!(values.contains("repository: ghcr.io/someniak/lego-tracker"));
    assert!(values.contains("readOnlyRootFilesystem: true"));
    assert!(deployment.contains("securityContext:"));
    assert!(deployment.contains("strategy:"));
    assert!(deployment.contains("type: Recreate"));
    for needle in [
        "# Kubernetes",
        "Helm",
        "single replica",
        "ReadWriteOnce",
        "backups",
        "Restore",
        "cert-manager",
    ] {
        assert!(
            docs.to_ascii_lowercase()
                .contains(&needle.to_ascii_lowercase()),
            "docs/KUBERNETES.MD should mention {needle:?}"
        );
    }
    assert!(ci.contains("alpine/helm:3.16.2"));
    assert!(ci.contains("charts/lego-tracker"));
    assert!(readme.contains("docs/KUBERNETES.MD"));
}

#[test]
fn docs_and_config_describe_current_delivery_without_stale_claims() {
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
            "{name} still claims CI itself pushes an image to GHCR"
        );
    }

    for needle in [
        ".github/workflows/ci.yml",
        ".github/workflows/release.yml",
        "ghcr.io/someniak/lego-tracker",
        "make server-backup",
        "TLS certificates",
    ] {
        assert!(
            ops.contains(needle),
            "docs/OPS.MD should document {needle:?}"
        );
    }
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
