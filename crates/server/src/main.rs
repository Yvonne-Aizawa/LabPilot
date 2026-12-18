//! Uitvoerbaar toegangspunt voor de LabPilot-server.

use std::{
    env, io,
    net::{IpAddr, SocketAddr},
    str::FromStr,
};
use tokio::net::TcpListener;

fn setting<T: FromStr>(name: &str, default: T, expected: &str) -> io::Result<T> {
    let Some(value) = env::var_os(name) else {
        return Ok(default);
    };
    value.to_str().and_then(|s| s.parse().ok()).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{name}: verwacht {expected}"),
        )
    })
}

#[tokio::main]
async fn main() -> io::Result<()> {
    if let Some(argument) = env::args_os().nth(1) {
        if argument == "--version" {
            println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
        }
        return Ok(());
    }

    tracing_subscriber::fmt()
        .json()
        .with_max_level(tracing::Level::INFO)
        .init();
    let host = setting(
        "LABPILOT_HOST",
        IpAddr::from([127, 0, 0, 1]),
        "een IPv4- of IPv6-adres",
    )?;
    let port = setting("LABPILOT_PORT", 8080u16, "een poortnummer van 0 tot 65535")?;
    let address = SocketAddr::new(host, port);
    let database_url = setting(
        "LABPILOT_DATABASE_URL",
        labpilot_database::DEFAULT_URL.to_owned(),
        "een SQLite-URL",
    )?;
    let database = labpilot_database::open(&database_url)
        .await
        .map_err(|err| {
            io::Error::other(format!(
                "Initialiseren of migreren van de SQLite-database mislukt: {err}"
            ))
        })?;
    let listener = TcpListener::bind(address).await.map_err(|err| {
        io::Error::new(err.kind(), format!("Luisteren op {address} mislukt: {err}"))
    })?;

    #[cfg(unix)]
    let shutdown = {
        use tokio::signal::unix::{signal, SignalKind};
        let mut interrupt = signal(SignalKind::interrupt())?;
        let mut terminate = signal(SignalKind::terminate())?;
        async move {
            tokio::select! { _ = interrupt.recv() => (), _ = terminate.recv() => () }
        }
    };
    #[cfg(not(unix))]
    let shutdown = async {
        tokio::signal::ctrl_c()
            .await
            .expect("Ctrl+C-handler mislukt")
    };

    tracing::info!(address = %listener.local_addr()?, "Server gestart");
    axum::serve(listener, labpilot_server::router())
        .with_graceful_shutdown(async {
            shutdown.await;
            tracing::info!("Lopende verzoeken afronden");
        })
        .await?;
    database.close().await;
    tracing::info!("Server afgesloten");
    Ok(())
}
