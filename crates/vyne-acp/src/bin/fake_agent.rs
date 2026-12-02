//! `fake-acp-agent [1] [2]`: an ACP agent for the tests, speaking the versions named.

fn main() {
    let speaks: Vec<u32> = std::env::args()
        .skip(1)
        .filter_map(|a| a.parse().ok())
        .collect();
    let speaks = if speaks.is_empty() {
        vec![1, 2]
    } else {
        speaks
    };
    let stdin = std::io::stdin();
    vyne_acp::fake::serve(
        stdin.lock(),
        std::io::stdout(),
        &vyne_acp::fake::Fake::speaking(&speaks),
    );
}
