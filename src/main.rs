mod folders;
mod web;

use std::{env, process::ExitCode};

use laravel::Application;
use laravel::crypt::Encrypter;
use laravel::http::middleware::LimitUploads;

use folders::Folders;

fn main() -> ExitCode {
    let folders = match Folders::open() {
        Ok(folders) => folders,
        Err(error) => {
            eprintln!("File Drop could not start: {error:#}");
            return ExitCode::FAILURE;
        }
    };

    let aliases = env::var("FILE_DROP_HOST_ALIASES").unwrap_or_default();
    Application::configure()
        .with_config(|config, _| {
            if config.app.key.as_deref().is_none_or(str::is_empty) {
                config.app.key = Some(Encrypter::generate_key(config.app.cipher));
            }
            config.server.max_file_uploads = 1;
        })
        .with_services(move |services| {
            services.instance(folders);
        })
        .with_middleware(move |middleware, config| {
            let aliases = aliases
                .split(',')
                .map(str::trim)
                .filter(|host| !host.is_empty());
            let mut hosts: Vec<_> = aliases.collect();
            if !hosts.is_empty()
                && let Ok(url) = url::Url::parse(&config.app.url)
                && let Some(host) = url.host_str()
            {
                hosts.push(host);
                middleware.trust_hosts(hosts);
            }
        })
        .with_views(|views, _| {
            views.namespace("drop", laravel::embed!("resources/views"));
        })
        .with_routing(|routing, _| {
            routing
                .web(|route| {
                    route.get("/", web::index);
                    route.get("/settings", web::settings);
                    route.post("/settings", web::save_settings);
                    route
                        .post("/api/upload", web::upload)
                        .middleware(LimitUploads::bytes(
                            web::MAX_FILE_BYTES as usize + 64 * 1024,
                        ));
                })
                .health("/up");
            routing.routes(web::assets);
        })
        .run()
}
