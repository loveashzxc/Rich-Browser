use super::*;
use crate::work_connections::{Decision, HostFuture};
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Mutex,
};
use zephium_core::work::{runtime::WorkConfirmV1, WorkError};
#[derive(Default)]
struct Host {
    answer: Option<String>,
    asks: AtomicUsize,
    records: Mutex<Vec<CallFact>>,
    stopped: AtomicBool,
}
impl ConnectionHost for Host {
    fn cancelled(&self) -> HostFuture<'_, bool> {
        Box::pin(async { self.stopped.load(Ordering::Acquire) })
    }
    fn record(
        &self,
        fact: CallFact,
        _: bool,
        _: Option<String>,
    ) -> HostFuture<'_, Result<(), WorkError>> {
        self.records.lock().unwrap().push(fact);
        Box::pin(async { Ok(()) })
    }
    fn confirm(&self, _: WorkConfirmV1) -> HostFuture<'_, Result<Decision, WorkError>> {
        panic!("read-only broker must never ask for write confirmation")
    }
    fn ask<'a>(
        &'a self,
        prompt: &'a str,
        options: &'a [&'a str],
    ) -> HostFuture<'a, Result<Option<String>, WorkError>> {
        assert!(prompt.contains("CLI (gh)") && prompt.contains("public"));
        assert_eq!(options.first(), Some(&gh::USE));
        self.asks.fetch_add(1, Ordering::Relaxed);
        Box::pin(async { Ok(self.answer.clone()) })
    }
}
#[tokio::test]
async fn generic_service_consent_never_authorizes_cli_and_stop_never_asks() {
    for answer in [None, Some("Use GitHub".into()), Some(gh::DECLINE.into())] {
        let host = Host {
            answer,
            ..Default::default()
        };
        let result = call_with_fetch(
            &host,
            "github_cli_issue",
            &json!({"repo":"fixture/project","number":3}),
            |_| async { panic!("no remote fetch or child allowed without explicit CLI choice") },
        )
        .await;
        assert!(result.is_error);
        assert_eq!(host.asks.load(Ordering::Relaxed), 1);
        assert!(host.records.lock().unwrap().is_empty());
    }
    let host = Host {
        answer: Some(gh::USE.into()),
        stopped: AtomicBool::new(true),
        ..Default::default()
    };
    assert!(
        call_with_fetch(
            &host,
            "github_cli_issue",
            &json!({"repo":"fixture/project","number":3}),
            |_| async { panic!("stopped") }
        )
        .await
        .is_error
    );
    assert_eq!(host.asks.load(Ordering::Relaxed), 0);
}
#[tokio::test]
async fn malformed_or_credential_arguments_never_reach_consent_or_native_runner() {
    let host = Host {
        answer: Some(gh::USE.into()),
        ..Default::default()
    };
    for (name, args) in [
        ("github_api", json!({"repo":"fixture/project"})),
        (
            "github_cli_issue",
            json!({"repo":"fixture/../../project","number":3}),
        ),
        (
            "github_cli_issue",
            json!({"repo":"fixture/project","number":0}),
        ),
        (
            "github_cli_repository",
            json!({"repo":"fixture/project","cwd":"/private/tmp"}),
        ),
        (
            "github_cli_issue",
            json!({"repo":"fixture/ghp_inertFixtureToken","number":3}),
        ),
    ] {
        assert!(
            call_with_fetch(&host, name, &args, |_| async {
                panic!("malformed request")
            })
            .await
            .is_error
        );
    }
    assert_eq!(host.asks.load(Ordering::Relaxed), 0);
    assert!(host.records.lock().unwrap().is_empty());
}
#[test]
fn render_binds_public_identity_and_checks_original_content_before_excerpt() {
    let repo = Request::parse("github_cli_repository", &json!({"repo":"fixture/project"})).unwrap();
    assert!(render(&repo, &json!({"full_name":"other/project","private":false})).is_err());
    assert!(render(
        &repo,
        &json!({"full_name":"fixture/project","private":true})
    )
    .is_err());
    let issue = Request::parse(
        "github_cli_issue",
        &json!({"repo":"fixture/project","number":3}),
    )
    .unwrap();
    assert!(render(&issue, &json!({"number":4,"title":"Wrong"})).is_err());
    let body = format!("{}ghp_inertFixtureToken", "ordinary text ".repeat(1000));
    let error = render(&issue, &json!({"number":3,"title":"Fixture","body":body})).unwrap_err();
    assert!(!error.contains("inertFixtureToken"));
    let (text, fact) = render(
        &issue,
        &json!({"number":3,"title":"Fixture","body":"Public text","state":"open","comments":2}),
    )
    .unwrap();
    assert!(text.contains("2 comments (not included)"));
    assert_eq!(fact.target.as_deref(), Some("fixture/project#3"));
}
