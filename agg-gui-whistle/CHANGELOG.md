# Changelog

All notable changes to this crate are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
Because the crate is pre-1.0, breaking changes are released in `0.MINOR.0` bumps.

## [Unreleased]

## [0.1.1]

### Fixed

- On the web, ending a dictation while the microphone's audio was still starting (a cancel during
  the permission prompt, say) no longer leaves the page an unhandled promise rejection
  (`InvalidStateError: Closed before resume completed`), which a page's crash reporting counted
  as an error. Every promise the crate starts without awaiting it (the `AudioContext`'s resume
  and close, the capture module's load, a cancelled model download's reader) now has a rejection
  handler: a closed context's `InvalidStateError` passes quietly, and any other failure is a
  console warning.
