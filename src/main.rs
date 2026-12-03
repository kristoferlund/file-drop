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
            if let Ok(url) = url::Url::parse(&config.app.url)
                && let Some(host) = url.host_str()
                && let Some(hosts) = trusted_hosts(host, &aliases)
            {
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

fn trusted_hosts<'a>(host: &'a str, aliases: &'a str) -> Option<Vec<&'a str>> {
    let mut hosts: Vec<_> = aliases
        .split(',')
        .map(str::trim)
        .filter(|host| !host.is_empty())
        .collect();
    if matches!(host, "localhost" | "127.0.0.1" | "[::1]") {
        hosts.extend(["localhost", "127.0.0.1", "[::1]"]);
    }
    if let Some((short, tailnet)) = host
        .strip_suffix(".ts.net")
        .and_then(|name| name.split_once('.'))
        && !short.is_empty()
        && !tailnet.is_empty()
        && !tailnet.contains('.')
    {
        hosts.push(short);
    }
    if hosts.is_empty() {
        return None;
    }
    hosts.push(host);
    Some(hosts)
}

#[cfg(test)]
mod tests {
    use super::trusted_hosts;

    #[test]
    fn magic_dns_names_get_a_short_alias_without_local_configuration() {
        assert_eq!(
            trusted_hosts("server.example-tailnet.ts.net", ""),
            Some(vec!["server", "server.example-tailnet.ts.net"]),
        );
        assert_eq!(trusted_hosts("files.example.com", ""), None);
        assert_eq!(trusted_hosts("example-tailnet.ts.net", ""), None);
    }
}
