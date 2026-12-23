//! Which passwords are easy to guess. A local rule without a word list to
//! download: it warns about what guessing tools try first and leaves an
//! ordinary password alone. It is advice, never a refusal to save.
use super::PasswordKey;
use zeroize::Zeroizing;

/// Too few to resist guessing whatever they are made of.
const SHORT: usize = 8;
/// From here on, one kind of character is enough.
const LONG: usize = 12;
/// Digits alone have to be longer.
const LONG_NUMBER: usize = 16;
/// Fewer different characters are a pattern, not a password.
const DIFFERENT: usize = 5;
/// What has to be left once the parts everybody guesses are gone.
const LEFT: usize = 7;

/// The usual starts of leaked passwords, and runs along the keyboard.
const COMMON: [&str; 22] = [
    "password",
    "passwort",
    "passw0rd",
    "p@ssw0rd",
    "qwertyuiop",
    "qwerty",
    "qwertz",
    "azerty",
    "asdfgh",
    "zxcvbn",
    "1q2w3e4r",
    "1qaz2wsx",
    "iloveyou",
    "welcome",
    "letmein",
    "admin",
    "abcdef",
    "1234567890",
    "123456",
    "654321",
    "пароль",
    "йцукен",
];

/// Whether this password deserves a warning for this account.
pub(super) fn weak(password: &str, account: &PasswordKey) -> bool {
    let length = password.chars().count();
    let any = |of: fn(char) -> bool| usize::from(password.chars().any(of));
    let kinds = any(char::is_lowercase)
        + any(char::is_uppercase)
        + any(char::is_numeric)
        + any(|c| !c.is_alphanumeric());
    if length < SHORT || (length < LONG && kinds < 3) {
        return true;
    }
    if length < LONG_NUMBER && password.chars().all(|c| c.is_ascii_digit()) {
        return true;
    }
    let mut seen = Vec::with_capacity(DIFFERENT);
    for c in password.chars() {
        if !seen.contains(&c) {
            seen.push(c);
        }
        if seen.len() == DIFFERENT {
            break;
        }
    }
    if seen.len() < DIFFERENT {
        return true;
    }
    let mut left = Zeroizing::new(password.to_lowercase());
    for guess in own_words(account).iter().map(String::as_str).chain(COMMON) {
        if left.contains(guess) {
            left = Zeroizing::new(left.replace(guess, ""));
        }
    }
    left.chars().count() < LEFT
}

/// The account's own name and the site's: the first guesses for this login.
fn own_words(account: &PasswordKey) -> Vec<String> {
    let host = account.origin().as_str();
    let host = host.split_once("://").map_or(host, |(_, host)| host);
    account
        .username()
        .split('@')
        .take(1)
        .chain(host.split(['.', ':']))
        .map(str::to_lowercase)
        .filter(|word| word.chars().count() >= 4)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn judged(password: &str) -> bool {
        let account = PasswordKey::new("https://login.atlas.test", "marina@mail.test").unwrap();
        weak(password, &account)
    }

    #[test]
    fn what_is_guessed_first_is_weak() {
        for password in [
            "",
            "Ab1!xyz",
            "sunshine",
            "sunshine12",
            "20061987",
            "123456789012345",
            "aaaaaaaaaaaaaaaa",
            "abababababababab",
            "Password123!",
            "qwerty123456",
            "Qwertyuiop2024",
            "Пароль2024!",
            "marina1987!A",
            "Atlas-2024!",
        ] {
            assert!(judged(password), "{password}");
        }
    }

    #[test]
    fn an_ordinary_password_gets_no_warning() {
        for password in [
            "Tr7#kaLm",
            "mV4-tepid",
            "lampkettlefox",
            "correct horse battery staple",
            "8301947265510482",
            "зелёныйчайник",
            "qwerty and seven owls",
            "x9Kd2mQw7Lp4",
        ] {
            assert!(!judged(password), "{password}");
        }
    }

    #[test]
    fn a_generated_password_is_never_weak() {
        for _ in 0..200 {
            let password = super::super::generate_password(16).unwrap();
            assert!(!judged(&password));
        }
    }
}
