//! A local generator. It has no connection to saved credentials or profile state.

use ring::rand::{SecureRandom, SystemRandom};
use zeroize::{Zeroize, Zeroizing};

const CHARACTERS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghjkmnpqrstuvwxyz23456789!#$%&*+-=?@";
const ACCEPT_BELOW: usize = 256 - 256 % CHARACTERS.len();

/// Generates a new password entirely with OS randomness. If the OS cannot
/// provide random bytes, returns no password rather than falling back.
pub fn generate_password(length: usize) -> Option<Zeroizing<String>> {
    if !(16..=64).contains(&length) {
        return None;
    }
    let source = SystemRandom::new();
    let mut random = Zeroizing::new([0u8; 64]);
    let mut candidate = Zeroizing::new(String::with_capacity(length));
    let mut classes = 0u8;
    for _ in 0..96 {
        source.fill(&mut random[..]).ok()?;
        for byte in random.iter().copied().map(usize::from) {
            if byte >= ACCEPT_BELOW {
                continue;
            }
            // Rejection sampling gives each symbol equal probability.
            let symbol = CHARACTERS[byte % CHARACTERS.len()];
            classes |= match symbol {
                b'A'..=b'Z' => 1,
                b'a'..=b'z' => 2,
                b'0'..=b'9' => 4,
                _ => 8,
            };
            candidate.push(char::from(symbol));
            if candidate.len() == length {
                if classes == 15 {
                    return Some(candidate);
                }
                // Retry a full uniformly sampled candidate instead of
                // correcting known character positions in a weak candidate.
                candidate.zeroize();
                classes = 0;
            }
        }
    }
    None
}
