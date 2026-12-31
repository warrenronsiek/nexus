// @feature persistence
// @feature work-history
// @feature hooks
// @spec docs/features/persistence.md
// @spec docs/features/work-history.md
// @spec docs/features/hooks.md
use super::{corrections, projection, timing};
use crate::hooks::{DomainEvent, DomainFact};
use crate::persistence::{backend::DbConnection, hooks, schema::work_observations};
use crate::work_history::*;
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use diesel::{dsl::exists, prelude::*};
use std::collections::HashSet;

struct WorkSubscriptions {
    observed: bool,
    finished: bool,
    started: bool,
}

impl WorkSubscriptions {
    fn read(connection: &mut DbConnection, project: &str) -> Result<Self> {
        Ok(Self {
            observed: hooks::listening(connection, project, DomainEvent::WorkObserved)?,
            finished: hooks::listening(connection, project, DomainEvent::WorkFinished)?,
            started: hooks::listening(connection, project, DomainEvent::WorkStarted)?,
        })
    }
}

pub(super) fn publish_batch(
    connection: &mut DbConnection,
    project: &str,
    inserted: &[&WorkObservationInput],
) -> Result<()> {
    let subscriptions = WorkSubscriptions::read(connection, project)?;
    let mut checked = HashSet::new();
    for &input in inserted {
        let subject = &input.subject;
        if subscriptions.observed {
            let state = format!("{}.{}", subject.scope(), input.body.family());
            hooks::publish_subscribed(
                connection,
                project,
                fact(input, DomainEvent::WorkObserved, &state),
            )?;
        }
        if let (true, WorkEvent::Finished { outcome, .. }) = (subscriptions.finished, &input.body) {
            publish_finish(connection, project, input, *outcome)?;
        }
        if subscriptions.started
            && matches!(subject, WorkSubject::Activity { .. })
            && matches!(
                input.body,
                WorkEvent::ActivityDeclared { .. } | WorkEvent::Started
            )
            && checked.insert(subject)
        {
            publish_start(connection, project, subject, inserted)?;
        }
    }
    Ok(())
}

fn publish_finish(
    connection: &mut DbConnection,
    project: &str,
    input: &WorkObservationInput,
    outcome: WorkOutcome,
) -> Result<()> {
    let value = serde_json::to_value(outcome)?;
    let state = value.as_str().context("work outcome must be a string")?;
    hooks::publish_subscribed(
        connection,
        project,
        fact(input, DomainEvent::WorkFinished, state),
    )
}

fn fact(input: &WorkObservationInput, event: DomainEvent, state: &str) -> DomainFact {
    DomainFact::new(event, input.subject.id())
        .record(&input.id)
        .state(state)
        .at(input.occurred_at)
}

fn publish_start(
    connection: &mut DbConnection,
    project: &str,
    subject: &WorkSubject,
    inserted: &[&WorkObservationInput],
) -> Result<()> {
    let Some(start) = activity_start(connection, project, subject)? else {
        return Ok(());
    };
    // The declaration and start can be delivered in either order. A late declaration
    // qualifies the original boundary without substituting its own receipt time.
    if inserted
        .iter()
        .any(|input| input.id == start.record || input.id == start.declaration)
    {
        hooks::publish_subscribed(
            connection,
            project,
            DomainFact::new(DomainEvent::WorkStarted, subject.id())
                .record(&start.record)
                .state(&start.state)
                .at(start.time),
        )?;
    }
    Ok(())
}

struct ActivityStart {
    record: String,
    declaration: String,
    time: DateTime<Utc>,
    state: String,
    finished: bool,
    session: Option<WorkSubject>,
    host: Option<WorkSubject>,
}

fn activity_start(
    connection: &mut DbConnection,
    project: &str,
    subject: &WorkSubject,
) -> Result<Option<ActivityStart>> {
    let (observations, truncated) = projection::observed(connection, project, subject)?;
    if truncated {
        return Ok(None);
    }
    let mut diagnostics = corrections::Diagnostics::default();
    let active = corrections::effective(connection, project, &observations, &mut diagnostics)?;
    let mut summary = WorkSummary::unobserved(subject);
    timing::project_events(&mut summary, &active);
    if !diagnostics.conflicts.is_empty()
        || !diagnostics.gaps.is_empty()
        || !summary.conflicts.is_empty()
        || summary
            .gaps
            .iter()
            .any(|gap| gap == "queue_wall_clock_anomaly")
    {
        return Ok(None);
    }
    Ok(qualified_start(&active, &summary))
}

fn qualified_start(active: &[&WorkObservation], summary: &WorkSummary) -> Option<ActivityStart> {
    let start = active
        .iter()
        .find(|item| matches!(item.input.body, WorkEvent::Started))
        .filter(|item| item.source.is_none())?;
    let declaration = active
        .iter()
        .find(|item| matches!(item.input.body, WorkEvent::ActivityDeclared { .. }))?;
    let WorkEvent::ActivityDeclared {
        name,
        kind,
        work_session_id,
        context,
        ..
    } = &declaration.input.body
    else {
        return None;
    };
    let role = summary
        .context
        .labels
        .get("nexus.accounting.role")
        .map(String::as_str);
    let state = activity_kind(kind, name, role);
    let host =
        (kind == "tool" && declaration.input.producer.name == "nexus-companion").then(|| {
            WorkSubject::Activity {
                id: host_agent_identity(
                    &declaration.provenance.agent,
                    context
                        .host_session_id
                        .as_deref()
                        .unwrap_or(&declaration.provenance.session_id),
                ),
            }
        });
    Some(ActivityStart {
        record: start.input.id.clone(),
        declaration: declaration.input.id.clone(),
        time: start.input.occurred_at,
        state,
        finished: summary.finished_at.is_some(),
        session: work_session_id
            .clone()
            .map(|id| WorkSubject::Session { id }),
        host,
    })
}

fn activity_kind(kind: &str, name: &str, role: Option<&str>) -> String {
    if let Some(role @ ("wait" | "container")) = role {
        return role.into();
    }
    let kind = kind.to_ascii_lowercase();
    let shell = match kind.as_str() {
        "tool" => crate::analytics::capture::is_shell_tool(name),
        "command" | "script" | "execution" => {
            let command = name.rsplit('/').next().unwrap_or(name);
            let program = command.split('#').next().unwrap_or(command);
            crate::analytics::capture::is_shell_tool(program)
                || [".sh", ".bash", ".zsh", ".fish"]
                    .iter()
                    .any(|suffix| program.ends_with(suffix))
        }
        _ => crate::analytics::capture::is_shell_tool(&kind),
    };
    if shell {
        "shell".into()
    } else if crate::automation_input::valid_name(&kind) {
        kind
    } else {
        "activity".into()
    }
}

pub(in crate::persistence) fn activity_still_running(
    connection: &mut DbConnection,
    project: &str,
    subject: &str,
    started: DateTime<Utc>,
    state: &str,
) -> Result<bool> {
    let activity = WorkSubject::Activity { id: subject.into() };
    let Some(start) = activity_start(connection, project, &activity)? else {
        return Ok(false);
    };
    if start.finished || start.time != started || start.state != state {
        return Ok(false);
    }
    for boundary in start.session.iter().chain(start.host.iter()) {
        let ended = work_observations::table
            .filter(work_observations::project_id.eq(project))
            .filter(work_observations::subject_scope.eq(boundary.scope()))
            .filter(work_observations::subject_id.eq(boundary.id()))
            .filter(work_observations::kind.eq("finished"));
        if diesel::select(exists(ended)).get_result::<bool>(connection)? {
            return Ok(false);
        }
    }
    Ok(true)
}
