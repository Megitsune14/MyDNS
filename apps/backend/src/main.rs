use std::{
    env,
    io::{self, BufRead, BufReader, IsTerminal, Write},
    net::{Ipv4Addr, TcpStream},
    process::ExitCode,
    time::Duration,
};

use mydns::{
    api,
    app::{App, BoxError, error_chain},
    config::Config,
};
use tokio::signal;
use tracing::{error, info, warn};
use tracing_subscriber::EnvFilter;

/// `deploy/` sets the `MIMALLOC_*` variables that keep it within ADR 2's memory
/// target. They are read before `main` runs, so they cannot be set here.
#[cfg(target_env = "musl")]
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

const HEALTH_TIMEOUT: Duration = Duration::from_secs(4);

fn main() -> ExitCode {
    let command = env::args().nth(1);
    if command.as_deref() == Some("openapi") {
        println!("{}", api::openapi());
        return ExitCode::SUCCESS;
    }
    if command.as_deref() == Some("healthcheck") {
        return match healthcheck() {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("unhealthy: {err}");
                ExitCode::FAILURE
            }
        };
    }
    serve()
}

fn healthcheck() -> Result<(), BoxError> {
    let port = Config::from_env()?.http_port;
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
    stream.set_read_timeout(Some(HEALTH_TIMEOUT))?;
    stream.write_all(b"GET /health HTTP/1.0\r\nHost: localhost\r\n\r\n")?;
    let mut status = String::new();
    BufReader::new(stream).read_line(&mut status)?;
    if status.contains(" 200 ") {
        Ok(())
    } else {
        Err(status.trim().into())
    }
}

#[tokio::main]
async fn serve() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_ansi(io::stdout().is_terminal())
        .init();

    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            error!(err = error_chain(&*err), "fatal error");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), BoxError> {
    // Before anything slow: a database that does not answer can hold up startup.
    let mut shutdown = Box::pin(shutdown_signal()?);

    let config = Config::from_env()?;
    info!(
        version = env!("CARGO_PKG_VERSION"),
        dns_addr = %config.dns_addr,
        http_port = config.http_port,
        data_dir = %config.data_dir.display(),
        "starting"
    );
    for warning in &config.warnings {
        warn!("{warning}");
    }

    let app = tokio::select! {
        app = App::start(&config) => app?,
        () = &mut shutdown => {
            info!("stopped");
            return Ok(());
        }
    };
    shutdown.await;
    app.stop().await;
    info!("stopped");
    Ok(())
}

/// Installs the handlers right away and returns a future that resolves on
/// Ctrl-C, or on the SIGTERM that systemd and Docker send.
fn shutdown_signal() -> io::Result<impl Future<Output = ()> + Send + 'static> {
    #[cfg(unix)]
    {
        use signal::unix::{SignalKind, signal};
        let mut sigint = signal(SignalKind::interrupt())?;
        let mut sigterm = signal(SignalKind::terminate())?;
        Ok(async move {
            tokio::select! {
                _ = sigint.recv() => {}
                _ = sigterm.recv() => {}
            }
        })
    }
    #[cfg(not(unix))]
    Ok(async {
        let _ = signal::ctrl_c().await;
    })
}
