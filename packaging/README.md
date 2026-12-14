# Packaging Notes

- **Windows (`x86_64-pc-windows-msvc`):** Build with `cargo build --release --bin openqb` to emit `target/release/openqb.exe` (bundle with Inno Setup / WiX or distribute portable zip).
- **Linux (`x86_64-unknown-linux-gnu`):** Build `target/release/openqb` and install alongside `packaging/linux/openqb.desktop`.
- **macOS (`aarch64-apple-darwin` / `x86_64-apple-darwin`):** Package `target/release/openqb` inside `OpenQB.app/Contents/MacOS/` with `packaging/macos/Info.plist`.
