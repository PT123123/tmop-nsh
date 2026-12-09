# TMOP NSH

用 [Native Shell 0.9](https://github.com) 编写的轻量级跨平台系统监视器，对齐 TMOP 的四个核心页面：**概览、进程、诊断、系统**。界面与采集逻辑完全分离：`src/ui/` 只负责展示，`src/core/` 不依赖 UI 框架，`UiData` / `Ui` 把采样数据转换成页面模型。

## 功能

- **概览**：健康评分、CPU / 内存 / 磁盘 / 网络实时卡片与趋势图、按真实逻辑核心数绘制的核心热力图、可切换 CPU / 内存 / 私有内存 / 磁盘的占用最高进程表（进程 / CPU / 工作集 / 私有内存 / 磁盘，名称下附可执行路径）、存储空间与网络接口速览。
- **进程**：实时进程列表，支持按名称 / PID / 用户 / 状态 / CPU / 内存 / 私有内存 / 磁盘排序，全部 / 运行中 / 睡眠 / 高占用筛选与搜索；每行显示 CPU 占比条与工作集、私有内存两列；详情栏展示路径、命令行、父进程、运行时长与 CPU 趋势；可结束任务、复制命令行 / 路径、打开所在位置（双击行也可打开）。
- **诊断**：独立的快速采样器（100 / 200 / 250 / 500 / 1000 / 2000 ms 可切），对齐 TMOP 的诊断页结构：
  - 诊断结论与四项实时值（当前 / 最差 / 超阈次数）；
  - A · 内存容量、B · 尖峰证据、C · I/O 吞吐三组指标表，每行含当前 / 最差 / P99（低优先指标为 P1）/ 超阈次数 / 趋势图，阈值与不可用原因在悬浮提示中；列宽压到最窄，趋势图吃掉剩余宽度，表格既不撑出卡片也不在名称与数值之间留空；
  - 暂停 / 继续、清空统计、打标记、复制 JSON 报告、后台持续采样、使用说明；
  - 标记记录当前时刻前后 10 秒的样本，选中后可逐项对比标记前后的最差值与超阈次数；
  - 占用最高进程表（进程 / PID / 状态 / CPU / 工作集 / 私有内存 / 磁盘 / 运行时长，按 CPU / 内存 / 私有内存 / 磁盘排序与筛选，点击跳转到进程页）与逐 GPU 引擎当前 / 峰值占用。
- **系统**：操作系统、内核、主机、用户、处理器、核心数、内存 / 交换空间、逻辑核心热力图、带表头的磁盘表（容量 / 可用 / 使用率 / 读写）与网络接口表（地址 / MAC / 速率 / 累计）。

界面为暗色渐变：窗口背景自左上向右下过渡，卡片、标题栏与侧边栏各有自己的微弱渐变，顶部叠一层极淡的冷光，整体保持暗色而不发灰。

## 数据源与平台差异

Windows 上诊断页叠加 PDH 实时计数器：`\Memory\Committed Bytes ÷ Commit Limit`、`\Memory\Pages Input/sec`、`\Processor(_Total)\% DPC Time` / `% Interrupt Time`、`\Processor Information(*)\% Processor Time` 与 `% Processor Performance`、`\System\Processor Queue Length`、`\PhysicalDisk(_Total)\Current Disk Queue Length` / `% Disk Time`、`\GPU Engine(*)\Utilization Percentage`。磁盘与网络吞吐仍来自 `sysinfo`。摘要卡显示「PDH 真值」，GPU 引擎卡按适配器与引擎类型折叠后列出当前 / 峰值，JSON 报告带上数据源、计数器路径和逐引擎数据。

Linux / macOS 没有 PDH：采样器继续用 `sysinfo`，上述 PDH 专有指标仍列在表里但显示「不可用 · 需 PDH」，悬浮提示给出原始计数器路径，绝不以估算值冒充真实采样。提交内存占比在这两个平台用「(物理内存 + 交换区) / 上限」近似，处理器队列用 1 分钟负载均值近似，均明确标注。本机缺失的 PDH 计数器会列在报告的 `unavailableCounters` 中，不会静默按 0 处理。

## 架构

```
src/
  core/                 纯数据层（无 UI 依赖）
    sampler.rs          2 秒系统采样线程
    fast_diag.rs        100-2000 ms 快速诊断采样器、环形样本、P99/P1、标记窗口、JSON 报告
    pdh.rs              Windows PDH 计数器封装（仅 Windows 编译）
    diagnostics.rs      概览/系统页使用的滚动统计
    model.rs            数据模型
    processes.rs        进程操作
    format.rs           格式化
  ui/
    mod.rs              主窗口、标题栏、侧边栏、页路由与三条刷新循环
    state.rs            响应式状态、派生进程表与标记分析
    diagnostics.rs      诊断页
    overview.rs         概览页
    processes.rs        进程页
    system.rs           系统页
    widgets.rs          卡片、按钮、进度条、折线图等通用组件
    theme.rs            配色 token
```

进程的两个内存列来自 `sysinfo`：Windows 上是工作集与私有提交（`PrivateUsage`），其他系统是常驻内存与虚拟内存，表头随平台改名，悬浮提示给出含义。

趋势图、热力图与所有图形都由 NSH 的绘图 API 直接绘制。

## 运行

```bash
cargo run --release
```

开发期间使用 `cargo run` 即可。Windows 为优先支持平台，其他桌面平台由 `sysinfo` 提供基础支持。

## 依赖

- Native Shell 0.9（winit + 软件渲染）
- sysinfo 0.40
- windows 0.62（仅 Windows，PDH 计数器）
- serde_json（诊断报告）
- chrono（时间显示）

## 许可证

GPL-3.0-only。功能灵感来自 TMOP 项目，界面与实现为本仓库独立编写。
