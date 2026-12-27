# Changed copies of other projects

## espflash 4.7.0

From https://crates.io/crates/espflash/4.7.0 (MIT or Apache-2.0), with one change in `src/connection/mod.rs`: an answer
of "invalid message" ends a command at once. Without it, connecting to a classic ESP32 waits 3 seconds, twice. The test
`connecting_does_not_wait_for_an_answer_that_was_given` in `crates/bench-upload/tests/esp_rom.rs` covers it.

Left out: `resources/roms` (8 MB) and, without the `cli` feature, the function that reads them. Only espflash's own
command-line program uses it.

Remove this copy once a release of espflash includes the fix.
