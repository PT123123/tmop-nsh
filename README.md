# TMOP Slint

用 [Slint](https://slint.dev) 复刻的轻量级系统监视器，保留 TMOP 的四个核心页面：**概览、进程、诊断、系统**。

界面与采集逻辑完全分离：`ui/` 只负责展示，`src/core/` 不依赖 Slint，`src/viewmodel.rs` 负责把采样数据转换成页面模型。

## 功能

- **概览**：整体健康评分、CPU / 内存 / 磁盘 / 网络实时卡片、最近 60 秒趋势图、占用最高的进程、系统概要。
- **进程**：实时进程列表，支持搜索、按名称 / PID / CPU / 内存 / 磁盘排序、查看可执行文件与命令行、结束进程（带确认）。
- **诊断**：100–250 ms 快速采样，统计当前值、最大值、P99、阈值与超阈次数；支持暂停 / 继续、清空统计、打标记、复制诊断报告到剪贴板。
- **系统**：操作系统、内核、主机、用户、处理器、核心数、内存 / 交换空间、磁盘容量与实时读写速率、网络接口地址与实时收发速率。

## 架构

```
ui/
  app.slint            主窗口、侧边栏、顶部栏、确认弹窗
  theme.slint          配色与圆角
  models.slint         页面数据结构
  widgets.slint        卡片、按钮、折线图、表格等通用组件
  pages/               概览、进程、诊断、系统四个页面
src/
  core/                纯数据层（无 Slint 依赖）
    sampler.rs         后台采样线程
    diagnostics.rs     滚动统计、P99、阈值、标记
    model.rs           数据模型
    processes.rs       进程操作
    format.rs          格式化
  viewmodel.rs         数据到界面模型的转换、排序、图表路径生成
  main.rs              应用入口、回调与 500 ms UI 刷新
```

## 运行

```bash
cargo run --release
```

开发期间使用 `cargo run` 即可。Windows 为优先支持平台，其他桌面平台由 `sysinfo` 提供基础支持。

## 依赖

- Slint 1.19（winit + femtovg 渲染）
- sysinfo 0.40
- arboard（复制诊断报告）
- chrono（时间显示）

## 许可证

GPL-3.0-only。功能灵感来自 TMOP 项目，界面与实现为本仓库独立编写。
