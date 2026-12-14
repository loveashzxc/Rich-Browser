use super::*;

#[test]
fn requests_have_no_interpreter_options_or_protected_paths() {
    for path in [
        "../test.py",
        "/test.py",
        ".env.py",
        "test-name.py",
        "ghp_inertFixtureToken.py",
        "test.py/other",
        "a\\test.py",
    ] {
        assert!(UnittestRequest::new(&[path.into()], &[]).is_err());
    }
    assert_eq!(
        UnittestRequest::new(
            &["tests/test_inert.py".into()],
            &["package/module.py".into()]
        )
        .unwrap()
        .count(),
        1
    );
}
