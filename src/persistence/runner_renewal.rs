// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
// @feature persistence
// @spec docs/features/persistence.md
use super::{
    backend::DbConnection,
    runner_identity::active_certificate,
    schema::{
        execution_runner_certificates as certificates, execution_runner_renewals as renewals,
        execution_runners as runners,
    },
};
use crate::runner_identity::{RunnerCertificateFingerprint, RunnerCredential};
use anyhow::{ensure, Result};
use diesel::prelude::*;

pub(super) struct Renewal<'a> {
    pub(super) previous: &'a RunnerCertificateFingerprint,
    pub(super) request_digest: String,
}

impl Renewal<'_> {
    pub(super) fn replay(
        &self,
        connection: &mut DbConnection,
        instant: &str,
    ) -> Result<Option<RunnerCredential>> {
        let receipt: Option<(String, String, String)> = renewals::table
            .find(self.previous.as_str())
            .select((
                renewals::fingerprint,
                renewals::request_digest,
                renewals::public_certificate,
            ))
            .first(connection)
            .optional()?;
        let Some((fingerprint, digest, certificate)) = receipt else {
            return Ok(None);
        };
        ensure!(
            digest == self.request_digest,
            "runner renewal request differs from the recorded request"
        );
        // Only a still-valid original TLS credential may recover the response.
        let previous_expiry: String = certificates::table
            .find(self.previous.as_str())
            .select(certificates::expires_at)
            .first(connection)?;
        ensure!(
            previous_expiry.as_str() > instant,
            "original runner credential has expired"
        );
        replacement(connection, &fingerprint, certificate, instant).map(Some)
    }

    pub(super) fn record(
        &self,
        connection: &mut DbConnection,
        fingerprint: &RunnerCertificateFingerprint,
        credential: &RunnerCredential,
    ) -> Result<()> {
        diesel::insert_into(renewals::table)
            .values((
                renewals::previous_fingerprint.eq(self.previous.as_str()),
                renewals::fingerprint.eq(fingerprint.as_str()),
                renewals::request_digest.eq(&self.request_digest),
                renewals::public_certificate.eq(&credential.certificate),
            ))
            .execute(connection)?;
        Ok(())
    }
}

fn replacement(
    connection: &mut DbConnection,
    fingerprint: &str,
    certificate: String,
    instant: &str,
) -> Result<RunnerCredential> {
    let (runner_id, expires_at): (String, String) = active_certificate(fingerprint, instant)
        .select((runners::id, certificates::expires_at))
        .first(connection)?;
    Ok(RunnerCredential {
        runner_id: runner_id.parse()?,
        certificate,
        expires_at: expires_at.parse()?,
    })
}
