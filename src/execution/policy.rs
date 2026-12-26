// @feature execution
// @spec docs/features/execution.md
// @entrypoint check_assignment
// @boundary execution-assignment: bounded typed envelope with schema-validated input values.
use super::{ManifestSummary, PolicySnapshot};
use crate::{
    automation_input::{validate_schema, MAX_EVENT_BYTES},
    config::read_bounded_config_file,
    private_state,
};
use anyhow::{ensure, Context, Result};
use chrono::{DateTime, TimeDelta, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use uuid::Uuid;

const POLICY_FILE: &str = "policy.json";
pub(super) const LOCK_FILE: &str = ".policy-lock";
const MAX_SNAPSHOT_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Assignment {
    #[schemars(with = "String")]
    pub(crate) attempt_id: Uuid,
    #[schemars(with = "String")]
    pub(crate) job_id: Uuid,
    pub(crate) runner: String,
    pub(crate) project: String,
    pub(crate) project_id: String,
    pub(crate) capability: String,
    pub(crate) policy_revision: String,
    pub(crate) source: String,
    pub(crate) deadline: DateTime<Utc>,
    pub(crate) inputs: Value,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Decision {
    ApprovalRequired,
    Approved,
}

#[derive(Serialize)]
pub struct AssignmentReview {
    decision: Decision,
    digest: String,
    assignment: Assignment,
    #[serde(skip_serializing_if = "Option::is_none")]
    provider_egress: Option<ProviderReview>,
}

#[derive(Serialize)]
struct ProviderReview {
    provider: super::Provider,
    model: String,
    request_limit: u8,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ApprovalReceipt {
    digest: String,
    approved_at: DateTime<Utc>,
    operator_uid: u32,
}

pub fn install_policy(directory: &Path, path: &Path) -> Result<ManifestSummary> {
    let snapshot = PolicySnapshot::load(path)?;
    private_state::directory_at(directory)?;
    let _lock = private_state::lock_file(directory, LOCK_FILE)?;
    private_state::write(
        &directory.join(POLICY_FILE),
        &serde_json::to_vec(&snapshot)?,
    )?;
    snapshot.summary()
}

pub fn check_assignment(directory: &Path, input: &Path) -> Result<AssignmentReview> {
    let mut review = review(directory, input)?;
    if read_approval(directory, review.assignment.attempt_id)?
        .is_some_and(|receipt| receipt.digest == review.digest)
    {
        review.decision = Decision::Approved;
    }
    Ok(review)
}

pub fn approve_assignment(directory: &Path, input: &Path) -> Result<AssignmentReview> {
    private_state::check_directory(directory)?;
    let _lock = private_state::lock_file(directory, LOCK_FILE)?;
    let mut review = review(directory, input)?;
    match read_approval(directory, review.assignment.attempt_id)? {
        Some(receipt) => ensure!(
            receipt.digest == review.digest,
            "attempt already has a different approval"
        ),
        None => record_approval(directory, &review)?,
    }
    review.decision = Decision::Approved;
    Ok(review)
}

fn review(directory: &Path, input: &Path) -> Result<AssignmentReview> {
    let request = read_bounded_config_file(input, MAX_EVENT_BYTES)?;
    let assignment: Assignment = serde_json::from_str(&request).context("parse assignment")?;
    let snapshot = read_policy(directory)?;
    snapshot.check(&assignment, Utc::now())?;
    let digest = assignment.digest()?;
    let provider_egress = provider_review(&snapshot, &assignment);
    Ok(AssignmentReview {
        decision: Decision::ApprovalRequired,
        digest,
        assignment,
        provider_egress,
    })
}

fn provider_review(snapshot: &PolicySnapshot, assignment: &Assignment) -> Option<ProviderReview> {
    let capability = snapshot.manifest.capabilities.get(&assignment.capability)?;
    let (provider, egress) = snapshot.manifest.egress_for(capability)?;
    Some(ProviderReview {
        provider,
        model: egress.model.clone(),
        request_limit: egress.request_limit,
    })
}

pub(super) fn read_policy(directory: &Path) -> Result<PolicySnapshot> {
    private_state::check_directory(directory)?;
    let bytes = private_state::read(&directory.join(POLICY_FILE), MAX_SNAPSHOT_BYTES)?
        .context("no installed execution policy")?;
    serde_json::from_slice(&bytes).context("decode installed execution policy")
}

pub(super) fn approved_digest(directory: &Path, assignment: &Assignment) -> Result<String> {
    let digest = assignment.digest()?;
    let receipt = read_approval(directory, assignment.attempt_id)?
        .context("assignment requires local approval")?;
    ensure!(
        receipt.digest == digest,
        "approval does not match the current assignment"
    );
    Ok(digest)
}

#[cfg(feature = "sqlite")]
pub(super) fn has_approval(directory: &Path, assignment: &Assignment) -> Result<bool> {
    let digest = assignment.digest()?;
    Ok(read_approval(directory, assignment.attempt_id)?
        .is_some_and(|receipt| receipt.digest == digest))
}

fn record_approval(directory: &Path, review: &AssignmentReview) -> Result<()> {
    let receipt = ApprovalReceipt {
        digest: review.digest.clone(),
        approved_at: Utc::now(),
        // The effective user owns the private policy directory.
        operator_uid: unsafe { libc::geteuid() },
    };
    let bytes = serde_json::to_vec(&receipt)?;
    private_state::write(
        &approval_path(directory, review.assignment.attempt_id),
        &bytes,
    )
}

fn read_approval(directory: &Path, attempt_id: Uuid) -> Result<Option<ApprovalReceipt>> {
    private_state::read(&approval_path(directory, attempt_id), 4096)?
        .map(|bytes| serde_json::from_slice(&bytes).context("decode approval receipt"))
        .transpose()
}

fn approval_path(directory: &Path, attempt_id: Uuid) -> PathBuf {
    directory.join(format!("approval-{attempt_id}.json"))
}

impl Assignment {
    pub(super) fn digest(&self) -> Result<String> {
        let mut digest = blake3::Hasher::new();
        digest.update(b"nexus-execution-assignment-v1\0");
        digest.update(&serde_json::to_vec(self)?);
        Ok(digest.finalize().to_hex().to_string())
    }
}

impl PolicySnapshot {
    pub(super) fn check(&self, assignment: &Assignment, now: DateTime<Utc>) -> Result<()> {
        self.check_identity(assignment, now)?;
        self.check_inputs(
            &assignment.capability,
            &assignment.project,
            &assignment.source,
            &assignment.inputs,
        )
    }

    fn check_inputs(&self, name: &str, project: &str, source: &str, inputs: &Value) -> Result<()> {
        let capability = self.capability_for(name, project, source)?;
        let schema = self
            .assets
            .get(&capability.input_schema)
            .context("missing pinned input schema")?;
        let validator = validate_schema(schema)?;
        if let Err(error) = validator.validate(inputs) {
            anyhow::bail!(
                "assignment inputs do not match the capability schema at {}",
                error.instance_path
            );
        }
        Ok(())
    }

    fn capability_for(
        &self,
        name: &str,
        project: &str,
        source: &str,
    ) -> Result<&super::Capability> {
        let capability = self
            .manifest
            .capabilities
            .get(name)
            .context("unknown local capability")?;
        ensure!(
            capability.projects.iter().any(|alias| alias == project)
                && capability
                    .source_allowlist
                    .iter()
                    .any(|allowed| allowed == source),
            "assignment project or source is outside capability scope"
        );
        Ok(capability)
    }

    fn check_identity(&self, assignment: &Assignment, now: DateTime<Utc>) -> Result<()> {
        let runner = &self.manifest.runner;
        let machine = runner
            .machine_id
            .map(crate::runner_identity::machine_runner);
        let expected = machine.as_deref().unwrap_or(&runner.name);
        ensure!(
            runner.enabled && assignment.runner == expected,
            "runner is disabled or mismatched"
        );
        ensure!(
            assignment.policy_revision == self.revision()?,
            "assignment policy revision mismatch"
        );
        ensure!(
            !assignment.job_id.is_nil()
                && !assignment.attempt_id.is_nil()
                && assignment.deadline > now
                && assignment.deadline <= now + TimeDelta::days(7),
            "invalid assignment identity or deadline"
        );
        let project = self
            .manifest
            .projects
            .get(&assignment.project)
            .context("unknown local project alias")?;
        ensure!(
            project.project_id == assignment.project_id,
            "assignment canonical project mismatch"
        );
        Ok(())
    }
}

pub(crate) struct LocalPolicyRoutes {
    snapshot: PolicySnapshot,
    revision: String,
}

impl LocalPolicyRoutes {
    pub(crate) fn read(directory: &Path) -> Result<Self> {
        let snapshot = read_policy(directory)?;
        ensure!(
            snapshot.manifest.runner.enabled,
            "local execution policy is disabled"
        );
        let revision = snapshot.revision()?;
        Ok(Self { snapshot, revision })
    }

    pub(crate) fn bind(&self, source: &str, capability: &str, project: &str) -> Result<&str> {
        self.snapshot.capability_for(capability, project, source)?;
        self.project_id(project)
    }

    pub(crate) fn project_id(&self, project: &str) -> Result<&str> {
        self.snapshot
            .manifest
            .projects
            .get(project)
            .map(|binding| binding.project_id.as_str())
            .context("unknown local project alias")
    }

    pub(crate) fn revision(&self) -> &str {
        &self.revision
    }

    pub(crate) fn requires_approval(
        &self,
        source: &str,
        capability: &str,
        project: &str,
    ) -> Result<()> {
        let capability = self.snapshot.capability_for(capability, project, source)?;
        ensure!(
            matches!(capability.approval, super::Approval::Required),
            "webhook capabilities require local approval"
        );
        Ok(())
    }

    pub(crate) fn check_routed_inputs(
        &self,
        source: &str,
        action: &super::QueueAction,
    ) -> Result<String> {
        let project = self.bind(source, &action.capability, &action.project)?;
        if action.result_mapping.is_none() {
            self.snapshot.check_inputs(
                &action.capability,
                &action.project,
                source,
                &action.inputs,
            )?;
        }
        Ok(project.to_owned())
    }

    pub(crate) fn previous_result_mapping(
        &self,
        source: &str,
        previous: (&str, &str),
        target: (&str, &str),
        fields: std::collections::BTreeMap<String, String>,
    ) -> Result<super::ResultInputMapping> {
        let producer = self
            .snapshot
            .capability_for(previous.0, previous.1, source)?;
        ensure!(
            producer.result_schema.is_some(),
            "previous capability needs a declared result schema"
        );
        let consumer = self.snapshot.capability_for(target.0, target.1, source)?;
        let schema = self
            .snapshot
            .assets
            .get(&consumer.input_schema)
            .context("missing pinned input schema")?;
        Ok(super::ResultInputMapping::new(fields, schema.clone()))
    }
}
