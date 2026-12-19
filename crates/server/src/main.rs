//! Uitvoerbaar toegangspunt voor de LabPilot-server.

use std::{
    env, io,
    net::{IpAddr, SocketAddr},
    str::FromStr,
    time::Duration,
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

async fn open_database() -> io::Result<sqlx::SqlitePool> {
    let database_url = setting(
        "LABPILOT_DATABASE_URL",
        labpilot_database::DEFAULT_URL.to_owned(),
        "een SQLite-URL",
    )?;
    labpilot_database::open(&database_url).await.map_err(|err| {
        io::Error::other(format!(
            "Initialiseren of migreren van de SQLite-database mislukt: {err}"
        ))
    })
}

#[tokio::main]
async fn main() -> io::Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let admin = match args.as_slice() {
        [flag, ..] if flag == "--version" => {
            println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        [command, username] if command == "init-admin" => {
            Some(username.to_str().ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Gebruikersnaam moet UTF-8 zijn",
                )
            })?)
        }
        [] => None,
        [command, ..] if command == "init-admin" => {
            return Err(io::Error::other(
                "Gebruik: labpilot-server [--version | init-admin GEBRUIKERSNAAM]",
            ))
        }
        _ => return Ok(()),
    };
    tracing_subscriber::fmt()
        .json()
        .with_max_level(tracing::Level::INFO)
        .init();
    if let Some(username) = admin {
        let database = open_database().await?;
        let password = rpassword::prompt_password("Wachtwoord: ")?;
        return labpilot_server::auth::init_admin(&database, username, password).await;
    }
    let host = setting(
        "LABPILOT_HOST",
        IpAddr::from([127, 0, 0, 1]),
        "een IPv4- of IPv6-adres",
    )?;
    let port = setting("LABPILOT_PORT", 8080u16, "een poortnummer van 0 tot 65535")?;
    let address = SocketAddr::new(host, port);
    let database = open_database().await?;
    let secure = setting("LABPILOT_SECURE_COOKIE", false, "true of false")?;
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

    labpilot_server::jobs::recover(&database)
        .await
        .map_err(io::Error::other)?;
    tracing::info!(address = %listener.local_addr()?, "Server gestart");
    let (stop_worker, mut stopping) = tokio::sync::oneshot::channel();
    let worker_pool = database.clone();
    let worker = tokio::spawn(async move {
        use labpilot_providers::{Scenario, SimulatedProvider};
        let provider = SimulatedProvider::new(Scenario::Success);
        while matches!(
            stopping.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Empty)
        ) {
            match labpilot_server::jobs::run_one(&worker_pool, &provider).await {
                Ok(true) => continue,
                Ok(false) => (),
                Err(_) => tracing::warn!("Verwerken van de taakwachtrij mislukt"),
            }
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
    });
    let cleanup_pool = database.clone();
    let cleanup = tokio::spawn(async move {
        loop {
            if labpilot_server::auth::cleanup(&cleanup_pool).await.is_err() {
                tracing::warn!("Opruimen van verlopen sessies mislukt");
            }
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        }
    });
    let app = labpilot_server::router(database.clone(), secure);
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async {
        shutdown.await;
        tracing::info!("Lopende verzoeken afronden");
    })
    .await?;
    let _ = stop_worker.send(());
    labpilot_server::jobs::finish_worker(worker, Duration::from_secs(5)).await;
    cleanup.abort();
    database.close().await;
    tracing::info!("Server afgesloten");
    Ok(())
}
