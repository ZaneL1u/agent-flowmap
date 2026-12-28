//! flowmap：把 SOP 写成一张图，引擎决定走到哪，Agent 一次只做一步，每一步都有验收标准。

pub mod brief;
pub mod driver;
pub mod engine;
pub mod error;
pub mod hooks;
pub mod host;
pub mod install;
pub mod library;
pub mod progress;
pub mod render;
pub mod sched;
pub mod schema;
pub mod spec;
pub mod store;
pub mod tpl;
pub mod turn;
pub mod work;
