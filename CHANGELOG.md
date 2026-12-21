# Changelog

## Unreleased

### Added

- Add real sfnt font scanner, persistence, and catalog CLI (2026-12-07, `53180ff`)

### Fixed

- duration_since(UNIX_EPOCH).unwrap() -> unwrap_or_default (pre-epoch clock safety) (2026-12-08, `41de7cc`)

### Changed

- clippy --fix auto-fixes (2026-12-07, `d0660f1`)
- Update wiki: Standardize format with AAA pattern, principles, architecture (2026-11-22, `db05ec8`)
