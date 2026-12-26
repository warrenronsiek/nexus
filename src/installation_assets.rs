// @feature audit-registry
// @spec docs/features/audit-registry.md
// @feature agent-traces
// @spec docs/features/agent-traces.md
// @feature installation
// @feature execution
// @spec docs/features/execution.md
// @feature hooks
// @spec docs/features/hooks.md
// @feature code-concerns
// @feature sos
// @feature usage-analytics
// @feature evals
// @feature work-history
// @feature delivery-coordination
// @feature tickets
// @spec docs/features/installation.md
// @spec docs/features/code-concerns.md
// @spec docs/features/sos.md
// @spec docs/features/usage-analytics.md
// @spec docs/features/evals.md
// @spec docs/features/work-history.md
// @spec docs/features/delivery-coordination.md
// @spec docs/features/tickets.md
// Bundled source assets form one installation manifest shared by both hosts.

pub(crate) const EXECUTION_SKILL: &str = include_str!("../skills/nexus-execution/SKILL.md");
pub(crate) const HOOKS_SKILL: &str = include_str!("../skills/nexus-hooks/SKILL.md");
pub(crate) const AGENT_TRACES_SKILL: &str = include_str!("../skills/nexus-agent-traces/SKILL.md");
pub(crate) const TICKETS_SKILL: &str = include_str!("../skills/nexus-tickets/SKILL.md");

