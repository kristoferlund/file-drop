# File Drop

I built File Drop to try out the new [Laravel for Rust](https://laravel.com/blog/introducing-laravel-for-rust) beta. It’s a minimal app I run in Docker on my own server and access over my Tailscale network.

I can take a photo or choose a file on my phone, then tap a named folder to send it straight to the server. Laravel renders the pages with Jinja, and a little browser JavaScript handles camera capture, previews, and upload feedback. The Docker image is a single binary with the views and PWA assets embedded. There’s no database or frontend build step.

## Run with Docker

```sh
git clone https://github.com/kristoferlund/file-drop.git
cd file-drop
docker compose up -d --build
```

Open [http://localhost:3000](http://localhost:3000) on the server. **Inbox** is ready on first launch. Docker creates and keeps two volumes: `inbox` for uploads and `state` for the settings file (`/state/config.json` in the container). No `.env` or host directory is needed. If port `3000` is taken, put `FILE_DROP_PORT=3091` in `.env`, recreate the container, and open `http://localhost:3091`.

If you prefer `docker run`, build the same image and attach two named volumes:

```sh
docker build -t file-drop .
docker run -d --name file-drop --restart unless-stopped \
  -p 127.0.0.1:3000:3000 -v file-drop-inbox:/inbox -v file-drop-state:/state file-drop
```

### Open it from your phone over Tailscale

On the server, with Tailscale installed and connected:

```sh
tailscale serve --bg 3000
```

Use the local port you chose if it differs from `3000`. Add the URL printed by Tailscale to `.env` as `FILE_DROP_URL` (include the scheme and any port), then run `docker compose up -d` again. File Drop accepts both the full `machine.tailnet.ts.net` hostname and its short MagicDNS name automatically. Set `FILE_DROP_HOST_ALIASES` to a comma-separated list only if you use other hostnames. With HTTPS, Android Chrome can install File Drop from its browser menu.

File Drop has no login. Anyone who can reach the app can upload files and change destinations. Compose publishes the port on loopback; use Tailscale Serve and grant access only to the intended people or devices in your tailnet policy.

## Set up destinations

The gear opens **Destinations**. Give a destination any title and enter the full path of an existing folder. The form lists the allowed starting paths. By default, those paths are `/inbox` and its subfolders. Removing a destination leaves the folder and files on disk.

To enter an existing host path, mount its parent directory **once**, at the same path inside Docker, and add it to `FILE_DROP_EXTRA_ROOTS`. For example, to allow `/srv/documents/receipts` and any other folder under `/srv/documents`, create `compose.override.yaml` next to `compose.yaml`:

```yaml
services:
  file-drop:
    environment:
      FILE_DROP_EXTRA_ROOTS: '["/srv/documents"]'
    volumes:
      - type: bind
        source: /srv/documents
        target: /srv/documents
        bind:
          create_host_path: false
```

Replace `/srv/documents` with your own absolute path. Run `docker compose up -d` to apply the change. From then on, paste any existing path under that directory into Settings; no per-folder mounts are needed. For several parent directories, mount each one and list them all in the JSON array. The container runs as UID/GID `1000:1000`; that user needs write permission in the destination.

### Store Inbox and settings in host directories

If you prefer regular host folders to Docker volumes, create `inbox` and `state` next to `compose.yaml`, then set the service's volumes in `compose.override.yaml`:

```yaml
services:
  file-drop:
    user: "1000:1000" # Change to the owner of the host directories.
    volumes:
      - ./inbox:/inbox
      - ./state:/state
```

For an existing installation that already uses `./inbox` and `./state`, add this override **before upgrading** to keep using your existing uploads and destinations. If you also use extra host folders, combine both examples under the same `file-drop` service.

File Drop saves settings immediately in `/state/config.json`. For manual configuration, see [`config.example.json`](config.example.json). Stop File Drop before editing the file and mount its containing directory so File Drop can replace the file atomically.

## Develop locally

```sh
cargo run --locked
```

Open `http://127.0.0.1:8000`. Native runs create an `inbox` and `state/config.json` relative to the working directory. Use `FILE_DROP_ROOT` to change the default upload root, `FILE_DROP_EXTRA_ROOTS` to allow destinations under other existing directories, `FILE_DROP_CONFIG` to change the JSON file location, or `SERVER_HOST` and `SERVER_PORT` to change the listener. The health endpoint is `GET /up`.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Files are limited to 20 MiB each. File Drop checks JPEG, PNG, WebP, HEIC/HEIF, and PDF signatures, then writes the original bytes with a generated `YYYY-MM-DD-UUID` filename and the detected extension. It does not decode or re-encode uploads. Uploading requires a live connection; there is no offline queue.
