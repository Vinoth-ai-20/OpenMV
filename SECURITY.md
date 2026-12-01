# Security Policy & Threat Model

## 1. Threat Surface

Because this workbench parses untrusted scientific files from external sources and invokes external computational binaries, the primary security boundaries are:

1. **Untrusted File Parsing (`.cub`, `.fchk`, `.log`, `.pdb`, `.cif`, `.sdf`, `.mol2`, `.gvos`):**
   - **Risk:** Integer overflow or OOM denial-of-service via adversarial header dimensions (e.g., `.cub` declaring `NX=100000 NY=100000 NZ=100000`), deeply nested/malformed text, or NaN/Inf GPU vertex poisoning.
   - **Mitigation:** Validate voxel counts against configurable memory caps before allocation; reject NaN/Inf coordinates cleanly; use safe Rust (`#![forbid(unsafe_code)]` in all parser and domain crates); run `cargo-fuzz` on parsers.
2. **External Process Execution (`g16`, `formchk`, `cubegen`, `ffmpeg`):**
   - **Risk:** Command/shell injection via malicious filenames, `.gjf` titles, or `%chk` paths containing shell metacharacters.
   - **Mitigation:** **Never invoke shells (`sh -c` / `cmd /C`)**. Always pass executable paths and arguments directly via `std::process::Command::arg(...)` / `tokio::process::Command` with canonicalized working directories and explicit path validation.
3. **Project & Path Traversal (`.gvos` archives):**
   - **Risk:** Zip-slip / path traversal when extracting project bundles or referencing external `.cub`/`.chk` paths.
   - **Mitigation:** Canonicalize and confine archive member extraction paths strictly inside the workspace/scratch directory; treat external file links in `.gvos` as user-confirmed paths.
4. **Dependency Supply Chain:**
   - **Mitigation:** Automated `cargo audit` and `cargo deny` checks in CI.

## 2. Reporting Vulnerabilities

Please report security issues privately via the repository's security advisory channel before public disclosure.