pub(super) const SKILL_NAMES: [&str; 26] = [
    "code-architect",
    "code-complexity-analysis",
    "code-deletion",
    "factorization",
    "tdd",
    "nexus",
    "nexus-setup",
    "nexus-coordination",
    "nexus-agent-memory",
    "nexus-agent-traces",
    "nexus-papercuts",
    "nexus-sos",
    "nexus-code-concerns",
    "nexus-usage-analytics",
    "nexus-observability",
    "nexus-development",
    "nexus-build-eval",
    "nexus-eval-audit",
    "nexus-hillclimb",
    "nexus-eval-history",
    "nexus-work-history",
    "nexus-tickets",
    "nexus-pr-management",
    "nexus-audit",
    "nexus-execution",
    "nexus-hooks",
];
pub(super) const SKILL_FILES: [(&str, &str); 55] = [
    ("nexus-execution/SKILL.md", EXECUTION_SKILL),
    ("nexus-hooks/SKILL.md", HOOKS_SKILL),
    (
        "code-architect/SKILL.md",
        include_str!("../skills/code-architect/SKILL.md"),
    ),
    (
        "code-architect/references/feature-mapping.md",
        include_str!("../skills/code-architect/references/feature-mapping.md"),
    ),
    (
        "code-architect/references/rust.md",
        include_str!("../skills/code-architect/references/rust.md"),
    ),
    (
        "code-complexity-analysis/SKILL.md",
        include_str!("../skills/code-complexity-analysis/SKILL.md"),
    ),
    (
        "code-deletion/SKILL.md",
        include_str!("../skills/code-deletion/SKILL.md"),
    ),
    (
        "factorization/SKILL.md",
        include_str!("../skills/factorization/SKILL.md"),
    ),
    (
        "factorization/UPSTREAM.json",
        include_str!("../skills/factorization/UPSTREAM.json"),
    ),
    (
        "factorization/agents/openai.yaml",
        include_str!("../skills/factorization/agents/openai.yaml"),
    ),
    (
        "factorization/vendor/SKILL.md",
        include_str!("../skills/factorization/vendor/SKILL.md"),
    ),
    (
        "factorization/vendor/agents/openai.yaml",
        include_str!("../skills/factorization/vendor/agents/openai.yaml"),
    ),
    (
        "factorization/vendor/assets/AGENTS-section.md",
        include_str!("../skills/factorization/vendor/assets/AGENTS-section.md"),
    ),
    (
        "factorization/vendor/assets/configuration-contract.json",
        include_str!("../skills/factorization/vendor/assets/configuration-contract.json"),
    ),
    (
        "factorization/vendor/assets/icon.svg",
        include_str!("../skills/factorization/vendor/assets/icon.svg"),
    ),
    (
        "factorization/vendor/assets/metric-vectors.json",
        include_str!("../skills/factorization/vendor/assets/metric-vectors.json"),
    ),
    (
        "factorization/vendor/references/annotations-and-ir.md",
        include_str!("../skills/factorization/vendor/references/annotations-and-ir.md"),
    ),
    (
        "factorization/vendor/references/integration-and-linting.md",
        include_str!("../skills/factorization/vendor/references/integration-and-linting.md"),
    ),
    (
        "factorization/vendor/references/language-adaptation.md",
        include_str!("../skills/factorization/vendor/references/language-adaptation.md"),
    ),
    (
        "factorization/vendor/references/metrics.md",
        include_str!("../skills/factorization/vendor/references/metrics.md"),
    ),
    (
        "factorization/vendor/references/validation-and-acceptance.md",
        include_str!("../skills/factorization/vendor/references/validation-and-acceptance.md"),
    ),
    (
        "factorization/vendor/scripts/metric_kernel.py",
        include_str!("../skills/factorization/vendor/scripts/metric_kernel.py"),
    ),
    (
        "factorization/vendor/scripts/test_metric_kernel.py",
        include_str!("../skills/factorization/vendor/scripts/test_metric_kernel.py"),
    ),
    ("nexus/SKILL.md", include_str!("../skills/nexus/SKILL.md")),
    (
        "nexus-code-concerns/SKILL.md",
        include_str!("../skills/nexus-code-concerns/SKILL.md"),
    ),
    (
        "nexus-agent-memory/SKILL.md",
        include_str!("../skills/nexus-agent-memory/SKILL.md"),
    ),
    (
        "nexus-build-eval/SKILL.md",
        include_str!("../skills/nexus-build-eval/SKILL.md"),
    ),
    (
        "nexus-coordination/SKILL.md",
        include_str!("../skills/nexus-coordination/SKILL.md"),
    ),
    (
        "nexus-development/SKILL.md",
        include_str!("../skills/nexus-development/SKILL.md"),
    ),
    (
        "nexus-development/references/persistence-validation.md",
        include_str!("../skills/nexus-development/references/persistence-validation.md"),
    ),
    (
        "nexus-development/references/source-structure.md",
        include_str!("../skills/nexus-development/references/source-structure.md"),
    ),
    (
        "nexus-eval-audit/SKILL.md",
        include_str!("../skills/nexus-eval-audit/SKILL.md"),
    ),
    (
        "nexus-eval-history/SKILL.md",
        include_str!("../skills/nexus-eval-history/SKILL.md"),
    ),
    (
        "nexus-eval-history/references/nexus-evals.md",
        include_str!("../skills/nexus-eval-history/references/nexus-evals.md"),
    ),
    (
        "nexus-hillclimb/SKILL.md",
        include_str!("../skills/nexus-hillclimb/SKILL.md"),
    ),
    (
        "nexus-observability/SKILL.md",
        include_str!("../skills/nexus-observability/SKILL.md"),
    ),
    (
        "nexus-papercuts/SKILL.md",
        include_str!("../skills/nexus-papercuts/SKILL.md"),
    ),
    (
        "nexus-setup/SKILL.md",
        include_str!("../skills/nexus-setup/SKILL.md"),
    ),
    (
        "nexus-setup/references/integration.md",
        include_str!("../skills/nexus-setup/references/integration.md"),
    ),
    (
        "nexus-setup/references/agent-instructions.md",
        include_str!("../skills/nexus-setup/references/agent-instructions.md"),
    ),
    (
        "nexus-sos/SKILL.md",
        include_str!("../skills/nexus-sos/SKILL.md"),
    ),
    ("nexus-agent-traces/SKILL.md", AGENT_TRACES_SKILL),
    (
        "nexus-usage-analytics/SKILL.md",
        include_str!("../skills/nexus-usage-analytics/SKILL.md"),
    ),
    (
        "nexus-usage-analytics/references/integration.md",
        include_str!("../skills/nexus-usage-analytics/references/integration.md"),
    ),
    (
        "nexus-work-history/SKILL.md",
        include_str!("../skills/nexus-work-history/SKILL.md"),
    ),
    ("nexus-tickets/SKILL.md", TICKETS_SKILL),
    (
        "nexus-audit/SKILL.md",
        include_str!("../skills/nexus-audit/SKILL.md"),
    ),
    (
        "nexus-pr-management/SKILL.md",
        include_str!("../skills/nexus-pr-management/SKILL.md"),
    ),
    (
        "nexus-work-history/references/integration.md",
        include_str!("../skills/nexus-work-history/references/integration.md"),
    ),
    (
        "nexus-work-history/references/host-adapters.md",
        include_str!("../skills/nexus-work-history/references/host-adapters.md"),
    ),
    (
        "nexus-audit/references/task-evidence.md",
        include_str!("../skills/nexus-audit/references/task-evidence.md"),
    ),
    (
        "nexus-audit/scripts/nexus-audit-check.py",
        include_str!("../scripts/nexus-audit-check.py"),
    ),
    ("tdd/SKILL.md", include_str!("../skills/tdd/SKILL.md")),
    (
        "nexus-work-history/scripts/work-capture.sh",
        include_str!("../scripts/work-capture.sh"),
    ),
    (
        "nexus-work-history/scripts/nexus-work-github.py",
        include_str!("../scripts/nexus-work-github.py"),
    ),
];

