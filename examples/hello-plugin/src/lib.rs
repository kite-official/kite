//! Kite CPUI 示例扩展 —— 关键字 `hello `。
//!
//! 演示 Kite 插件 ABI v1 的最小实现：`HelloPlugin` 通过 `kite_sdk` 的 [`Plugin`] trait
//! 绘制 CPUI 界面，并使用 [`PluginCtx`] 提供的宿主服务（复制、打开链接、关闭扩展）。
//!
//! 输入 `hello panic` 会在 `ui` 中故意 panic，用来验证宿主的 panic 隔离：
//! `kite_plugin_render` 应返回 `1`，宿主应安全拦截并提示，而不是崩溃。

use cpui::Ui;
use kite_sdk::{HostApi, Plugin, PluginCtx, export_plugin};

/// 插件实例状态：输入关键字进入时创建，离开或隐藏时销毁。
pub struct HelloPlugin {
    /// 「点我 +1」按钮的点击次数，仅存在于本次插件实例的生命周期内。
    clicks: u32,
}

impl Plugin for HelloPlugin {
    const ID: &'static str = "hello";
    const NAME: &'static str = "Hello 示例";
    const KEYWORD: &'static str = "hello";
    const DESCRIPTION: &'static str = "Kite CPUI 示例扩展";
    const VERSION: &'static str = "0.1.0";
    const AUTHOR: &'static str = "Kite";
    const ICON: &'static str = "Sparkle";
    const ACCENT: u32 = 0x7C9CFF;
    const HOMEPAGE: &'static str = "https://kite-official.github.io/";

    fn new(_host: &HostApi) -> Self {
        Self { clicks: 0 }
    }

    fn ui(&mut self, ui: &mut Ui<'_>, ctx: &mut PluginCtx<'_>) {
        let query = ctx.query();

        // 故意触发 panic：`hello panic` 时宿主应报告「扩展发生内部错误（已安全拦截）」。
        // SDK 在 `kite_plugin_render` 里用 `catch_unwind` 拦截，返回码为 1。
        if query.contains("panic") {
            panic!("hello plugin test panic");
        }

        ui.column().w_fill().gap(10).children(|ui| {
            ui.heading(format_args!(
                "{} · 查询：{}",
                Self::NAME,
                if query.is_empty() { "（空）" } else { query }
            ));
            ui.text(format_args!("点击次数：{}", self.clicks)).muted();

            ui.row().gap(8).children(|ui| {
                if ui.button("点我 +1").primary().clicked() {
                    self.clicks = self.clicks.saturating_add(1);
                }
                if ui.button("复制问候").clicked() {
                    ctx.copy_text("Hello from Kite");
                }
                if ui.button("打开文档").clicked() {
                    ctx.open_url("https://kite-official.github.io/GUIDE.md");
                }
                if ui.button("关闭扩展").clicked() {
                    ctx.close();
                }
            });

            ui.text("输入 hello panic 可触发一次受控 panic，用来验证宿主的 panic 隔离。")
                .muted()
                .text_sm();
        });
    }
}

export_plugin!(HelloPlugin);
