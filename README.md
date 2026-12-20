<div align="center">
  <img src="frontend/icons/biblizap-snowball-round-fill.svg" alt="BibliZap logo" width="112" />
  <h1>Biblizap Server</h1>
  <p>A self-contained server and frontend application for performing multi-level snowball searches on academic literature using the Lens.org API.</p>
  <p>
    <a href="https://github.com/BibliZap/biblizap-server/releases/latest">Releases</a> ·
    <a href="CHANGELOG.md">Changelog</a> ·
    <a href="https://biblizap.org">biblizap.org</a>
  </p>
</div>

## Project Description

Biblizap is a tool designed to help researchers find relevant academic papers by performing "snowball" searches. Starting from seed papers identified by DOIs or PMIDs, it recursively explores their references (downward citations) and the papers that cite them (upward citations) up to a specified depth. It ranks candidate records by descending citation-path score, with ascending Lens ID as a deterministic tie-breaker.

This repository contains the backend server (built with Rust and Actix-web) and the frontend web application (built with Rust and Yew) that provides a user interface for the snowball search functionality.

The [browser extension](extension/README.md) shares one source across Firefox and
Chrome. Run `./extension/package.sh` to build both extension packages.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="doc/assets/BibliZapFig1.1-dark.svg" />
    <img src="frontend/icons/BibliZapFig1.1.svg" alt="Bidirectional citation searching diagram" width="100%" />
  </picture>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="doc/assets/BibliZapFig1.2-dark.svg" />
    <img src="frontend/icons/BibliZapFig1.2.svg" alt="Scoring and ranking across all depths diagram" width="100%" />
  </picture>
</p>

## Published evaluation and reporting

