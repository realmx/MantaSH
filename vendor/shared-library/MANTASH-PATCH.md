# Windows ConPTY calling convention

`shared_library` 0.1.9 (Pierre Krieger), from the locked crates.io distribution, under the original [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE) terms.

The application only uses this dependency through `portable-pty` 0.9.0. Its `ConPtyFuncs` binds `CreatePseudoConsole`, `ResizePseudoConsole`, and `ClosePseudoConsole`, which use the Windows system calling convention. The generic macro previously treated these function pointers as C calls. On i686 Windows the caller and callee would disagree on stack cleanup.

The macro now uses `extern "system"` for `ConPtyFuncs` only. Other generated bindings keep their C ABI. The library loader is unchanged. Remove this patch when portable-pty uses system-ABI bindings upstream; verify x86, x64 and ARM64 with a real ConPTY.
