//! The model Seek's front-ends share with the engine and with `seekd`:
//! plain data with no sockets, files or Soulseek wire code, so a remote
//! front-end can link it without the engine.

pub mod color;
pub mod settings;
pub mod types;