Bentegeac R, Le Guellec B, Leblanc V, et al. BibliZap: An Exploratory Evaluation of an Automated Multi-Level Citation Searching Tool for Systematic and Rapid Reviews. *Research Synthesis Methods*. 2026;17(4):816–829. [https://doi.org/10.1017/rsm.2026.10079](https://doi.org/10.1017/rsm.2026.10079).

Using BibliZap in a review? See [How to report a BibliZap search](https://biblizap.org/how-it-works#how-to-report-a-biblizap-search) for copy-ready Methods and Results examples and the parameters to document.

<!-- Add the JEPH article here only after it has been published. -->

## Getting Started

### Prerequisites

- **Rust and Cargo** – Install via [rustup](https://rustup.rs):
    ```bash
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
    ```
    After installation, ensure Cargo is available:
    ```bash
    cargo --version
    ```

- **WASM target for Rust** – Required to compile the frontend to WebAssembly:
    ```bash
    rustup target add wasm32-unknown-unknown
    ```

- **Trunk** – Used to build the Yew frontend:
    ```bash
    cargo install trunk
    ```

- **Lens.org API key** – Required for accessing citation data:  
    [Get your API key here](https://www.lens.org/lens/user/api-key)

### Installation

1. Clone the repository:
    ```bash
    git clone https://github.com/BibliZap/biblizap-server
    ```

2. Navigate to the project directory:
    ```bash
    cd biblizap-server
    ```

3. Build both frontend and backend:
    ```bash
    ./build.sh --release
    ```

    To produce a portable static Linux binary (`x86_64-unknown-linux-musl`, requires `musl-tools` and `rustup target add x86_64-unknown-linux-musl`):
    ```bash
    ./build.sh --release --target x86_64-unknown-linux-musl
    ```

    To cross-compile a standalone Windows binary (`x86_64-pc-windows-gnu`, requires `mingw-w64` and `rustup target add x86_64-pc-windows-gnu`):
    ```bash
    ./build.sh --release --target x86_64-pc-windows-gnu
    ```
    Output: `target/x86_64-pc-windows-gnu/release/biblizap-server.exe` (works out of the box with the default local SQLite database or PostgreSQL).

    This script will:
    - Build the Yew frontend with `trunk build --release --cargo-profile wasm-release` (`wasm-opt -Oz`)
    - Update `frontend/dist` only when the generated assets differ
    - Compile the Actix backend with `cargo build --release` using the
      versioned SQLx offline query metadata; no build-time database is required

    When a `sqlx::query!` invocation or the database schema changes, regenerate
    the `.sqlx` metadata against an up-to-date development database with
    `cargo sqlx prepare` and commit the resulting files.

4. Optional: install system service

If you want the server installed as a systemd service and run without privileges, use the provided `install.sh` script.

Build and run the interactive installer:

```bash
./build.sh --release
sudo ./install.sh
```

The installer:

- Creates a system group and user `biblizap` (no login).
- Installs the binary at `/usr/bin/biblizap-server`.
- Prompts for the API key and database URL (defaults to `sqlite:///var/lib/biblizap/biblizap.db`) without echoing secrets.
- Writes `/etc/biblizap/biblizap.toml` with mode `600` and owner `biblizap`.
- Installs the checked-in systemd unit, reloads systemd, enables the service, and
  starts it.

Existing configuration is preserved during upgrades. Use
`sudo ./install.sh --reconfigure` to replace it; the installer creates a backup
first. Use `--binary PATH` if the release binary is in a different location.
Pass `--nginx` (optionally with `--domain DOMAIN`) and/or `--fail2ban` to also
apply the checked-in Nginx and fail2ban configurations via
[`deploy/install-nginx.sh`](deploy/install-nginx.sh) and
[`deploy/install-fail2ban.sh`](deploy/install-fail2ban.sh).

To check service status after install:

```bash
systemctl status biblizap.service
journalctl -u biblizap.service -f
```

To make configuration changes edit `/etc/biblizap/biblizap.toml` (it is created with mode 600) and then restart the service:

```bash
sudo systemctl daemon-reload
sudo systemctl restart biblizap.service
```

### Configuration

The server configuration precedence is highest to lowest:

1. Command-line flags (CLI)
2. `BIBLIZAP_` environment variables
3. `./biblizap.toml`
4. User config: `$XDG_CONFIG_HOME/biblizap/biblizap.toml` or `$HOME/.config/biblizap/biblizap.toml` (Windows: `%APPDATA%\biblizap\biblizap.toml` or `%USERPROFILE%\.config\biblizap\biblizap.toml`)
5. System config: `/etc/biblizap/biblizap.toml` (Windows: `%PROGRAMDATA%\biblizap\biblizap.toml`)

Passing `--config PATH` disables file discovery and loads that explicit TOML file.
Environment variables and CLI options still override its values. Keep a TOML file
containing API keys or database URLs at mode `600`.

Configuration keys available in the TOML file:

- `bind_address` (string) — address to bind the HTTP server, e.g. `"127.0.0.1"`
- `port` (integer) — port to listen on, e.g. `35642`
- `lens_api_key` (string) — your Lens.org API key (keep file mode 600 if populated)
- `database_url` (string, optional) — SQLite or PostgreSQL URL for application and cache tables (defaults to `sqlite://biblizap.db` when unset)
- `use_cache` (boolean, default `true`) — set to `false` (or pass `--no-cache`) to disable database caching
- `openalex_dump_path` (string) — optional path to an OpenAlex gzipped JSON/JSONL dump file or dump directory

Examples:

`/etc/biblizap/biblizap.toml` (generated by installer):

```toml
bind_address = "127.0.0.1"
port = 35642
lens_api_key = "REPLACE_WITH_YOUR_LENS_KEY"
database_url = "sqlite:///var/lib/biblizap/biblizap.db" # or "postgres://biblizap:password@localhost/biblizap"
# use_cache = false
openalex_dump_path = "/data/openalex/works/part_000.gz"
```

The legacy `DATABASE_URL` environment variable remains supported as a fallback.
New deployments should use `database_url` in TOML or
`BIBLIZAP_DATABASE_URL`.

### Running the Server

You can run the compiled executable directly, or install it as a systemd service using `install.sh` (recommended on systems with systemd).

Run the binary directly with an explicit configuration file:

```bash
./target/release/biblizap-server --config ./biblizap.toml
```

Defaults: bind_address=127.0.0.1, port=35642. The server will listen on the
configured address and port; if you omit flags, values are discovered using the
precedence shown above and in `--help`.

### Reverse Proxy (Nginx)

The Nginx configuration used for the main `biblizap.org` instance is provided at
[`deploy/biblizap.nginx.conf`](deploy/biblizap.nginx.conf) and can be adapted as an
example for other instances (replace `biblizap.org` and the TLS certificate paths,
and remove the `app.biblizap.org` redirect blocks if not needed):

- Proxies to `127.0.0.1:35642` and matches the 2 MiB corpus upload limit (`client_max_body_size 2m`)
- Extends `proxy_read_timeout` and applies in-memory rate limiting (`limit_req_zone`) on `/api` and `/api/corpus/enrich/`
- Logs only `4xx`/`5xx` responses in `access_log` so normal `2xx`/`3xx` requests do not write client IP addresses to disk
- Pairs with [`deploy/biblizap.fail2ban.conf`](deploy/biblizap.fail2ban.conf) (`/etc/fail2ban/jail.d/biblizap.conf`) for `biblizap-limit-req` and `biblizap-botsearch` jails without mixing in host-level jails

Once Let's Encrypt certificates are provisioned for your domain, you can install
or update both configurations either via `sudo ./install.sh --nginx --fail2ban`
(adding `--domain your.domain.org` if not `biblizap.org`) or standalone:

```bash
sudo ./deploy/install-nginx.sh
sudo ./deploy/install-fail2ban.sh
```

### Building the OpenAlex Database

The OpenAlex database is built with a separate CLI so the web server stays focused on serving the app:

```bash
./target/release/biblizap-openalex import \
  --dump-path /data/openalex/works/part_000.gz \
  --database-url postgres://biblizap:password@localhost/biblizap
```

The importer reads `openalex_dump_path` from `biblizap.toml`. It writes to the app database from `DATABASE_URL`, unless `--database-url` is provided.

To see the help text (includes config-file locations and precedence):

```bash
./target/release/biblizap-server --help
```

Once the server is running, open the frontend in your browser at the configured address and port, for example:

```
http://127.0.0.1:35642
```

## API Documentation

The main search API is exposed as a POST endpoint at `/api`.
It expects a JSON body with the following structure:

```json
{
  "output_max_size": "100",
  "depth": 2,
  "input_id_list": ["10.1016/j.cell.2020.01.040", "32109876"],
  "search_for": "Both",
  "exclude_corpus_hashes": ["<64-character corpus hash>"]
}
```

`search_for` can also be `"References"` or `"Citations"`. The optional
`exclude_corpus_hashes` array contains hashes returned by
`POST /api/corpus/upload`; omit it or use `[]` when no exclusion lists are
needed. Use `"All"` for an unlimited `output_max_size`. The server ranks
candidate records by descending citation-path score, with ascending Lens ID
breaking ties. It then removes records whose DOIs match the exclusion lists
before applying `output_max_size`, filling from lower-ranked candidates when
needed. Exclusions do not change citation traversal or scores; records without
a matching DOI remain eligible. Fewer than the requested number may be returned
if no more candidates are available. The response is a JSON array of article
objects.

### Health check

`GET /health` checks that the web server can query both the tracking and Lens cache
PostgreSQL databases. It returns:

- HTTP `200` with `{"status":"ok"}` when both databases respond.
- HTTP `503` with `{"status":"unavailable"}` when either database fails or the
  checks take longer than three seconds.

The response deliberately excludes internal error details. Check the server logs
for the failed database and error.

## External health monitor

The `biblizap-monitor` binary is intended to run on a different server. By default,
it requests the public health URL every 30 seconds with a 10-second timeout. It
sends an SMTP outage email after two consecutive failures and a recovery email
after the endpoint becomes healthy again. Failed email deliveries are retried on
the next check; repeated health failures do not produce repeated emails once an
outage alert has been delivered.

Build it with:

```bash
cargo build --release -p biblizap-monitor
```

On the monitoring server, run the interactive installer as root:

```bash
sudo ./install-monitor.sh
```

It installs the binary at `/usr/bin/biblizap-monitor`, prompts for the health URL
and SMTP settings, writes the configuration with mode `0600`, installs the
systemd unit, enables it, and starts the service. Existing configuration is kept
during upgrades; use `sudo ./install-monitor.sh --reconfigure` to replace it.

Use `--binary PATH` when the release binary is located somewhere other than
`./target/release/biblizap-monitor`. The configuration example remains available
at `biblizap-monitor.example.toml` for manual installations.

The default SMTP mode is required STARTTLS, normally used on port 587. Set
`smtp.tls_mode = "implicit"` for implicit TLS, normally on port 465. Multiple alert
recipients can be listed in the `alerts.to` TOML array. Plaintext SMTP is not
supported.

The last successfully announced service state is stored in
`/var/lib/biblizap-monitor/state`. While the service remains down, no additional
outage emails are sent—even if the monitor restarts. A successful check after an
announced outage sends one recovery email and records the service as up again.

The monitor accepts `--config PATH`. Without it, the monitor searches the current
directory, the XDG configuration directory, and `/etc/biblizap-monitor` using the
same precedence as the server. Configuration values can be overridden with
`BIBLIZAP_MONITOR_` environment variables using `__` for nested keys—for example,
`BIBLIZAP_MONITOR_SMTP__PASSWORD`.

Monitor logs are available with:

```bash
journalctl -u biblizap-monitor.service -f
```

## Contributing

Contributions are welcome! Please check the [GitHub repository](https://github.com/BibliZap/BibliZap) for guidelines on how to contribute, report issues, or suggest features.

## License

This project is licensed under the MIT License - see the [LICENSE](LICENSE) file for details.

## Contact

For questions or support, please refer to the contact information provided in the web application's "Contact" page or open an issue on the GitHub repository.
