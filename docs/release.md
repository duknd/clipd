# Releasing clipd

Releases are built by `.github/workflows/release.yml`.

## Cut a Release
1. Set the new version in `[workspace.package]` of `Cargo.toml`, then refresh the lock file: `cargo update --workspace`.
2. Commit, then tag and push:
   ```bash
   git tag v0.1.1
   git push origin master v0.1.1
   ```
3. The workflow builds every package, installs each one in a clean job (`scripts/smoke-test-install.sh`), and publishes a GitHub release with `SHA256SUMS` and generated notes. It fails before publishing when the tag does not match the version in `Cargo.toml`.

## Release Assets
| Asset | Built on | Notes |
|---|---|---|
| `clipd_<ver>-1_amd64-jammy.deb` | Ubuntu 22.04 | GTK 4.6, no layer-shell; also fits 24.04 and Debian 12 |
| `clipd_<ver>-1_amd64-layershell.deb` | Ubuntu 26.04 | Depends on `libgtk4-layer-shell0` |
| `clipd-<ver>-1.x86_64.rpm` | Fedora (latest) | Layer-shell build |
| `clipd-linux-x86_64.tar.gz` | Ubuntu 22.04 | Portable; installs to `/usr/local` |
| `SHA256SUMS` | | Checked by `scripts/install.sh` |

`scripts/install.sh` finds packages by these name patterns in `SHA256SUMS`, so keep them when changing the workflow.

## Test Builds Without Publishing
Run the workflow by hand (Actions → Release → Run workflow, or `gh workflow run release.yml --ref master`). The packages appear as workflow artifacts and no release is created.
