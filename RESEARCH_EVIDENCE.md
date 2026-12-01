# Research Evidence & Environment Verification

> **Separation Notice:** This document records **verified environment checks**, **shipped-artifact metadata**, **public documentation references**, and **evidence classification** (`documented`, `observed`, `inferred`, `unverified`). Functional specifications and Rust implementation decisions live in separate documents.

---

## A. Reference Application & Version Identification

| Field | Value | Investigation Method | Evidence Source | Confidence |
|---|---|---|---|---|
| **Artifact Path** | `D:\Projects\GaussView-OSS\GaussView_6.0.16_win64.exe` | Directory listing & REA PE tools | Local filesystem | Observed |
| **Artifact Size** | `53,446,823` bytes (~50.97 MiB) | `inspect_pe_certificates` / `inspect_byte_entropy` | REA PE metadata | Observed |
| **SHA-256** | `aca26014d666fbb659c5ab35d1b1ffc0639540b91d41883097238c184dead7e5` | REA SHA-256 digest | `inspect_pe_certificates` | Observed |
| **File Timestamp** | `2017-04-23 17:48` (local) | PowerShell `Get-ChildItem` | Filesystem metadata | Observed |
| **Declared Target Version** | GaussView `6.0.16` (Win64 distribution) | Filename + Gaussian 6 documentation | Filename / [gv6.pdf](https://gaussian.com/wp-content/uploads/dl/gv6.pdf) | Documented / Observed (filename) |
| **Binary Format (Outer File)** | `PE32` (`machine: 332`, 32-bit `x86` little-endian) | `inspect_pe_imports`, `inspect_pe_resources` | REA PE parsers | Observed |
| **Installer Packaging** | Nullsoft Install System (`Nullsoft.NSIS.exehead`, `v2.46`) | Extracted `RT_MANIFEST` (`type: 24, name: 1, lang: 1033`, offset `109960`, 533 bytes) | PE resource payload | Observed |
| **Authenticode Directory** | Absent (`IMAGE_DIRECTORY_ENTRY_SECURITY` address=0, size=0) | `inspect_pe_certificates`, `inspect_binary_hardening` | REA PE metadata | Observed |
| **PE Hardening Flags** | `dynamic_base=disabled`, `nx_compat=disabled`, `guard_cf=disabled`, `no_seh=disabled`, `debug_record_present=disabled` | `inspect_binary_hardening` | REA PE metadata (`DllCharacteristics` offset `310`) | Observed |
| **PE Imports (Stub)** | 8 DLLs, 155 functions (`KERNEL32.dll`, `USER32.dll`, `GDI32.dll`, `SHELL32.dll`, `ADVAPI32.dll`, `COMCTL32.dll`, `ole32.dll`, `VERSION.dll`), `imphash: 7fa974366048f9c551ef45714595665e` | `inspect_pe_imports` | REA PE import table | Observed |
| **PE Resources (Stub)** | 11 resources: `RT_ICON` (5), `RT_DIALOG` (4: IDs 103, 105, 106, 111), `RT_GROUP_ICON` (1: ID 103), `RT_MANIFEST` (1: ID 1) | `inspect_pe_resources` | REA PE resource directory | Observed |
| **Byte Entropy Profile** | File-wide Shannon entropy `7.9976`; high-entropy (`>= 7.2`) payload runs at offsets `110,592` (len `16,437,248`) and `16,551,936` (len `36,894,887`) | `inspect_byte_entropy` (`block_size=4096`, 13,049 blocks) | REA entropy analysis | Observed |
| **Inner Application Architecture** | Unpacked 64-bit Windows (`win64`) GaussView 6 binaries, Qt/OpenGL UI libraries, and internal utilities | Filename (`_win64`), public Gaussian documentation | Public docs / unextracted | **Unverified** (installer not extracted) |
| **Primary Public Manual** | GaussView 6 User's Manual (`gv6.pdf`) & Gaussian web documentation | Web research | `https://gaussian.com/wp-content/uploads/dl/gv6.pdf` | Documented |
| **Introductory Video** | Official GaussView 6 Overview | Reference link | `https://www.youtube.com/watch?v=R1TPBWPy_oc` | Documented |

> [!IMPORTANT]
> The supplied file `GaussView_6.0.16_win64.exe` is an **unextracted 32-bit NSIS v2.46 installer wrapper** containing a compressed 64-bit application payload. In strict compliance with **Section 3.2 (Authorization and Software Protection)**, the installer was **not executed**, its proprietary assets/libraries were **not extracted**, and native decompilation was **not performed**.

---

## B. REA MCP, Ghidra & Host Environment Verification

### 1. Host & Toolchain Verification

| Component | Status | Observed Details |
|---|---|---|
| **Operating System** | Verified | `Microsoft Windows NT 10.0.26300.0` (`Win32NT`) |
| **Rust Compiler** | Verified | `rustc 1.100.0 (0ef1bc386 2026-11-09)` at `C:\Users\vinoth\.cargo\bin\rustc.exe` |
| **Cargo** | Verified | `cargo 1.100.0 (3acc79c0c 2026-11-05)` at `C:\Users\vinoth\.cargo\bin\cargo.exe` |
| **Java Runtime** | Verified | `JAVA_HOME=C:\Program Files\Eclipse Adoptium\jdk-25.0.5.10002-hotspot\` |
| **7-Zip (`7z`)** | Not on `PATH` | `7z : not on PATH` |

### 2. REA MCP Preflight (`binary_session({})`)

| Check | Status | Exact Observation |
|---|---|---|
| **REA MCP Server Connection** | **Connected & Operational** | Package `rea-agents` v`6.10.1`, server started `2026-11-29T16:55:59.751Z`, negotiated MCP protocol `2026-07-28`, `263` MCP tools, `204` CLI commands, `6` prompts |
| **Built-in REA Providers (Active on Windows)** | **Available** | `rea-artifact-graph` (safe artifact graph), `rea-dotnet-static` (PE/CLI metadata), standalone PE parsers (`inspect_pe_certificates`, `inspect_pe_imports`, `inspect_pe_resources`, `inspect_pe_load_config`, `inspect_binary_hardening`, `inspect_native_exports`, `inspect_byte_entropy`) |
| **Ghidra Provider (`ghidra`)** | **Unavailable (`not_configured`)** | Reason reported by REA: `Set GHIDRA_INSTALL_DIR to an extracted Ghidra 12.x (>=12.2) release directory.` `GHIDRA_INSTALL_DIR` is unset; `ghidraRun` is not on `PATH`; no `*ghidra*` directory exists under `C:\` or `D:\` root |
| **Alternative Disassemblers** | **Unavailable** | `hopper`: `unsupported_host` on `win32`; `ida`: `not_configured` (`REA_IDA_MCP_CONFIG` unset); `kuna`: `not_configured` (`REA_KUNA_COMMAND` unset) |
| **Host-Specific REA Limitations** | Observed | macOS native tools (`inspect_macho`, `inspect_plist`, etc.), Linux process/packet/ELF-layout tools (`capture_process_scenario`, `inspect_binary_layout`, `start_gdb_session`) report `unsupported_host` on Windows |

### 3. Authorization & Boundary Assessment

1. **Missing Ghidra Provider:** Deep native disassembly/decompilation via Ghidra is blocked on this host because Ghidra `>=12.2` is not installed or configured via `GHIDRA_INSTALL_DIR`. No Antigravity or MCP configuration was modified.
2. **Authorization Boundary:** Possession of `GaussView_6.0.16_win64.exe` alone does not grant unrestricted authorization for native decompilation, asset extraction, or DRM/licensing inspection.
3. **Permitted Investigation Scope Used:**
   - Non-destructive PE header, import, resource, certificate, hardening, and entropy inspection of the outer installer via REA's standalone PE parsers.
   - Public official documentation (`gaussian.com` GaussView 6 documentation and Gaussian 16 I/O format specifications).
   - Independent architectural design of an open-source clean-room replacement without copying proprietary binaries, icons, artwork, or decompiled logic.

---

## C. Evidence & Verification Ledger

Every feature claim in this repository is tagged with one of four verification statuses:

| Tag | Meaning |
|---|---|
| `Documented` | Confirmed in official Gaussian / GaussView 6 documentation (`gaussian.com` / `gv6.pdf`). |
| `Observed` | Directly observed via permitted tool output (REA PE parsers, Cargo/Rust CLI, local filesystem). |
| `Inferred` | Engineering inference (e.g., NSIS installer payload structure, UI layout ergonomics); explicitly marked and never presented as observed binary fact. |
| `Unverified` | Documented or expected GaussView 6 detail whose exact runtime edge cases (e.g., exact Gaussian `.log` sub-format variants, exact `6.0.16` dialog defaults) require user black-box testing or sample fixture files to verify. |

### Key Verified Evidence Records (REA)

| Operation | Evidence ID | Target Digest (`sha256`) | Summary Finding |
|---|---|---|---|
| `inspect_pe_certificates` | `ev_b450768c...36cb9864` | `aca26014...dead7e5` | PE32 (`machine 332`), no `IMAGE_DIRECTORY_ENTRY_SECURITY` |
| `inspect_pe_imports` | `ev_9b2b4e8a...22ae97a` | `aca26014...dead7e5` | 8 Win32 DLLs, 155 standard Win32 installer imports |
| `inspect_pe_resources` | `ev_7626e930...48288c9` | `aca26014...dead7e5` | 11 resources (`RT_ICON`, `RT_DIALOG`, `RT_GROUP_ICON`, `RT_MANIFEST`) |
| `inspect_binary_hardening` | `ev_cc7dde1c...29d845be` | `aca26014...dead7e5` | 32-bit PE without ASLR/DEP/CFG flags |
| `inspect_pe_load_config` | `ev_f775fea4...4185ce62` | `aca26014...dead7e5` | No TLS callbacks or load config directory |
| `inspect_native_exports` | `ev_6d5cfd51...15e11351` | `aca26014...dead7e5` | No export directory |
| `inspect_byte_entropy` | `ev_783c96c5...23ac1893` | `aca26014...dead7e5` | Mean entropy `7.9976`; compressed NSIS data runs after offset `110,592` |
