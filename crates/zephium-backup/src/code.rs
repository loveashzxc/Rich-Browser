//! The recovery code: 160 random bits as 32 symbols and one check symbol,
//! shown in groups of four.

use zeroize::Zeroizing;

use crate::BackupError;

/// Crockford's base32: no I, L, O or U.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
pub(crate) const SECRET_BYTES: usize = 20;
const DATA_SYMBOLS: usize = SECRET_BYTES * 8 / 5;

/// A recovery code as the person writes it down. Shown once, never stored by
/// this crate.
pub struct RecoveryCode(Zeroizing<String>);

impl RecoveryCode {
    /// The code with its hyphens.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn from_secret(secret: &[u8; SECRET_BYTES]) -> Self {
        let mut symbols = Zeroizing::new([0_u8; DATA_SYMBOLS]);
        for (chunk, out) in secret.chunks_exact(5).zip(symbols.chunks_exact_mut(8)) {
            let bits = chunk
                .iter()
                .fold(0_u64, |bits, &b| bits << 8 | u64::from(b));
            for (i, symbol) in out.iter_mut().enumerate() {
                *symbol = (bits >> (35 - 5 * i)) as u8 & 31;
            }
        }
        let check = check_symbol(symbols.as_slice());
        let mut text = Zeroizing::new(String::with_capacity(48));
        for (i, &symbol) in symbols.iter().chain([&check]).enumerate() {
            if i > 0 && i % 4 == 0 {
                text.push('-');
            }
            text.push(char::from(ALPHABET[usize::from(symbol)]));
        }
        Self(text)
    }
}

impl std::fmt::Debug for RecoveryCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RecoveryCode(..)")
    }
}

/// Reads what a person typed: any case, with or without spaces and hyphens,
/// with O read as 0 and I or L as 1.
pub(crate) fn parse(input: &str) -> Result<Zeroizing<[u8; SECRET_BYTES]>, BackupError> {
    let mut symbols = Zeroizing::new([0_u8; DATA_SYMBOLS + 1]);
    let mut count = 0;
    for typed in input.chars() {
        if typed.is_whitespace() || typed == '-' {
            continue;
        }
        let typed = match typed.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            other => other,
        };
        let value = ALPHABET
            .iter()
            .position(|&symbol| char::from(symbol) == typed)
            .ok_or(BackupError::MistypedCode)?;
        *symbols.get_mut(count).ok_or(BackupError::MistypedCode)? = value as u8;
        count += 1;
    }
    let (data, check) = symbols.split_at(DATA_SYMBOLS);
    if count != symbols.len() || check[0] != check_symbol(data) {
        return Err(BackupError::MistypedCode);
    }
    let mut secret = Zeroizing::new([0_u8; SECRET_BYTES]);
    for (chunk, out) in data.chunks_exact(8).zip(secret.chunks_exact_mut(5)) {
        let bits = chunk
            .iter()
            .fold(0_u64, |bits, &s| bits << 5 | u64::from(s));
        out.copy_from_slice(&bits.to_be_bytes()[3..]);
    }
    Ok(secret)
}

/// A weighted sum in GF(32), so that any one wrong symbol and any two
/// neighbours swapped change it.
fn check_symbol(data: &[u8]) -> u8 {
    fn times_alpha(value: u8) -> u8 {
        let doubled = value << 1;
        if doubled & 32 == 0 {
            doubled
        } else {
            doubled ^ 0b10_0101
        }
    }
    times_alpha(data.iter().rev().fold(0, |sum, &s| times_alpha(sum) ^ s))
}
