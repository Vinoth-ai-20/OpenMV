# Packaging Notes

- **Windows (`x86_64-pc-windows-msvc`):** Build with `cargo build --release --bin openmv` to emit `target/release/openmv.exe` (bundle with Inno Setup / WiX or distribute portable zip).
- **Linux (`x86_64-unknown-linux-gnu`):** Build `target/release/openmv` and install alongside `packaging/linux/openmv.desktop`.
- **macOS (`aarch64-apple-darwin` / `x86_64-apple-darwin`):** Package `target/release/openmv` inside `OpenMV.app/Contents/MacOS/` with `packaging/macos/Info.plist`.
