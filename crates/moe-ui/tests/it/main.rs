//! The integration tests of moe-ui as one test binary (ADR 0118, MOE-1214): a new file goes here, with its `mod` line. Only `mod` lines in this
//! file: that is what lets scripts/test-cache.py run again only the modules that changed.
mod clock;
mod frame_fake;
mod markdown_tables;
mod no_inline_curves;
mod reveal_pacing;