// The Rust guidance now belongs to code-architect; preserve adjacent user files.
pub(super) const RETIRED_SKILL_FILES: [&str; 1] = ["functional-rust/SKILL.md"];

pub(super) const PI_EXTENSION_FILES: [(&str, &str); 6] = [
    ("capture.ts", include_str!("../pi-extension/src/capture.ts")),
    (
        "host-context.ts",
        include_str!("../pi-extension/src/host-context.ts"),
    ),
    ("index.ts", include_str!("../pi-extension/src/index.ts")),
    (
        "inventory-capture.ts",
        include_str!("../pi-extension/src/inventory-capture.ts"),
    ),
    (
        "mcp-client.ts",
        include_str!("../pi-extension/src/mcp-client.ts"),
    ),
    (
        "memory-context.ts",
        include_str!("../pi-extension/src/memory-context.ts"),
    ),
];

// Remove only modules installed by the retired Nexus terminal interface.
pub(super) const RETIRED_PI_UI_FILES: [&str; 51] = [
    "dashboard-options.ts",
    "concerns.ts",
    "concerns-pane.ts",
    "concerns-state.ts",
    "concerns-requests.ts",
    "concerns-view.ts",
    "concerns-evidence.ts",
    "charts.ts",
    "work-waterfall.ts",
    "work-activity-style.ts",
    "work-waterfall-metadata.ts",
    "work-interval.ts",
    "work-dashboard.ts",
    "work-dashboard-wire.ts",
    "evals-dashboard.ts",
    "evals-dashboard-view.ts",
    "history-pane.ts",
    "text-filter.ts",
    "wire-values.ts",
    "work-navigation.ts",
    "work-requests.ts",
    "analytics-data.ts",
    "analytics-requests.ts",
    "analytics-view.ts",
    "analytics.ts",
    "papercuts-pane.ts",
    "papercuts.ts",
    "work-pane.ts",
    "work-state.ts",
    "work-view.ts",
    "work.ts",
    "client.ts",
    "component.ts",
    "connection.ts",
    "display.ts",
    "domain.ts",
    "evals.ts",
    "evals-pane.ts",
    "evals-view.ts",
    "evals-state.ts",
    "evals-requests.ts",
    "memory-pane.ts",
    "memory-prompts.ts",
    "memory.ts",
    "navigation.ts",
    "polling.ts",
    "sos-pane.ts",
    "sos.ts",
    "theme.ts",
    "usage-pane.ts",
    "usage.ts",
];
