// @feature tickets
// @spec docs/features/tickets.md
// @entrypoint TicketCliCommand
// @boundary ticket-cli-json: decode bounded ticket actions and typed link targets from caller files.
use crate::history_client::HistoryClient;
use anyhow::{ensure, Context, Result};
use clap::{Args, Subcommand, ValueEnum};
use nexus::{
    coordination::api::ServiceRequest,
    runtime::work_capture::CaptureContext,
    tickets::{TicketAction, TicketEntryKind, TicketFeature},
    LoadedConfig,
};
use serde::de::DeserializeOwned;
use std::{
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
};

#[derive(Debug, Subcommand)]
pub(super) enum TicketCliCommand {
    /// Print the action schema without connecting to Nexus.
    Schema,
    /// Send one action from a JSON file or stdin (-).
    Request { file: PathBuf },
    /// Record a distinct assignment with a stable retry key.
    Create {
        #[arg(long)]
        key: String,
        #[arg(long)]
        title: String,
        #[arg(long)]
        summary: String,
        #[arg(long)]
        assignment: Option<String>,
    },
    /// Append a new plan revision.
    SetPlan {
        ticket_id: String,
        #[command(flatten)]
        entry: EntryArgs,
    },
    /// Append an ordinary comment, addendum, or resolution.
    Comment {
        ticket_id: String,
        #[command(flatten)]
        entry: EntryArgs,
        #[arg(long, value_enum)]
        kind: Option<CommentKind>,
    },
    /// Add a repository-qualified feature key.
    Tag {
        ticket_id: String,
        #[arg(long)]
        repository: String,
        #[arg(long)]
        feature: String,
    },
    /// Link the ticket or one entry to a record described by a JSON file or stdin (-).
    Link {
        ticket_id: String,
        target: PathBuf,
        #[arg(long)]
        entry: Option<String>,
    },
    /// Inspect a ticket and its timeline, optionally selecting an exact entry.
    Get {
        ticket_id: String,
        #[arg(long)]
        entry: Option<String>,
        #[command(flatten)]
        page: PageArgs,
    },
    /// Search all project ticket history.
    Search {
        query: Option<String>,
        #[arg(long, requires = "feature")]
        repository: Option<String>,
        #[arg(long, requires = "repository")]
        feature: Option<String>,
        #[arg(long)]
        target: Option<PathBuf>,
        #[command(flatten)]
        page: PageArgs,
    },
    /// Find ticket links to the typed target in a JSON file or stdin (-).
    Backlinks {
        target: PathBuf,
        #[command(flatten)]
        page: PageArgs,
    },
}

#[derive(Debug, Args)]
pub(super) struct EntryArgs {
    /// Reuse the key when retrying the same entry.
    #[arg(long)]
    key: String,
    #[arg(
        long,
        required_unless_present = "body_file",
        conflicts_with = "body_file"
    )]
    body: Option<String>,
    #[arg(long)]
    body_file: Option<PathBuf>,
}

impl EntryArgs {
    fn into_parts(self) -> Result<(String, String)> {
        let body = match self.body_file {
            Some(path) => String::from_utf8(read(&path)?).context("ticket body must be UTF-8")?,
            None => self.body.context("provide --body or --body-file")?,
        };
        Ok((self.key, body))
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(super) enum CommentKind {
    Comment,
    Addendum,
    Resolution,
}

impl From<CommentKind> for TicketEntryKind {
    fn from(kind: CommentKind) -> Self {
        match kind {
            CommentKind::Comment => Self::Comment,
            CommentKind::Addendum => Self::Addendum,
            CommentKind::Resolution => Self::Resolution,
        }
    }
}

#[derive(Debug, Args)]
pub(super) struct PageArgs {
    /// Cursor returned in next_cursor by the previous page.
    #[arg(long)]
    after: Option<String>,
    #[arg(long)]
    limit: Option<u32>,
}

impl TicketCliCommand {
    fn into_action(self) -> Result<TicketAction> {
        Ok(match self {
            Self::Schema => unreachable!("schema is printed before resolving configuration"),
            Self::Request { file } => read_json(&file)?,
            Self::Create {
                key,
                title,
                summary,
                assignment,
            } => TicketAction::Create {
                key,
                title,
                summary,
                assignment,
                features: Vec::new(),
                links: Vec::new(),
            },
            Self::SetPlan { ticket_id, entry } => {
                let (key, body) = entry.into_parts()?;
                TicketAction::SetPlan {
                    ticket_id,
                    key,
                    body,
                }
            }
            Self::Comment {
                ticket_id,
                entry,
                kind,
            } => {
                let (key, body) = entry.into_parts()?;
                TicketAction::Comment {
                    ticket_id,
                    key,
                    body,
                    kind: kind.map(Into::into),
                    links: Vec::new(),
                }
            }
            Self::Tag {
                ticket_id,
                repository,
                feature,
            } => TicketAction::Tag {
                ticket_id,
                feature: TicketFeature {
                    repository,
                    key: feature,
                },
            },
            Self::Link {
                ticket_id,
                target,
                entry,
            } => TicketAction::Link {
                ticket_id,
                entry_id: entry,
                target: read_json(&target)?,
            },
            command => return command.into_read(),
        })
    }

    fn into_read(self) -> Result<TicketAction> {
        Ok(match self {
            Self::Get {
                ticket_id,
                entry,
                page,
            } => TicketAction::Get {
                ticket_id,
                entry_id: entry,
                after: page.after,
                limit: page.limit,
            },
            Self::Search {
                query,
                repository,
                feature,
                target,
                page,
            } => TicketAction::Search {
                query,
                feature: repository
                    .zip(feature)
                    .map(|(repository, key)| TicketFeature { repository, key }),
                target: target.as_deref().map(read_json).transpose()?,
                after: page.after,
                limit: page.limit,
            },
            Self::Backlinks { target, page } => TicketAction::Backlinks {
                target: read_json(&target)?,
                after: page.after,
                limit: page.limit,
            },
            _ => unreachable!("ticket writes are handled before reads"),
        })
    }
}

pub(super) fn print_schema() -> Result<()> {
    println!(
        "{}",
        serde_json::to_string_pretty(&schemars::schema_for!(TicketAction))?
    );
    Ok(())
}

pub(super) async fn run(
    command: TicketCliCommand,
    root: &Path,
    loaded: &LoadedConfig,
    config: Option<&Path>,
) -> Result<()> {
    let context = CaptureContext::from_environment(root)
        .with_active_host(loaded)
        .hook;
    let client = HistoryClient::new(loaded, config, context, ServiceRequest::Tickets, "ticket");
    let response = client.send(command.into_action()?).await?;
    println!("{}", serde_json::to_string_pretty(&response)?);
    Ok(())
}

fn read_json<T: DeserializeOwned>(file: &Path) -> Result<T> {
    serde_json::from_slice(&read(file)?).context("decode ticket JSON")
}

fn read(file: &Path) -> Result<Vec<u8>> {
    const LIMIT: u64 = 64 * 1024;
    let reader: Box<dyn Read> = if file == Path::new("-") {
        Box::new(io::stdin().lock())
    } else {
        Box::new(File::open(file).with_context(|| format!("open {}", file.display()))?)
    };
    let mut bytes = Vec::new();
    reader.take(LIMIT + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= LIMIT, "ticket input exceeds 64 KiB");
    Ok(bytes)
}
