use anyhow::Result;
use ma_veille::{brew, config::Config, db::Db, rss};

#[tokio::main]
async fn main() -> Result<()> {
    let config = Config::load()?;
    let db = Db::open()?;

    eprintln!("[daemon] Starting ma-veille daemon");

    let feeds = config.enabled_feeds().into_iter().cloned().collect::<Vec<_>>();
    let poll_interval = config.app.poll_interval_secs;
    let brew_enabled = config.brew.enabled;

    let db_rss = Db::open()?;
    let rss_handle = if !feeds.is_empty() {
        let handle = tokio::spawn(async move {
            if let Err(e) = rss::run_rss_task(feeds, db_rss, poll_interval).await {
                eprintln!("[rss] Fatal: {}", e);
            }
        });
        Some(handle)
    } else {
        eprintln!("[daemon] No feeds configured — skipping RSS poller");
        None
    };

    let brew_handle = if brew_enabled {
        let db_brew = Db::open()?;
        Some(tokio::task::spawn_blocking(move || {
            if let Err(e) = brew::run_brew_watcher(db_brew) {
                eprintln!("[brew] Fatal: {}", e);
            }
        }))
    } else {
        eprintln!("[daemon] Brew watcher disabled");
        None
    };

    // Wait for either task to finish (they run indefinitely under normal operation)
    tokio::select! {
        _ = async { if let Some(h) = rss_handle { let _ = h.await; } } => {},
        _ = async { if let Some(h) = brew_handle { let _ = h.await; } } => {},
    }

    drop(db);
    Ok(())
}
