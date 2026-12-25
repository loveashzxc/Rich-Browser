//! The stand-in Google as a program, for trying a test build by hand:
//! `cargo run -p zephium-drive --example fake_google --features fake-server -- 8765`.
//! Lines on standard input make trouble: `full`, `busy`, `damaged`, `revoked`,
//! `declined`, `unticked`, `mend`.

use std::io::BufRead;

use zephium_drive::fake::{Fake, Trouble};

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let port = std::env::args()
        .nth(1)
        .and_then(|text| text.parse().ok())
        .unwrap_or(0);
    let fake = Fake::start(port).await?;
    println!("listening on 127.0.0.1:{}", fake.port());
    let (lines, mut next) = tokio::sync::mpsc::unbounded_channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if lines.send(line).is_err() {
                break;
            }
        }
    });
    while let Some(line) = next.recv().await {
        match line.trim() {
            "full" => fake.trouble(Trouble::Full),
            "busy" => fake.trouble(Trouble::Busy(u32::MAX)),
            "damaged" => fake.trouble(Trouble::Damaged),
            "revoked" => fake.trouble(Trouble::Revoked),
            "declined" => fake.trouble(Trouble::Declined),
            "unticked" => fake.trouble(Trouble::Unticked),
            "mend" => fake.mend(),
            other => println!("unknown: {other}"),
        }
    }
    // Without input it keeps serving until it is stopped.
    std::future::pending::<()>().await;
    Ok(())
}
