use super::record::Draft;
use super::{PasswordKey, PasswordMetadata};
use std::collections::HashSet;
use zeroize::Zeroizing;

const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_ROWS: usize = 4096;
const MAX_COLUMNS: usize = 32;
const MAX_CELL_BYTES: usize = 8192;

/// Bounded CSV preview totals. No raw fields or secrets escape via a preview.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ImportCounts {
    /// Accounts absent from the saved profile and unique within the CSV.
    pub add: u32,
    /// Already present accounts or repeated rows.
    pub duplicate: u32,
    /// Rows with malformed or unsupported record fields.
    pub invalid: u32,
}

/// A file-level failure. No partially parsed plan can escape on these errors.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImportError {
    /// Missing or ambiguous required headers.
    Headers,
    /// Invalid UTF-8 or broken CSV syntax.
    Malformed,
    /// File, record, field or column safety bound exceeded.
    Limit,
}

/// An in-memory preview. Dropping it drops and zeroizes proposed passwords.
/// It provides no debug representation, secret serialization or file I/O.
pub struct ImportPlan {
    counts: ImportCounts,
    pub(crate) drafts: Vec<Draft>,
}

impl ImportPlan {
    pub(super) fn of(counts: ImportCounts, drafts: Vec<Draft>) -> Self {
        Self { counts, drafts }
    }

    /// Counts for the preview.
    pub fn counts(&self) -> ImportCounts {
        self.counts
    }

    /// Non-secret metadata for the proposed records. The native UI import
    /// command may show counts alone to avoid exposing account information.
    pub fn new_entries(&self) -> Vec<PasswordMetadata> {
        self.drafts.iter().map(|d| d.metadata.clone()).collect()
    }
}

type Cell = Zeroizing<Vec<u8>>;

#[derive(Clone, Copy, Eq, PartialEq)]
enum Field {
    Start,
    Bare,
    Quoted,
    Closing,
}

/// Parses a user-selected Chrome/Firefox-style password CSV into a
/// non-committed import plan. The caller owns and must wipe the input bytes.
/// No storage access or writes take place here.
pub fn prepare_csv(
    input: &[u8],
    existing: impl IntoIterator<Item = PasswordKey>,
) -> Result<ImportPlan, ImportError> {
    if input.len() > MAX_BYTES {
        return Err(ImportError::Limit);
    }
    std::str::from_utf8(input).map_err(|_| ImportError::Malformed)?;
    let input = input.strip_prefix(b"\xef\xbb\xbf").unwrap_or(input);
    let mut records = Records {
        bytes: input,
        read: 0,
    };
    let header = records.next()?.ok_or(ImportError::Headers)?;
    let unique = |names: &[&[u8]]| -> Result<Option<usize>, ImportError> {
        let mut found = None;
        for (index, cell) in header.iter().enumerate() {
            if names
                .iter()
                .any(|label| cell.as_slice().eq_ignore_ascii_case(label))
            {
                if found.is_some() {
                    return Err(ImportError::Headers);
                }
                found = Some(index);
            }
        }
        Ok(found)
    };
    let url = unique(&[b"url"])?.ok_or(ImportError::Headers)?;
    let user = unique(&[b"username"])?.ok_or(ImportError::Headers)?;
    let password = unique(&[b"password"])?.ok_or(ImportError::Headers)?;
    let note = unique(&[b"note", b"notes"])?;

    let mut seen: HashSet<_> = existing.into_iter().collect();
    let mut result = ImportPlan {
        counts: ImportCounts::default(),
        drafts: Vec::new(),
    };
    let mut count = 0;
    while let Some(row) = records.next()? {
        count += 1;
        if count > MAX_ROWS {
            return Err(ImportError::Limit);
        }
        if row.len() == 1 && row[0].is_empty() {
            continue;
        }
        if row.len() != header.len() {
            result.counts.invalid += 1;
            continue;
        }
        let text = |index: usize| std::str::from_utf8(&row[index]).ok();
        let draft = text(url)
            .zip(text(user))
            .and_then(|(url, user)| PasswordKey::new(url, user))
            .and_then(|key| {
                Draft::new(
                    key,
                    Zeroizing::new(text(password)?.to_owned()),
                    note.and_then(text).unwrap_or_default(),
                )
            });
        let Some(draft) = draft else {
            result.counts.invalid += 1;
            continue;
        };
        if !seen.insert(draft.metadata.key.clone()) {
            result.counts.duplicate += 1;
            continue;
        }
        result.drafts.push(draft);
        result.counts.add += 1;
    }
    Ok(result)
}

struct Records<'a> {
    bytes: &'a [u8],
    read: usize,
}

impl Records<'_> {
    fn next(&mut self) -> Result<Option<Vec<Cell>>, ImportError> {
        if self.read == self.bytes.len() {
            return Ok(None);
        }
        let mut cells = Vec::new();
        // Preallocate to the audited cell limit so a realloc cannot leave a
        // previous plaintext copy in the allocator. Every cell is cleared on drop.
        let mut cell = new_cell();
        let mut state = Field::Start;
        while let Some(&byte) = self.bytes.get(self.read) {
            self.read += 1;
            if state == Field::Quoted {
                if byte == b'"' {
                    state = Field::Closing;
                } else {
                    append(&mut cell, byte)?;
                }
                continue;
            }

            match byte {
                b'"' if state == Field::Start => state = Field::Quoted,
                b'"' if state == Field::Closing => {
                    append(&mut cell, b'"')?;
                    state = Field::Quoted;
                }
                b'"' => return Err(ImportError::Malformed),
                b',' => {
                    finish(&mut cells, cell)?;
                    cell = new_cell();
                    state = Field::Start;
                }
                b'\r' | b'\n' => {
                    if byte == b'\r' && self.bytes.get(self.read) == Some(&b'\n') {
                        self.read += 1;
                    }
                    finish(&mut cells, cell)?;
                    return Ok(Some(cells));
                }
                _ if state == Field::Closing => return Err(ImportError::Malformed),
                byte => {
                    append(&mut cell, byte)?;
                    state = Field::Bare;
                }
            }
        }
        if state == Field::Quoted {
            return Err(ImportError::Malformed);
        }
        finish(&mut cells, cell)?;
        Ok(Some(cells))
    }
}

fn new_cell() -> Cell {
    Zeroizing::new(Vec::with_capacity(MAX_CELL_BYTES))
}

fn append(cell: &mut Cell, byte: u8) -> Result<(), ImportError> {
    if cell.len() == MAX_CELL_BYTES {
        return Err(ImportError::Limit);
    }
    cell.push(byte);
    Ok(())
}

fn finish(cells: &mut Vec<Cell>, cell: Cell) -> Result<(), ImportError> {
    if cells.len() == MAX_COLUMNS {
        return Err(ImportError::Limit);
    }
    cells.push(cell);
    Ok(())
}
