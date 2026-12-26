// @feature execution
// @spec docs/features/execution.md
// @boundary provider-bridge: the isolated process forwards loopback only to its mounted gateway.
use anyhow::{ensure, Context, Result};
use std::{ffi::OsString, net::Ipv4Addr, process::Stdio};
use tokio::{
    io::copy_bidirectional,
    net::{TcpListener, UnixStream},
    process::Command,
    task::JoinSet,
};

pub const PORT: u16 = 47381;
pub const GATEWAY_SOCKET: &str = "/run/nexus/provider.sock";
pub const BRIDGE_PROGRAM: &str = "/nexus-provider-bridge";
pub const ADAPTER_PROGRAM: &str = "/nexus-program";
pub const CREDENTIAL_FILE: &str = "provider-token";
const MAX_CLIENTS: usize = 8;

pub async fn run(provider: &str, args: &[OsString]) -> Result<i32> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, PORT))
        .await
        .context("bind provider loopback in the workspace")?;
    let token = std::fs::read_to_string(format!("/nexus-agent-home/{CREDENTIAL_FILE}"))
        .context("read the isolated provider token")?;
    ensure!(
        token.len() == 43
            && token
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte)),
        "invalid isolated provider token"
    );
    let mut agent = Command::new(ADAPTER_PROGRAM);
    agent
        .args(args)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .kill_on_drop(true);
    match provider {
        "codex" => {
            agent.env("NEXUS_PROVIDER_GATEWAY_TOKEN", token);
        }
        "claude" => {
            agent
                .env("ANTHROPIC_AUTH_TOKEN", token)
                .env("ANTHROPIC_BASE_URL", format!("http://127.0.0.1:{PORT}"));
        }
        _ => anyhow::bail!("unknown provider bridge adapter"),
    }
    let mut agent = agent.spawn().context("launch isolated provider adapter")?;
    let mut clients = JoinSet::new();
    loop {
        tokio::select! {
            result = agent.wait() => return Ok(result?.code().unwrap_or(1)),
            _ = clients.join_next(), if !clients.is_empty() => {},
            incoming = listener.accept(), if clients.len() < MAX_CLIENTS => {
                let (mut client, _) = incoming?;
                clients.spawn(async move {
                    if let Ok(mut gateway) = UnixStream::connect(GATEWAY_SOCKET).await {
                        let _ = copy_bidirectional(&mut client, &mut gateway).await;
                    }
                });
            }
        }
    }
}
