//! Packed event storage.
//!
//! Instead of one small file per event, events are written to append-only
//! segment files and indexed by `events.idx`. Each record is a little-endian
//! `u32` payload length followed by the event's YAML serialization; the index
//! records the segment, payload offset and length, plus a SHA-256 checksum per
//! segment. The one-file layout stays readable, so a board migrates explicitly.
//!
//! This module is the format layer only; the migration command and the loader
//! integration live elsewhere.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use mdboard_core::process::Event;

/// Index file name inside the events directory.
pub const INDEX_FILE: &str = "events.idx";
/// Records per segment file.
pub const EVENTS_PER_SEGMENT: usize = 1_000;
/// Index layout version.
pub const SCHEMA: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SegmentInfo {
    pub file: String,
    pub records: usize,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventLocation {
    pub id: String,
    pub segment: String,
    /// Byte offset of the YAML payload (after the length prefix).
    pub offset: u64,
    pub len: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackedIndex {
    pub schema: u32,
    pub segments: Vec<SegmentInfo>,
    pub events: Vec<EventLocation>,
}

/// True when `events_dir` carries a packed index.
#[must_use]
pub fn is_packed(events_dir: &Path) -> bool {
    events_dir.join(INDEX_FILE).is_file()
}

/// Pack `events` into segments in `events_dir` and write the index.
pub fn write_packed(events_dir: &Path, events: &[Event]) -> Result<PackedIndex> {
    std::fs::create_dir_all(events_dir)
        .with_context(|| format!("cannot create {}", events_dir.display()))?;
    let mut index = PackedIndex {
        schema: SCHEMA,
        segments: Vec::new(),
        events: Vec::new(),
    };
    for (number, chunk) in events.chunks(EVENTS_PER_SEGMENT).enumerate() {
        let file = format!("{:04}.seg", number + 1);
        let mut bytes = Vec::new();
        for event in chunk {
            let payload = serde_yaml::to_string(event).context("cannot serialize an event")?;
            let payload = payload.as_bytes();
            let len = u32::try_from(payload.len()).context("event payload is too large")?;
            let offset = u64::try_from(bytes.len()).context("segment is too large")? + 4;
            bytes.extend_from_slice(&len.to_le_bytes());
            bytes.extend_from_slice(payload);
            index.events.push(EventLocation {
                id: event.id.clone(),
                segment: file.clone(),
                offset,
                len,
            });
        }
        write_atomic(&events_dir.join(&file), &bytes)?;
        index.segments.push(SegmentInfo {
            file,
            records: chunk.len(),
            sha256: hex(&bytes),
        });
    }
    write_atomic(
        &events_dir.join(INDEX_FILE),
        &serde_json::to_vec_pretty(&index).context("cannot serialize the event index")?,
    )?;
    Ok(index)
}

/// Read and validate every event in a packed directory.
pub fn read_packed(events_dir: &Path) -> Result<Vec<Event>> {
    let index = read_index(events_dir)?;
    let mut events = Vec::with_capacity(index.events.len());
    for segment in &index.segments {
        let bytes = read_segment(events_dir, segment)?;
        let mut cursor = 0_usize;
        while cursor + 4 <= bytes.len() {
            let Ok(length) = <[u8; 4]>::try_from(&bytes[cursor..cursor + 4]) else {
                bail!("segment {} has a truncated length", segment.file);
            };
            let len = u32::from_le_bytes(length) as usize;
            cursor += 4;
            let end = cursor
                .checked_add(len)
                .context("event payload length overflows")?;
            let payload = bytes
                .get(cursor..end)
                .context("event payload runs past the segment")?;
            let event: Event = serde_yaml::from_slice(payload)
                .with_context(|| format!("cannot parse an event in {}", segment.file))?;
            event.validate()?;
            events.push(event);
            cursor = end;
        }
        if cursor != bytes.len() {
            bail!("segment {} has trailing bytes", segment.file);
        }
    }
    Ok(events)
}

/// Verify every segment checksum and record count without parsing events.
pub fn verify_packed(events_dir: &Path) -> Result<()> {
    let index = read_index(events_dir)?;
    for segment in &index.segments {
        let bytes = read_segment(events_dir, segment)?;
        let mut records = 0_usize;
        let mut cursor = 0_usize;
        while cursor + 4 <= bytes.len() {
            let Ok(length) = <[u8; 4]>::try_from(&bytes[cursor..cursor + 4]) else {
                bail!("segment {} has a truncated length", segment.file);
            };
            let len = u32::from_le_bytes(length) as usize;
            cursor = cursor
                .checked_add(4 + len)
                .context("event payload length overflows")?;
            if cursor > bytes.len() {
                bail!("segment {} has a truncated record", segment.file);
            }
            records += 1;
        }
        if records != segment.records {
            bail!(
                "segment {} records {records} do not match the index {}",
                segment.file,
                segment.records
            );
        }
    }
    Ok(())
}

/// Write one Markdown file per packed event, restoring the one-file layout.
pub fn unpack(events_dir: &Path, output_dir: &Path) -> Result<usize> {
    let events = read_packed(events_dir)?;
    std::fs::create_dir_all(output_dir)
        .with_context(|| format!("cannot create {}", output_dir.display()))?;
    for event in &events {
        let yaml = serde_yaml::to_string(event).context("cannot serialize an event")?;
        let text = format!("---\n{yaml}---\n");
        let path = output_dir.join(format!("{}.md", event.id));
        write_atomic(&path, text.as_bytes())?;
    }
    Ok(events.len())
}

fn read_index(events_dir: &Path) -> Result<PackedIndex> {
    let path = events_dir.join(INDEX_FILE);
    let bytes = std::fs::read(&path).with_context(|| format!("cannot read {}", path.display()))?;
    let index: PackedIndex = serde_json::from_slice(&bytes)
        .with_context(|| format!("cannot parse {}", path.display()))?;
    if index.schema != SCHEMA {
        bail!(
            "{} uses packed-event schema {}; this build expects {SCHEMA}",
            path.display(),
            index.schema
        );
    }
    Ok(index)
}

fn read_segment(events_dir: &Path, segment: &SegmentInfo) -> Result<Vec<u8>> {
    let path = events_dir.join(&segment.file);
    let bytes = std::fs::read(&path).with_context(|| format!("cannot read {}", path.display()))?;
    let actual = hex(&bytes);
    if actual != segment.sha256 {
        bail!(
            "segment {} checksum mismatch: expected {}, got {actual}",
            segment.file,
            segment.sha256
        );
    }
    Ok(bytes)
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let temporary: PathBuf = path.with_extension("tmp");
    {
        let mut file = std::fs::File::create(&temporary)
            .with_context(|| format!("cannot create {}", temporary.display()))?;
        file.write_all(bytes)
            .with_context(|| format!("cannot write {}", temporary.display()))?;
        file.sync_all().ok();
    }
    std::fs::rename(&temporary, path)
        .with_context(|| format!("cannot replace {}", path.display()))?;
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(index: usize) -> Event {
        Event {
            id: format!("E-bench-{index:05}"),
            at: "2026-01-01T00:00:00Z".to_owned(),
            action: "estimate".to_owned(),
            card: Some("#0001".to_owned()),
            from: None,
            to: None,
            actor: "agent".to_owned(),
            executor: "agent".to_owned(),
            authorised_by: None,
            authorization: None,
            reason: None,
            commit: None,
            metadata: Default::default(),
        }
    }

    #[test]
    fn packs_and_round_trips_many_segments() {
        let dir = tempfile::TempDir::new().unwrap();
        let events = (0..2_500).map(event).collect::<Vec<_>>();
        let index = write_packed(dir.path(), &events).unwrap();
        assert_eq!(index.segments.len(), 3);
        assert_eq!(index.events.len(), 2_500);
        let read = read_packed(dir.path()).unwrap();
        assert_eq!(read.len(), 2_500);
        assert_eq!(read.first().unwrap().id, events.first().unwrap().id);
        assert_eq!(read.last().unwrap().id, events.last().unwrap().id);
        verify_packed(dir.path()).unwrap();
    }

    #[test]
    fn detects_a_corrupted_segment() {
        let dir = tempfile::TempDir::new().unwrap();
        let events = (0..10).map(event).collect::<Vec<_>>();
        let index = write_packed(dir.path(), &events).unwrap();
        let path = dir.path().join(&index.segments[0].file);
        let mut bytes = std::fs::read(&path).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 0xff;
        std::fs::write(&path, bytes).unwrap();
        assert!(verify_packed(dir.path()).is_err());
        assert!(read_packed(dir.path()).is_err());
    }

    #[test]
    fn unpacks_one_file_per_event() {
        let dir = tempfile::TempDir::new().unwrap();
        let out = tempfile::TempDir::new().unwrap();
        let events = (0..7).map(event).collect::<Vec<_>>();
        write_packed(dir.path(), &events).unwrap();
        assert_eq!(unpack(dir.path(), out.path()).unwrap(), 7);
        assert_eq!(std::fs::read_dir(out.path()).unwrap().flatten().count(), 7);
    }
}
