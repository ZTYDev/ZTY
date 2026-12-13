//! 控制台窗口控制.
//!
//! Windows 下由 GUI 进程 (启动器) 启动控制台程序 (java.exe / taskkill / where 等) 时,
//! 系统会为子进程新分配一个控制台, 表现为一闪而过或停留的黑色 java.exe 窗口.
//! 安装模组加载器 (Forge/NeoForge processors)、检测 Java 等场景都会拉起这类进程,
//! 必须显式禁用该窗口.

use std::process::Command;

/// 让子进程不创建控制台窗口 (Windows: CREATE_NO_WINDOW).
///
/// 非 Windows 平台为空操作, 调用处无需再写条件编译.
pub fn hide_console_window(command: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: 控制台程序不会分配控制台, 也不会弹出黑色窗口
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}
