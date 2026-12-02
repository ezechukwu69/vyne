//! The Board window: a sidebar of the board's screens and, so far, an empty Workflow.
//! All GPUI that the board uses is here. It draws with Vyne's Night faces
//! (`docs/design/design-scheme.md`), which are copied here as constants because this
//! crate takes nothing from Vyne's own crates.

/// Vyne Night's faces, as `0xRRGGBB`.
pub mod night {
    pub const BG: u32 = 0x0f1115;
    pub const SURFACE: u32 = 0x151821;
    pub const RAISED: u32 = 0x1c2029;
    pub const BORDER: u32 = 0x262b36;
    pub const TEXT: u32 = 0xe4e7ee;
    pub const MUTED: u32 = 0xa2aaba;
    pub const SUBTLE: u32 = 0x6f788a;
    pub const ACCENT: u32 = 0x6ee7a8;
}

#[cfg(target_os = "macos")]
mod window;

#[cfg(target_os = "macos")]
pub use window::open;
