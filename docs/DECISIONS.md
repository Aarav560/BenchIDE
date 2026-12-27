# Decisions

Newest last. Each says what was chosen, why, and what would change our mind.

1. **Uno uploads predict, write, then read everything back.** The brief's read-first idea is slower whenever a line is added (`PLAN.md` 2.1). Revisit if real-board timing disagrees with the model.
2. **Never pass `build_path` to `arduino-cli`.** It disables the shared core cache (`PLAN.md` 2.3).
3. **Plain Monaco with our own language-server adapter.** `monaco-languageclient` replaces the editor with a VS Code fork.
4. **Svelte 5 for the UI.** The brief left this open. It has no virtual DOM, and panels draw on canvas anyway.
5. **A command-line tool, `benchctl`.** Real-board tests and benchmarks should not wait for the UI.
6. **Slow subscribers lose their oldest data.** The alternative, waiting for them, would let one bad panel stall serial for everyone.
7. **Core engines before the look is picked.** The brief says to stop after each milestone; the owner then asked for the work to continue without stopping. Port handling, parsers and uploaders do not depend on the look, so they go ahead. The UI still waits for the pick.
