# File Drop

File Drop sends photos and PDFs from your phone straight to named folders on your own server. Open the app, take a photo or choose a file, then tap a destination to send it.

Built with the official [Laravel for Rust](https://laravel.com/blog/introducing-laravel-for-rust) beta and its server-rendered Jinja views. A little browser JavaScript adds native camera capture, preview, and upload feedback. The Docker image contains a single binary with the views and PWA assets embedded. No database or frontend build is required.

## Run on your server

```sh
git clone https://github.com/kristoferlund/file-drop.git
cd file-drop
mkdir -p inbox state
FILE_DROP_UID="$(id -u)" FILE_DROP_GID="$(id -g)" docker compose up -d --build
```

Open `http://127.0.0.1:3000` on the server. File Drop creates `state/config.json` with one **Inbox** destination on first launch. Compose runs the app as the UID/GID you supply (default `1000:1000`). That user needs write access to `state` and the destination folders.

### Open it from your phone over Tailscale

On the server, with Tailscale installed and connected:

```sh
tailscale serve --bg 3000
```

Open the HTTPS URL printed by Tailscale on a device in your tailnet. In Chrome on Android, open the browser menu and select **Install app** or **Add to Home screen**. To mark session cookies HTTPS-only, put `FILE_DROP_URL=https://<your-machine>.<your-tailnet>.ts.net` into `.env` and rerun `docker compose up -d` with the same UID/GID. You can also keep `FILE_DROP_UID` and `FILE_DROP_GID` in `.env`.

File Drop has no login. Anyone who can reach the app can upload files and change destinations. Compose publishes the port on loopback; use Tailscale Serve and grant access only to the intended people or devices in your tailnet policy.

If you also open File Drop by its short MagicDNS name, set `FILE_DROP_HOST_ALIASES` in `.env` to that name (for example, `FILE_DROP_HOST_ALIASES=my-server`) and recreate the container. Use comma-separated hostnames without schemes or ports for multiple aliases. The hostname in `FILE_DROP_URL` is still accepted.

## Set up destinations

Create directories on the host first, for example:

```sh
mkdir -p inbox/bookkeeping inbox/personal
```

Tap the cogwheel in File Drop. Under **Add a folder**, enter any title, such as **Bookkeeping inbox**, and use `/inbox/bookkeeping` as the server path. Docker mounts the host's `./inbox` at `/inbox`, so any existing subfolder is available from Settings. To use a different directory as the default inbox, set `FILE_DROP_INBOX=/srv/file-drop` in `.env` and recreate the container.

The settings page lets you add, edit, or remove destinations. Removing one only removes it from the list; its files stay on disk. Settings are saved immediately in `state/config.json`. To manage the same file by hand, stop File Drop before editing it, then start it again:

```json
{
  "folders": [
    { "title": "Bookkeeping inbox", "path": "/inbox/bookkeeping" },
    { "title": "Personal documents", "path": "/inbox/personal" }
  ]
}
```

Back up the `state` directory and the destination folders as needed. When mounting the configuration yourself, bind-mount its containing directory so File Drop can replace the JSON file atomically.

### Use existing paths on the host

To enter paths like `/srv/documents/receipts` directly in Settings, mount their parent directory once at the same path inside Docker. For example, add this to `compose.override.yaml`:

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

Run `docker compose up -d` to apply the change (or `docker compose up -d --build` if upgrading from an older checkout). After that, you can add or edit any existing destination under `/srv/documents` in the web interface without changing Docker. For multiple parent directories, mount each and include all of their absolute paths in the JSON array. `/inbox` remains available.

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
