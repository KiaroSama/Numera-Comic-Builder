use builder_store::sanitize_diagnostic;

#[test]
fn redaction_keeps_context_and_removes_unknown_url_payloads() {
    let cases = [
        ("Rotate token=fixture-value", "fixture-value"),
        ("Authorization: Bearer fixture-auth", "fixture-auth"),
        (
            "Header Authorization: Basic fixture-header",
            "fixture-header",
        ),
        (
            r#"JSON {"password": "fixture with spaces"}"#,
            "fixture with spaces",
        ),
        (
            "Load https://fixture-user:fixture-pass@example.invalid/path",
            "fixture-pass",
        ),
        (
            "Read https://example.invalid/path?arbitrary=fixture-query",
            "fixture-query",
        ),
        ("Send Bearer fixture-bearer", "fixture-bearer"),
        ("Send Bearer   fixture-spaces", "fixture-spaces"),
        ("Send bEaReR\tfixture-tab", "fixture-tab"),
        ("Send Bearer \t \"fixture-quoted\"", "fixture-quoted"),
        ("Bad --api-key fixture-option", "fixture-option"),
        (
            r#"invalid type: string "fixture source line", expected struct"#,
            "fixture source line",
        ),
    ];
    for (input, secret) in cases {
        let message = sanitize_diagnostic(&format!("Compose page p1: {input}"));
        assert!(message.starts_with("Compose page p1: "));
        assert!(!message.contains(secret));
    }
    assert_eq!(
        sanitize_diagnostic("Open page/image.png: access denied"),
        "Open page/image.png: access denied"
    );
}
