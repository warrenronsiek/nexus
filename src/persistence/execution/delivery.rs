// @feature execution
// @spec docs/features/execution.md
// @feature delivery-coordination
// @spec docs/features/delivery-coordination.md
// @feature persistence
// @spec docs/features/persistence.md
use super::{runs, timestamp, DbConnection};
use crate::{
    delivery::{DeliveryKind, DeliverySubject},
    execution::ExecutionDeliveryEvidence,
    persistence::{
        schema::{delivery_records as records, execution_delivery_links as links},
        Store,
    },
};
use anyhow::{ensure, Context, Result};
use chrono::{DateTime, Utc};
use diesel::{dsl::exists, prelude::*};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const MAX_LINKS_PER_RUN: i64 = 12;

#[derive(Deserialize, Insertable, Queryable, Selectable, Serialize)]
#[diesel(table_name = links)]
pub(in crate::persistence) struct DeliveryLinkRow {
    project_id: String,
    run_id: String,
    delivery_kind: String,
    delivery_id: String,
    linked_at: String,
}

impl Store {
    pub fn link_execution_delivery(
        &mut self,
        project: &str,
        run: Uuid,
        subject: &DeliverySubject,
        now: DateTime<Utc>,
    ) -> Result<ExecutionDeliveryEvidence> {
        validate_subject(subject)?;
        let run = run.to_string();
        self.write_execution(|connection| link(connection, project, &run, subject, now))
    }

    pub(super) fn execution_delivery_evidence(
        &mut self,
        project: &str,
        run: Uuid,
    ) -> Result<Vec<ExecutionDeliveryEvidence>> {
        let connection = &mut self.connection;
        let rows = links::table
            .left_join(
                records::table.on(links::project_id
                    .eq(records::project_id)
                    .and(links::delivery_kind.eq(records::kind))
                    .and(links::delivery_id.eq(records::id))),
            )
            .filter(links::project_id.eq(project))
            .filter(links::run_id.eq(run.to_string()))
            .order((links::linked_at, links::delivery_kind, links::delivery_id))
            .limit(MAX_LINKS_PER_RUN)
            .select((DeliveryLinkRow::as_select(), records::state.nullable()))
            .load::<(DeliveryLinkRow, Option<String>)>(connection)?;
        rows.into_iter()
            .map(|(row, state)| row.evidence(state))
            .collect()
    }
}

fn validate_subject(subject: &DeliverySubject) -> Result<()> {
    ensure!(
        matches!(
            subject.kind,
            DeliveryKind::PullRequest | DeliveryKind::Rollout | DeliveryKind::Deployment
        ),
        "execution delivery evidence requires a pull request, rollout, or deployment"
    );
    ensure!(
        !subject.id.is_empty() && subject.id.len() <= 512,
        "invalid delivery evidence ID"
    );
    Ok(())
}

fn link(
    connection: &mut DbConnection,
    project: &str,
    run: &str,
    subject: &DeliverySubject,
    now: DateTime<Utc>,
) -> Result<ExecutionDeliveryEvidence> {
    let kind = subject.kind.as_str();
    let state: String = records::table
        .find((project, kind, &subject.id))
        .select(records::state)
        .first(connection)
        .optional()?
        .context("no delivery record in the selected project")?;
    let key = (project, run, kind, &subject.id);
    let known = links::table
        .find(key)
        .select(DeliveryLinkRow::as_select())
        .first(connection)
        .optional()?;
    let row = match known {
        Some(row) => row,
        None => save_new_link(connection, project, run, subject, now)?,
    };
    row.evidence(Some(state))
}

fn save_new_link(
    connection: &mut DbConnection,
    project: &str,
    run: &str,
    subject: &DeliverySubject,
    now: DateTime<Utc>,
) -> Result<DeliveryLinkRow> {
    ensure!(
        diesel::select(exists(runs::table.find((project, run)))).get_result::<bool>(connection)?,
        "no execution run in the selected project"
    );
    let count = links::table
        .filter(links::project_id.eq(project))
        .filter(links::run_id.eq(run))
        .count()
        .get_result::<i64>(connection)?;
    ensure!(
        count < MAX_LINKS_PER_RUN,
        "run delivery evidence limit reached"
    );
    let row = DeliveryLinkRow {
        project_id: project.to_owned(),
        run_id: run.to_owned(),
        delivery_kind: subject.kind.as_str().into(),
        delivery_id: subject.id.clone(),
        linked_at: timestamp(now),
    };
    diesel::insert_into(links::table)
        .values(&row)
        .execute(connection)?;
    Ok(row)
}

impl DeliveryLinkRow {
    fn evidence(self, state: Option<String>) -> Result<ExecutionDeliveryEvidence> {
        let kind = match self.delivery_kind.as_str() {
            "pull_request" => DeliveryKind::PullRequest,
            "rollout" => DeliveryKind::Rollout,
            "deployment" => DeliveryKind::Deployment,
            _ => anyhow::bail!("unknown execution delivery evidence kind"),
        };
        Ok(ExecutionDeliveryEvidence {
            subject: DeliverySubject {
                kind,
                id: self.delivery_id,
            },
            current_state: state,
            linked_at: self.linked_at.parse()?,
        })
    }
}
