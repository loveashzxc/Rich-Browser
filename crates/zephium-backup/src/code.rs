//! The recovery code: 27 random symbols (135 bits) and one check symbol, shown
//! as seven groups of four.

use zeroize::Zeroizing;

use crate::BackupError;

/// Crockford's base32: no I, L, O or U.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// The secret is the symbols' values themselves, one byte each, below 32.
pub(crate) const SECRET_SYMBOLS: usize = 27;

/// A recovery code as the person writes it down. Shown once, never stored by
/// this crate.
pub struct RecoveryCode(Zeroizing<String>);

impl RecoveryCode {
    /// The code with its hyphens.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn from_secret(secret: &[u8; SECRET_SYMBOLS]) -> Self {
        let check = check_symbol(secret);
        let mut text = Zeroizing::new(String::with_capacity(34));
        for (i, &symbol) in secret.iter().chain([&check]).enumerate() {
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
pub(crate) fn parse(input: &str) -> Result<Zeroizing<[u8; SECRET_SYMBOLS]>, BackupError> {
    let mut symbols = Zeroizing::new([0_u8; SECRET_SYMBOLS + 1]);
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
    let (data, check) = symbols.split_at(SECRET_SYMBOLS);
    if count != symbols.len() || check[0] != check_symbol(data) {
        return Err(BackupError::MistypedCode);
    }
    let mut secret = Zeroizing::new([0_u8; SECRET_SYMBOLS]);
    secret.copy_from_slice(data);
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
