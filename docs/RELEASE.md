# Source release checklist

## Before creating a public repository

- The name CommaDock and MIT license for the original application code were approved.
  Check brand conflicts independently; name availability in search is not trademark clearance.
- Start from the intended source files only: app/Cargo.toml, app/Cargo.lock, app/build.rs, app/src/*.rs,
  app/assets (review branding files), core/Cargo.toml, core/Cargo.lock, core/src, docs,
  scripts/setup_assets.py, scripts/assets.lock.json, scripts/requirements-setup.txt,
  scripts/build.ps1, scripts/verify.ps1, README, gitignore, and selected CI configuration. Exclude all discarded
  .bak files, scratch screenshots/logs, personal settings, test fixtures and transfers.
- Check staged file list and staged diff before commit; never stage an entire development
  folder blindly. Scan tracked text for secrets and private absolute paths. Verify no binary
  other than intentional original logo files is staged. No user text, credentials, or
  local machine logs belong in Git.
- Confirm all notices: see THIRD_PARTY.md.
- Check that the selected license text applies to original code, not third-party assets.

## Build and verification

Follow README. Run `scripts/verify.ps1` for the two locked unit-test suites, or `scripts/verify.ps1 -Integration` for the model tests and native self-test. Use `-Offline` once Cargo dependencies are cached. With setup complete,
run the native self-test (uses models and Windows dictionaries) and verify direct replacement
in actual editable fields, not just engine results. Test a read-only selection, passwords,
changed selection/focus, popup dismissal, settings persistence, and tray Exit.
Test Windows 10 22H2/11 x64, at least 100% and 150% scaling. Cases not exercised must be
listed as unverified. For CI, use a Windows x64 runner with the documented Rust toolchain,
Visual Studio C++ Build Tools, Windows SDK and no private paths. The unit test jobs
need no model downloads; a separate optional integration job can invoke the asset setup
and self-test. A CI recipe still needs to actually run before a green badge is claimed.

## Publishing a release the updater will accept

- The tag must be `v<major>.<minor>.<patch>` and match `app/Cargo.toml`; `CHANGELOG.md` needs a
  matching `## <version>` section. `scripts/check-release-version.ps1 -Tag vX.Y.Z` verifies both
  and `.github/workflows/release-check.yml` runs it on tag push.
- Upload the installer under the exact asset name `CommaDock-Setup-<version>-x64.exe` together
  with `SHA256SUMS.txt`. The updater only trusts a release asset whose `digest` (or the checksum
  file entry) is a lowercase SHA-256, and refuses a release without one.
- The asset must be downloadable from `https://github.com/M1NATON/CommaDock/releases/download/...`;
  the updater rejects other hosts and redirects to unknown hosts.
- Keep the version numeric: prerelease tags are ignored by the updater.

## Later binary release

Package only the tested executable, original logo/metadata, setup or verified runtime as
appropriate, license/notice inventory and instructions. Do not copy the development folder
or include user-specific build caches. A portable binary release requires complete
third-party license compliance and corresponding source availability; see THIRD_PARTY.md.
