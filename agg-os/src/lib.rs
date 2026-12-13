//! The operating system calls and the other unsafe code of the agg-gui
//! workspace's crates, each behind a safe function or type.
//!
//! # The workspace's rule on `unsafe`
//!
//! This crate holds the workspace's unsafe code, where it is reviewed and
//! linted as such. Every other member of the workspace sets
//! `unsafe_code = "forbid"` in its manifest, so it cannot contain any: the
//! compiler refuses it. `tests/unsafe_placement.rs` checks that every member
//! but this one sets it.
//!
//! Everything public here is safe to call: a caller that uses only safe Rust
//! cannot cause undefined behavior through it. So a wrapper never takes a raw
//! pointer, a raw handle, or a size that the unsafe code then trusts; it
//! takes Rust values whose validity the type system already guarantees, and
//! checks anything else itself.
//!
//! Each area is a module behind a Cargo feature of the same purpose, none on
//! by default, so a consumer compiles only the bindings it uses. Every
//! `unsafe` block carries a `// SAFETY:` comment saying why it is sound;
//! clippy's `undocumented_unsafe_blocks` enforces it here, and
//! `unsafe_op_in_unsafe_fn` makes each unsafe operation inside an
//! `unsafe fn` its own block.
//!
//! | Module | Feature | What it is |
//! |---|---|---|
//! | `alloc_count` | `counting-alloc` | A global allocator that counts allocations |
//! | `thread_id` | `thread-id` | The calling thread's id as the OS knows it |
//! | `windows::desktop_settings` | `desktop-settings` | Reads of the Windows desktop's settings (hover and double-click time, cursor position, font smoothing, display rotation) |
//! | `windows::recycle_bin` | `recycle-bin` | Moving an item to the Windows Recycle Bin, a path's long form, the bin's item count |
//! | `windows::thread_priority` | `thread-priority` | Turning off the calling thread's Windows priority boost, and reading it |
//! | `macos::open_files` | `open-files` | Making the app delegate answer `application:openFiles:`, handing the paths to a callback |
//! | `macos::menu` | `app-menu` | The Objective-C delegate and action target of native menus, calling a `MenuHandler` |
//! | `windows::audio_capture` | `microphone` | COM on the calling thread and a WASAPI shared-mode capture on the default endpoint, converted to 16-bit mono or in the device's mix format, read one packet at a time |
//! | `macos::audio_input` | `microphone` | The microphone permission, the default input device, and an AVAudioEngine whose sink node hands each I/O cycle's samples to a closure |
//! | `linux::fork_minidump` | `fork-minidump` | A minidump of this process written by a forked child that ptraces it |
//!
//! The `windows` module exists on Windows only, the `macos` module on macOS
//! only and the `linux` module on Linux only; their features do nothing on
//! other targets.

#[cfg(feature = "counting-alloc")]
pub mod alloc_count;

#[cfg(feature = "thread-id")]
pub mod thread_id;

#[cfg(target_os = "linux")]
pub mod linux;

#[cfg(target_os = "macos")]
pub mod macos;

#[cfg(windows)]
pub mod windows;
