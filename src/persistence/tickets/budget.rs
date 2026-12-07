// @feature tickets
// @spec docs/features/tickets.md

use crate::tickets::TicketLink;
use anyhow::{ensure, Result};
use serde::Serialize;

// MCP returns the structured payload and a JSON-escaped text copy. At most
// three times this budget plus the protocol overhead fits in its 1 MiB frame.
pub(super) const PAGE_BYTES: usize = 300 * 1024;
pub(super) const ENVELOPE_BYTES: usize = 1024;
const FORWARD_LINK_BYTES: usize = 40 * 1024;

pub(super) fn size(value: &impl Serialize) -> Result<usize> {
    Ok(serde_json::to_vec(value)?.len())
}

pub(super) fn page<Row, Item: Serialize>(
    rows: Vec<Row>,
    limit: i64,
    bytes: usize,
    cursor: impl Fn(&Row) -> String,
    mut load: impl FnMut(Row) -> Result<Item>,
) -> Result<(Vec<Item>, Option<String>)> {
    let (mut items, mut next) = (Vec::new(), None);
    let mut remaining = bytes;
    for row in rows {
        if items.len() == limit as usize {
            return Ok((items, next));
        }
        let key = cursor(&row);
        let item = load(row)?;
        let item_bytes = size(&item)? + 1;
        if item_bytes > remaining {
            ensure!(!items.is_empty(), "ticket item exceeds the response budget");
            return Ok((items, next));
        }
        remaining -= item_bytes;
        items.push(item);
        next = Some(key);
    }
    Ok((items, None))
}

pub(super) fn bound_links(mut links: Vec<TicketLink>) -> Result<(Vec<TicketLink>, bool)> {
    let mut remaining = FORWARD_LINK_BYTES;
    for (index, link) in links.iter().enumerate() {
        let link_bytes = size(link)? + 1;
        if link_bytes > remaining {
            links.truncate(index);
            return Ok((links, true));
        }
        remaining -= link_bytes;
    }
    Ok((links, false))
}
