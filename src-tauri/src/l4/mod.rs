//! L4 编排层：用例编排 + 状态机 + 回退链。
//!
//! 依赖只向内：L0/L2/L3；通过 trait 调 L1，不直接 Command::new。
//! 不注册命令（L5）、不碰窗口（L6）、不吞错误、不把 unwrap 当流程控制。

pub mod fallback;
pub mod grab;
pub mod ports;
