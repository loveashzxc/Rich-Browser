#![cfg(windows)]

use zephium_credentials::passwords::generate_password;

#[test]
fn the_generator_refuses_unbounded_or_weak_lengths() {
    for length in [0, 15, 65, usize::MAX] {
        assert!(generate_password(length).is_none());
    }
}

#[test]
fn locally_created_passwords_have_all_four_character_classes() {
    for length in [16, 20, 64] {
        let generated = generate_password(length).expect("OS entropy is available");
        let bytes = generated.as_bytes();
        assert_eq!(bytes.len(), length);
        assert!(bytes.iter().all(u8::is_ascii_graphic));
        assert!(bytes.iter().any(u8::is_ascii_lowercase));
        assert!(bytes.iter().any(u8::is_ascii_uppercase));
        assert!(bytes.iter().any(u8::is_ascii_digit));
        assert!(bytes.iter().any(u8::is_ascii_punctuation));
    }
}

#[test]
fn separate_generation_uses_fresh_entropy() {
    let first = generate_password(32).expect("OS entropy is available");
    let second = generate_password(32).expect("OS entropy is available");
    // Never print either generated value, even if this assertion fails.
    assert!(first.as_bytes() != second.as_bytes());
}
