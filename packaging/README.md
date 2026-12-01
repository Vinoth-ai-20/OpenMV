# Packaging Notes

- **Windows (`x86_64-pc-windows-msvc`):** Build with `cargo build --release --bin molecular-workbench` to emit `target/release/molecular-workbench.exe` (bundle with Inno Setup / WiX or distribute portable zip).
- **Linux (`x86_64-unknown-linux-gnu`):** Build `target/release/molecular-workbench` and install alongside `packaging/linux/gaussview-oss.desktop`.
- **macOS (`aarch64-apple-darwin` / `x86_64-apple-darwin`):** Package `target/release/molecular-workbench` inside `GaussView-OSS.app/Contents/MacOS/` with `packaging/macos/Info.plist`.
