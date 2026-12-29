# Deployment

This is a single-user local app. The server listens on 127.0.0.1 only and has no TLS. **Do not expose it to a network or the internet**, including through a reverse proxy: the Host check will refuse it, and it was not designed for that.

## Run
`scripts/install.sh` (or `install.ps1`), then start the binary from the project folder.

On Linux, `deployments/ai-visual-teacher.service` runs it as a user service:

```sh
cp deployments/ai-visual-teacher.service ~/.config/systemd/user/
systemctl --user enable --now ai-visual-teacher
```

## Environment
`AVT_CONFIG` (configs/models.toml), `AVT_DATA` (data), `AVT_PORT` (3000), `AVT_TTS` (espeak-ng), `RUST_LOG`.

## Audio downloads
Install `espeak-ng` and make sure it is on PATH, or set `AVT_TTS`.

## Backup and reset
Stop the app and copy `data/`. Forgot the password: delete `data/password.hash`.

## Dependency audit
`cargo install cargo-audit && cargo audit`. At packaging: no known vulnerabilities; 4 warnings for unmaintained libraries (anymap2, bincode, proc-macro-error via Yew; ttf-parser via the PDF reader).
