# ur-gui

A port of Dear ImGui (v1.93.1, docking branch) to idiomatic Rust with a new text
stack. Read `docs/goals.md` for the decisions already taken and
`docs/porting.md` for the rules, the upstream-to-module map and the milestones
before writing code.

- The upstream source to port from is in `reference/imgui` (gitignored). If it
  is missing, run `./scripts/fetch-upstream.sh`. Never edit it or build it into
  the workspace.
- Design decisions live in `docs/`. When code departs from a doc, update the
  doc in the same change.
- The core crate (`crates/ur-gui`) has no `unsafe`, no `Rc`/`RefCell`, no
  windowing or GPU dependency, and must not allocate in a steady frame.
- The text stack is skrifa, zeno, harfrust and fontique. They share
  `read-fonts`; bump them together.
- Add a dependency to a crate's `Cargo.toml` only when code uses it; cargo
  warns on unused ones.
- Check with `cargo clippy --workspace` and `cargo fmt --check`.
