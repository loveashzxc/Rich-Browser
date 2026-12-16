//! The NSIS installer travels behind this program's own bytes, followed by a
//! trailer that says how long it is and what its SHA-256 must be. The same
//! program without a trailer is the one that removes the browser.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::system::Sha256;

/// `scripts/build-setup.mjs` writes the same layout.
const MAGIC: &[u8; 16] = b"RICH-SETUP-PACK1";
const TRAILER: u64 = 32 + 8 + 8 + 8 + 16;
const LARGEST: u64 = 512 * 1024 * 1024;
const BUFFER: usize = 256 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Payload {
    start: u64,
    pub length: u64,
    sha256: [u8; 32],
    /// The browser's program file once installed.
    pub program: u64,
    /// Everything once installed.
    pub installed: u64,
}

#[derive(Debug)]
pub enum CopyError {
    Cancelled,
    Io(io::Error),
}

impl From<io::Error> for CopyError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl Payload {
    /// The installer behind `file`, if it carries one.
    pub fn find(file: &mut (impl Read + Seek)) -> io::Result<Option<Self>> {
        let end = file.seek(SeekFrom::End(0))?;
        let Some(trailer) = end.checked_sub(TRAILER) else {
            return Ok(None);
        };
        file.seek(SeekFrom::Start(trailer))?;
        let mut bytes = [0_u8; TRAILER as usize];
        file.read_exact(&mut bytes)?;
        if &bytes[56..] != MAGIC {
            return Ok(None);
        }
        let number = |at: usize| {
            let mut number = [0_u8; 8];
            number.copy_from_slice(&bytes[at..at + 8]);
            u64::from_le_bytes(number)
        };
        let mut sha256 = [0_u8; 32];
        sha256.copy_from_slice(&bytes[..32]);
        let length = number(32);
        let start = trailer
            .checked_sub(length)
            .filter(|_| length > 0 && length <= LARGEST)
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?;
        Ok(Some(Self {
            start,
            length,
            sha256,
            program: number(40),
            installed: number(48),
        }))
    }

    pub fn copy(
        &self,
        source: &mut (impl Read + Seek),
        target: &mut impl Write,
        cancelled: &AtomicBool,
    ) -> Result<(), CopyError> {
        source.seek(SeekFrom::Start(self.start))?;
        let mut left = self.length;
        let mut buffer = vec![0_u8; BUFFER];
        while left > 0 {
            if cancelled.load(Ordering::Acquire) {
                return Err(CopyError::Cancelled);
            }
            let part = buffer
                .len()
                .min(usize::try_from(left).unwrap_or(usize::MAX));
            source.read_exact(&mut buffer[..part])?;
            target.write_all(&buffer[..part])?;
            left -= part as u64;
        }
        target.flush()?;
        Ok(())
    }

    /// Whether the bytes on the disk are the ones this program was built with.
    pub fn verify(&self, written: &mut impl Read) -> io::Result<bool> {
        let mut buffer = vec![0_u8; BUFFER];
        let mut hash = Sha256::new()?;
        loop {
            match written.read(&mut buffer)? {
                0 => return Ok(hash.finish()? == self.sha256),
                read => hash.update(&buffer[..read])?,
            }
        }
    }
}

/// Opens this program's own file.
pub fn own_file() -> io::Result<File> {
    File::open(std::env::current_exe()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn packed(installer: &[u8]) -> Vec<u8> {
        let mut hash = Sha256::new().unwrap();
        hash.update(installer).unwrap();
        let mut file = b"MZ the window itself".to_vec();
        file.extend_from_slice(installer);
        file.extend_from_slice(&hash.finish().unwrap());
        for number in [installer.len() as u64, 45, 46] {
            file.extend_from_slice(&number.to_le_bytes());
        }
        file.extend_from_slice(MAGIC);
        file
    }

    fn unpack(bytes: Vec<u8>) -> (Vec<u8>, bool) {
        let mut file = Cursor::new(bytes);
        let payload = Payload::find(&mut file).unwrap().unwrap();
        assert_eq!((payload.program, payload.installed), (45, 46));
        let mut out = Vec::new();
        payload
            .copy(&mut file, &mut out, &AtomicBool::new(false))
            .unwrap();
        let whole = payload.verify(&mut out.as_slice()).unwrap();
        (out, whole)
    }

    #[test]
    fn the_carried_installer_comes_out_whole() {
        let installer = vec![7_u8; 600_000];
        assert_eq!(unpack(packed(&installer)), (installer, true));
    }

    #[test]
    fn a_changed_installer_is_refused() {
        let mut bytes = packed(b"the real installer");
        bytes[22] ^= 1;
        assert!(!unpack(bytes).1);
    }

    #[test]
    fn cancelling_stops_before_anything_runs() {
        let mut file = Cursor::new(packed(b"installer"));
        let payload = Payload::find(&mut file).unwrap().unwrap();
        let result = payload.copy(&mut file, &mut Vec::new(), &AtomicBool::new(true));
        assert!(matches!(result, Err(CopyError::Cancelled)));
    }

    #[test]
    fn a_program_without_a_trailer_carries_nothing() {
        for bytes in [Vec::new(), vec![0; 10], vec![0; 4096]] {
            assert!(Payload::find(&mut Cursor::new(bytes)).unwrap().is_none());
        }
        // A length that reaches outside the file is an error, not an installer.
        let mut bytes = packed(b"installer");
        let length = bytes.len() - 16 - 24;
        bytes[length..length + 8].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(Payload::find(&mut Cursor::new(bytes)).is_err());
    }
}
