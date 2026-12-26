// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
// @feature persistence
// @spec docs/features/persistence.md
// @entrypoint Store::invite_runner
// @entrypoint Store::check_runner_project
mod advertisements;
mod drain;
pub(super) use advertisements::observe_offer;
mod inventory;
pub(super) use drain::draining_since;
pub(super) use inventory::{record_contact, runner_group};

use super::{
    backend::DbConnection,
    runner_renewal::Renewal,
    schema::{
        execution_runner_certificates as certificates, execution_runner_invites as invites,
        execution_runner_projects as projects, execution_runners as runners,
    },
    transaction::{transaction, TransactionMode},
    Store,
};
use crate::runner_identity::{
    invitation_digest, RunnerAuthority, RunnerCertificateFingerprint, RunnerCredential,
    RunnerInvitation, RunnerScope, INVITATION_LIFETIME,
};
use anyhow::{ensure, Context, Result};
use chrono::{DateTime, SecondsFormat, Utc};
use diesel::{dsl::exists, prelude::*};
use sha2::{Digest, Sha256};
use uuid::Uuid;

impl Store {
    pub fn invite_runner(
        &mut self,
        scope: &RunnerScope,
        expires_at: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Result<RunnerInvitation> {
        scope.validate()?;
        ensure!(
            expires_at > now && expires_at <= now + INVITATION_LIFETIME,
            "invalid runner invitation lifetime"
        );
        let invite = RunnerInvitation::new(expires_at);
        transaction(
            &mut self.connection,
            TransactionMode::Immediate,
            |connection| register_invitation(connection, &invite, scope, &stamp(now)),
        )?;
        Ok(invite)
    }

    pub fn enroll_runner(
        &mut self,
        authority: &RunnerAuthority,
        token: &str,
        csr: &str,
        now: DateTime<Utc>,
    ) -> Result<RunnerCredential> {
        let digest = invitation_digest(token)?;
        self.exchange_runner_credential(authority, CredentialGrant::Invitation(&digest), csr, now)
    }

    pub fn rotate_runner_certificate(
        &mut self,
        authority: &RunnerAuthority,
        authenticated_peer: &RunnerCertificateFingerprint,
        csr: &str,
        now: DateTime<Utc>,
    ) -> Result<RunnerCredential> {
        ensure!(
            csr.len() <= crate::runner_identity::MAX_PEM_BYTES,
            "runner request exceeds its byte limit"
        );
        self.exchange_runner_credential(
            authority,
            CredentialGrant::Certificate(Renewal {
                previous: authenticated_peer,
                request_digest: format!("{:x}", Sha256::digest(csr.as_bytes())),
            }),
            csr,
            now,
        )
    }

    fn exchange_runner_credential(
        &mut self,
        authority: &RunnerAuthority,
        grant: CredentialGrant<'_>,
        csr: &str,
        now: DateTime<Utc>,
    ) -> Result<RunnerCredential> {
        let instant = stamp(now);
        if let Some(issued) = grant.replay(&mut self.connection, &instant)? {
            return Ok(issued);
        }
        let runner = grant.runner(&mut self.connection, &instant)?;
        let (credential, fingerprint) = authority.issue(runner, csr, now)?;
        transaction(
            &mut self.connection,
            TransactionMode::Immediate,
            |connection| finish_exchange(connection, &grant, &instant, credential, &fingerprint),
        )
    }

    /// Check the recorded scope of a certificate already authenticated by the transport.
    pub fn check_runner_project(
        &mut self,
        authenticated_peer: &RunnerCertificateFingerprint,
        project: &str,
        now: DateTime<Utc>,
    ) -> Result<Uuid> {
        check_project(&mut self.connection, authenticated_peer, project, now)
    }

    pub fn revoke_runner(&mut self, runner_id: Uuid, now: DateTime<Utc>) -> Result<()> {
        let id = runner_id.to_string();
        transaction(
            &mut self.connection,
            TransactionMode::Immediate,
            |connection| {
                let current = runners::table
                    .find(&id)
                    .select(runners::revoked_at)
                    .first::<Option<String>>(connection)?;
                if current.is_none() {
                    diesel::update(runners::table.find(&id))
                        .set(runners::revoked_at.eq(stamp(now)))
                        .execute(connection)?;
                }
                Ok(())
            },
        )
    }
}

fn finish_exchange(
    connection: &mut DbConnection,
    grant: &CredentialGrant<'_>,
    instant: &str,
    credential: RunnerCredential,
    fingerprint: &RunnerCertificateFingerprint,
) -> Result<RunnerCredential> {
    if let Some(issued) = grant.replay(connection, instant)? {
        return Ok(issued);
    }
    grant.consume(connection, instant, credential.runner_id)?;
    register_certificate(connection, &credential, fingerprint, instant)?;
    grant.record(connection, fingerprint, &credential)?;
    Ok(credential)
}

pub(super) fn check_project(
    connection: &mut DbConnection,
    peer: &RunnerCertificateFingerprint,
    project: &str,
    now: DateTime<Utc>,
) -> Result<Uuid> {
    let runner: String = active_certificate(peer.as_str(), &stamp(now))
        .inner_join(projects::table.on(projects::runner_id.eq(runners::id)))
        .filter(projects::project_id.eq(project))
        .select(runners::id)
        .first(connection)
        .optional()?
        .context("runner credential or project scope unavailable")?;
    Ok(runner.parse()?)
}

enum CredentialGrant<'a> {
    Invitation(&'a str),
    Certificate(Renewal<'a>),
}

impl CredentialGrant<'_> {
    fn runner(&self, connection: &mut DbConnection, instant: &str) -> Result<Uuid> {
        match self {
            Self::Invitation(digest) => invited_runner(connection, digest, instant),
            Self::Certificate(renewal) => current_runner(connection, renewal.previous, instant),
        }
    }

    fn consume(&self, connection: &mut DbConnection, instant: &str, expected: Uuid) -> Result<()> {
        ensure!(
            self.runner(connection, instant)? == expected,
            "runner credential grant unavailable"
        );
        match self {
            Self::Invitation(digest) => diesel::update(invites::table.find(digest))
                .set(invites::consumed_at.eq(instant))
                .execute(connection)?,
            Self::Certificate(renewal) => {
                diesel::update(certificates::table.find(renewal.previous.as_str()))
                    .set(certificates::retired_at.eq(instant))
                    .execute(connection)?
            }
        };
        Ok(())
    }

    fn replay(
        &self,
        connection: &mut DbConnection,
        instant: &str,
    ) -> Result<Option<RunnerCredential>> {
        match self {
            Self::Invitation(_) => Ok(None),
            Self::Certificate(renewal) => renewal.replay(connection, instant),
        }
    }

    fn record(
        &self,
        connection: &mut DbConnection,
        fingerprint: &RunnerCertificateFingerprint,
        credential: &RunnerCredential,
    ) -> Result<()> {
        match self {
            Self::Invitation(_) => Ok(()),
            Self::Certificate(renewal) => renewal.record(connection, fingerprint, credential),
        }
    }
}

fn register_invitation(
    connection: &mut DbConnection,
    invite: &RunnerInvitation,
    scope: &RunnerScope,
    instant: &str,
) -> Result<()> {
    let id = invite.runner_id.to_string();
    diesel::insert_into(runners::table)
        .values((
            runners::id.eq(&id),
            runners::name.eq(&scope.name),
            runners::runner_group.eq(&scope.group),
            runners::created_at.eq(instant),
        ))
        .execute(connection)?;
    let grants: Vec<_> = scope
        .projects
        .iter()
        .map(|project| {
            (
                projects::runner_id.eq(&id),
                projects::project_id.eq(project),
            )
        })
        .collect();
    diesel::insert_into(projects::table)
        .values(&grants)
        .execute(connection)?;
    diesel::insert_into(invites::table)
        .values((
            invites::digest.eq(invitation_digest(invite.token())?),
            invites::runner_id.eq(&id),
            invites::expires_at.eq(stamp(invite.expires_at)),
        ))
        .execute(connection)?;
    Ok(())
}

fn invited_runner(connection: &mut DbConnection, digest: &str, instant: &str) -> Result<Uuid> {
    let id: String = invites::table
        .inner_join(runners::table)
        .filter(invites::digest.eq(digest))
        .filter(invites::consumed_at.is_null())
        .filter(invites::expires_at.gt(instant))
        .filter(runners::revoked_at.is_null())
        .select(runners::id)
        .first(connection)
        .optional()?
        .context("runner invitation unavailable")?;
    Ok(id.parse()?)
}

fn register_certificate(
    connection: &mut DbConnection,
    credential: &RunnerCredential,
    fingerprint: &RunnerCertificateFingerprint,
    instant: &str,
) -> Result<()> {
    diesel::insert_into(certificates::table)
        .values((
            certificates::fingerprint.eq(fingerprint.as_str()),
            certificates::runner_id.eq(credential.runner_id.to_string()),
            certificates::issued_at.eq(instant),
            certificates::expires_at.eq(stamp(credential.expires_at)),
        ))
        .execute(connection)?;
    Ok(())
}

#[diesel::dsl::auto_type]
pub(super) fn active_certificate<'a>(fingerprint: &'a str, instant: &'a str) -> _ {
    certificates::table
        .inner_join(runners::table)
        .filter(certificates::fingerprint.eq(fingerprint))
        .filter(certificates::retired_at.is_null())
        .filter(certificates::issued_at.le(instant))
        .filter(certificates::expires_at.gt(instant))
        .filter(runners::revoked_at.is_null())
}

fn current_runner(
    connection: &mut DbConnection,
    peer: &RunnerCertificateFingerprint,
    instant: &str,
) -> Result<Uuid> {
    let id: String = active_certificate(peer.as_str(), instant)
        .select(runners::id)
        .first(connection)
        .optional()?
        .context("runner credential unavailable")?;
    Ok(id.parse()?)
}

pub(super) fn stamp(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::Nanos, true)
}

pub(super) fn has_runner_identity_state(connection: &mut DbConnection) -> QueryResult<bool> {
    diesel::select(exists(runners::table.select(runners::id))).get_result(connection)
}
