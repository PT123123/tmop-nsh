# TMOP NSH 私有内存分解与优化结论

日期：2026-12-09（基于 v0.5.1，commit 891e2ea）
环境：Windows 11，集显，所有读数为 **Private Memory（提交大小）**，45s~12min 多时长实测，严格单实例、按 PID 追踪。

## 一、背景

- v0.5.0 引入 CSS 渐变背景后私有内存升到 ~113 MB 稳态。
- 实测确认：**每个带 CSS 渐变的 view 都会让渲染器保留一份图层（≈2.6 MB/个，960×720 下约等于一份全窗口位图）**。卡片 + 标题栏 + 侧栏 + 窗口的渐变合计多占 ~25 MB，集显同样要为这些图层买单。
- v0.5.1 的修复：新增 `src/ui/backdrop.rs`，一张 canvas 一次绘制画完窗口渐变、标题栏带、侧栏列、左上角辉光；所有 view 的 CSS 渐变删除（源码中已清零）。**稳态 113 → ~90 MB。**

## 二、内存分解（逐项 hello-world 叠加实测）

基准工具：`../tmop-nsh-hello/`（保留，可复用来测任何 NSH app 的底座）。

| 配置 | 私有内存 | 增量 |
|---|---|---|
| NSH 框架 + 系统边框窗口（`run_app` + `Root::of` 直挂，GDI blit 呈现） | 3.8 MB | — |
| **`app_window()` 元素**（tmop 同款窗口结构，默认边框） | 41.6 MB | **+38** |
| 同上，`TitleBarStyle::Hidden`（无边框 + 自绘标题栏） | 42.4 MB | （同上，样式无差） |
| + header 的 `input()` 文本编辑器 | 10.8 MB | **+7** |
| 中文文本（20 个 CJK 词） | 3.8 MB | 0 |
| backdrop canvas（全窗口 4 次 fill 渐变） | 3.8 MB | 0 |
| `title_bar()` 元素 | 4.0 MB | ≈0 |
| 窗口面积 960×720 vs 2560×1440 | 3.9 vs 3.8 MB | 0 |
| 真实 shell：标题栏 + 侧栏 + 空页面 + 采样器（无 header） | 66.9 MB | — |
| 真实 shell 带 header（空数据页面） | 74.5-74.9 MB | — |
| + 概览页内容（空数据） | 83.8 MB | +9 |
| 完整运行（采样数据 + 每秒 churn 棘轮） | ~90 MB | +7 |

### 关键发现

1. **~38 MB 是 `app_window()` 元素的固定呈现管线成本**。该路径走 Direct2D + DXGI flip-model 交换链 + DirectComposition（见 `nsh-platform-windows/src/surface.rs`）。D2D/D3D 设备族在进程内是一次性开销，**与窗口大小无关**（2560×1440 和 960×720 都是 ~42 MB）。系统边框的直挂路径只要 3.8 MB（GDI blit），但 `AppOptions` 没有窗口属性字段——**自定义标题栏（TitleBarStyle::Hidden）必须走 app_window 路径**。
2. **`input()` 文本编辑器 ≈ 7 MB**（RichEdit/IME 栈）。
3. **不花钱的东西**：CJK 中文文本（DirectWrite 内存映射系统字体，不要为省内存删中文）、backdrop canvas、title_bar 元素、窗口面积（光栅按内容惰性）。
4. **慢漂移与 UI 更新无关**：冻结全部数据更新（`NSH_FREEZE` 实验）后内存照样从 74 爬到 98.5 再回落平台。源头是 sampler/refresh 的每 tick 堆分配：1s tick 克隆整张进程表（~300 行字符串，~150KB）+ history Vec（~49KB）；fast_diag `view()` 每 100ms 全量拷 2048 样本 ring 进 Vec 排序求 P99。Windows 堆不急着归还，棘轮到平台后偶尔回落。
5. 引擎构建**没有启用 wgpu（shader feature）也没有 QuickJS（js feature）**——纯 CPU 软光栅 + DComp 上屏。
6. 测量纪律：**单实例 + 按 PID 追踪 + 同时间线跑满 10 分钟**。刚启动读数（80.8）会严重低估稳态；多实例共存时 `Get-Process` 返回数组会使除法报错、数据作废（旧基线一次对照跑出 136 MB 离群值即由此而来）。

## 三、优化路径

### app 层面（不改框架，累计约 -20 MB → ~70-75 MB）

| 措施 | 预期收益 | 位置 |
|---|---|---|
| `input()` 换轻量实现或去掉搜索框 | -7 MB | header |
| 概览页多张 canvas 合并成一张（backdrop 思路复用） | -5~8 MB | overview |
| `Shared.processes`/`history` 改 Arc 快照共享，消 1s tick 的 ~200KB 克隆 | -5~8 MB | state.rs/sampler.rs |
| fast_diag P99 改环形增量统计或采样时预排序 | 与上合并 | fast_diag.rs |

### 平台层（改 nsh-platform-windows，才能到 ~45 MB 即「砍一半」）

- **唯一的大头是 app_window 路径的 D2D+DComp 管线（38 MB 固定成本）**。可行的方向：
  1. 给无 GPU 内容的窗口提供 GDI blit 呈现路径（Root 直挂路径已证明 3.8 MB 可行）；
  2. 惰性初始化 D2D/DComp：首帧前只建 GDI，出现需要合成的元素再升级；
  3. 设备共享与瘦身：检查 D2D factory/device、D3D device、DComp device/target 是否有重复创建，以及不可见时是否释放（surface.rs 已有隐藏窗口释放 swapchain 的逻辑，可扩展到全量 trim）。

### 关于「走 GPU」的判断

- 当前 CPU 软光栅**不是** 38 MB 的来源——38 MB 在 D2D/DComp 设备族，即使内容全静态也要付。
- 启用 shader feature（wgpu/D3D12）大概率**不会降低**私有内存：D3D12 运行时、命令分配器、upload heap、wgpu 自身的跟踪结构在进程内通常再占 30-60 MB；集显的「显存」本来就是共享内存，GPU 渲染转移的是 CPU 算力，不是提交字节数。
- 结论：**「走 GPU」与「内存低」在 Windows 上基本是对抗目标**；要内存低，方向是更轻的呈现路径（GDI）或按需初始化，而不是换 GPU 后端。

## 四、已完成的改动（v0.5.1，commit 891e2ea）

- `src/ui/backdrop.rs`：单 canvas 一次绘制窗口背景/标题栏带/侧栏列/辉光，`on_layout` 拿尺寸，尺寸变化重算。
- `src/ui/mod.rs` / `widgets.rs` / `theme.rs`：删除全部 view 级 CSS 渐变。
- 实测稳态 ~113 → ~90 MB（与旧纯平基线 87-93 MB 持平）。
