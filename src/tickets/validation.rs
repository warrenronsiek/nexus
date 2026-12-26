// @feature tickets
// @spec docs/features/tickets.md

use super::{TicketAction, TicketEntryKind, TicketFeature, TicketLinkTarget, TicketRejection};
use std::collections::HashSet;

pub(crate) const MAX_LINKS: usize = 12;
pub(crate) const MAX_FEATURES: usize = 32;
const MAX_BODY_BYTES: usize = 8 * 1024;

type Result<T> = std::result::Result<T, TicketRejection>;

fn invalid(description: impl Into<String>) -> TicketRejection {
    TicketRejection::Invalid(description.into())
}

fn text(value: &str, label: &str, max: usize, multiline: bool) -> Result<()> {
    if value.trim().is_empty()
        || value.len() > max
        || value
            .chars()
            .any(|c| c.is_control() && !(multiline && matches!(c, '\n' | '\r' | '\t')))
    {
        return Err(invalid(format!(
            "invalid {label}: expected 1–{max} bytes of text"
        )));
    }
    Ok(())
}

fn id(value: &str) -> Result<()> {
    text(value, "ticket identity", 512, false)
}

fn body(value: &str) -> Result<()> {
    text(value, "ticket content", MAX_BODY_BYTES, true)
}

impl TicketAction {
    pub(crate) fn validate(&self) -> Result<()> {
        match self {
            Self::Create {
                key,
                title,
                summary,
                assignment,
                features,
                links,
            } => validate_request(key, title, summary, assignment.as_deref())
                .and_then(|()| validate_features(features))
                .and_then(|()| targets(links)),
            Self::SetPlan {
                ticket_id,
                key,
                body: content,
            } => validate_entry(ticket_id, key, content),
            Self::Comment {
                ticket_id,
                key,
                body: content,
                kind,
                links,
            } => validate_comment(ticket_id, key, content, *kind, links),
            Self::Tag { ticket_id, feature } => id(ticket_id).and_then(|()| feature.validate()),
            Self::Link {
                ticket_id,
                entry_id,
                target,
            } => validate_source(ticket_id, entry_id.as_deref()).and_then(|()| target.validate()),
            Self::Get {
                ticket_id,
                entry_id,
                ..
            } => validate_source(ticket_id, entry_id.as_deref()),
            Self::Search {
                query,
                feature,
                target,
                ..
            } => validate_search(query.as_deref(), feature.as_ref(), target.as_ref()),
            Self::Backlinks { target, .. } => target.validate(),
        }
    }
}

fn validate_request(key: &str, title: &str, summary: &str, assignment: Option<&str>) -> Result<()> {
    id(key)?;
    text(title, "ticket title", 256, false)?;
    body(summary)?;
    assignment.into_iter().try_for_each(id)
}

fn validate_features(features: &[TicketFeature]) -> Result<()> {
    if features.len() > MAX_FEATURES {
        return Err(invalid("too many ticket features"));
    }
    features.iter().try_for_each(TicketFeature::validate)
}

fn validate_source(ticket_id: &str, entry_id: Option<&str>) -> Result<()> {
    id(ticket_id)?;
    entry_id.into_iter().try_for_each(id)
}

fn validate_entry(ticket_id: &str, key: &str, content: &str) -> Result<()> {
    id(ticket_id)?;
    id(key)?;
    body(content)
}

fn validate_comment(
    ticket_id: &str,
    key: &str,
    content: &str,
    kind: Option<TicketEntryKind>,
    links: &[TicketLinkTarget],
) -> Result<()> {
    if kind == Some(TicketEntryKind::Plan) {
        return Err(invalid("use set_plan to record a plan"));
    }
    validate_entry(ticket_id, key, content)?;
    targets(links)
}

fn validate_search(
    query: Option<&str>,
    feature: Option<&TicketFeature>,
    target: Option<&TicketLinkTarget>,
) -> Result<()> {
    query
        .into_iter()
        .try_for_each(|query| text(query, "ticket search query", 512, false))?;
    feature.into_iter().try_for_each(TicketFeature::validate)?;
    target.into_iter().try_for_each(TicketLinkTarget::validate)
}

impl TicketFeature {
    fn validate(&self) -> Result<()> {
        text(&self.repository, "feature repository", 512, false)?;
        text(&self.key, "feature key", 256, false)
    }
}

impl TicketLinkTarget {
    fn validate(&self) -> Result<()> {
        match self {
            Self::SosReport { id: key }
            | Self::SosIssue { id: key }
            | Self::CodeConcern { id: key }
            | Self::Papercut { id: key }
            | Self::AuditRun { id: key }
            | Self::Eval { id: key }
            | Self::Ticket { id: key } => id(key),
            Self::ExecutionRun { id } if id.is_nil() => {
                Err(invalid("execution run ID is required"))
            }
            Self::ExecutionRun { .. } => Ok(()),
            Self::Work { subject } => id(subject.id()),
            Self::Delivery { subject } => id(&subject.id),
            Self::Trace { reference } => reference
                .validate()
                .map_err(|error| invalid(error.to_string())),
            Self::ExternalIssue {
                provider,
                repository,
                id: key,
                url,
            }
            | Self::ExternalPullRequest {
                provider,
                repository,
                id: key,
                url,
            } => validate_external(provider, repository, key, url.as_deref()),
        }
    }
}

fn validate_external(provider: &str, repository: &str, key: &str, url: Option<&str>) -> Result<()> {
    text(provider, "external provider", 128, false)?;
    text(repository, "external repository", 512, false)?;
    id(key)?;
    url.into_iter().try_for_each(validate_external_url)
}

fn validate_external_url(url: &str) -> Result<()> {
    text(url, "external link URL", 1024, false)?;
    let parsed = reqwest::Url::parse(url)
        .map_err(|_| invalid("external link URL must be an absolute HTTP(S) URL"))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(invalid("external link URL must be an absolute HTTP(S) URL"));
    }
    Ok(())
}

fn targets(links: &[TicketLinkTarget]) -> Result<()> {
    if links.len() > MAX_LINKS {
        return Err(invalid("too many links for a ticket or entry"));
    }
    let mut keys = HashSet::new();
    links.iter().try_for_each(|target| {
        target.validate()?;
        if !keys.insert(target.key()) {
            return Err(invalid("duplicate ticket link target"));
        }
        Ok(())
    })
}
