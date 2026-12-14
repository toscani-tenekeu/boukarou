//! `boukarou-server`: the panel (no argument, or `serve`), or the `boukarou` command line
//! (`init`, `reset-admin-password [--prompt]`, `reset-password`, `users`, `set-public-host`, `info`).

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("serve") => {
            tracing_subscriber::fmt()
                .with_env_filter(
                    tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
                )
                .with_writer(std::io::stderr)
                .with_target(false)
                .init();
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .unwrap_or_else(|e| {
                    eprintln!("Cannot start: {e}");
                    std::process::exit(1)
                });
            if let Err(e) = runtime.block_on(boukarou::server::run()) {
                eprintln!("{e:#}");
                std::process::exit(1);
            }
        }
        // Nothing should keep a one-shot command alive.
        Some(_) => std::process::exit(boukarou::cli::run(&args)),
    }
}
