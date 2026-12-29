# 自定义主题系统整改 · 验收自查表

范围：Nodra（PecoFence）自定义主题链路。内置风格（Fluent 经典 / Liquid Glass）未改动。

## 一、改动清单

| 文件 | 改动 |
| --- | --- |
| `crates/render/src/custom_theme.rs` | 全量重写。JSON 覆盖式解析 → TOML v2 五段式定义。新增逐键宽容读取、越界钳制、未知键忽略、版本拒绝。 |
| `crates/render/src/theme.rs` | 新增 `PanelMaterial`（渐变 + 顶部高光）；`Theme` 增加 `panel` 字段，内置风格取 `NONE` 保持原绘制路径。 |
| `crates/render/src/fence_chrome.rs` | `draw_plate` 增加 v2 材质绘制：180° 面板渐变 + 1px 顶部内高光。 |
| `crates/render/src/motion.rs` | 新增 `set_theme` / `theme_animation` / `ThemeAnimation`：主题动效预算与系统减弱动效双开关联动。 |
| `crates/render/src/lib.rs` | 导出 `ThemeV2` / `BackgroundKind` / 版本常量。 |
| `crates/app/src/app/visuals.rs` | 加载改为 `.toml`；删除旧 JSON 示例主题生成；`custom_theme_names` 返回 `(文件名, 显示名)`；字体跟随系统（v2 无字体段）；传入主题动效。 |
| `crates/app/src/app/settings.rs` | 下发 `[stem, display]` 结构；打开主题文件夹不再写示例。 |
| `crates/app/src/app/mod.rs` | 移除 `write_example_themes` 导入。 |
| `ui/settings.html` | 主题画廊与下拉支持 `[stem, display]`，显示中文名而键仍是文件名。 |
| `Cargo.toml` / `crates/render/Cargo.toml` | 引入 `toml` 依赖。 |
| `scripts/check-theme-colours.py` | 新增：渲染层硬编码颜色守护（CI 用）。 |
| `scripts/check-theme-contrast.py` | 新增：主题红线校验（对比度 / 纯黑白 / 饱和度 / 明度 / 材质 / 动效）。 |
| `themes/*.toml` | 新增四套主题；旧 10 个 JSON 已归档到用户 `themes/_archive-20261127/`。 |

## 二、ThemeV2 结构体定义

五段与规范一一对应，逐键读取（键为 `snake_case`，与规范表格一致）：

```rust
// [meta]
version: u32   // 必须 == 2，否则拒绝加载
id: String     // 必填
name: String   // 用户可见名，缺省回落为 id
scheme: String // dark | light
description: String

// [colors]  —— 14 个 token，全部可选，缺省取内置风格对应色
base, surface, surface_elevated, surface_hover,
border, border_active,
accent, accent_bright, accent_glow,
text_primary, text_secondary, text_disabled,
icon_stroke, selection

// [material]
panel_gradient_top, panel_gradient_bottom,
grain_opacity: 0–0.05,
top_highlight, shadow,
corner_radius_px: 8–20,
blur_px: 0–32

// [motion]
enabled, breath_ms (≥4000 或 0), shimmer_ms (300–900 或 0),
drift_s (≥30 或 0), max_alpha (≤0.3), respect_reduced_motion

// [background]
kind: none|drift|aurora|ink, layer1, layer2
```

颜色接受 `#RGB` / `#RRGGBB` / `#RRGGBBAA` / `rgb(r,g,b)` / `rgba(r,g,b,a)`。

## 三、验收自查（逐条）

| # | 验收标准 | 结果 | 证据 |
| --- | --- | --- | --- |
| 1 | themes/ 下无旧格式主题可被加载 | ✅ | 旧 10 个 `.json` 已移入 `_archive-20261127/`；扫描只认 `.toml`；解析器对 `version != 2` 直接 `Err` |
| 2 | ThemeV2 schema 单测：缺字段/错类型/越界均回退或钳制 | ✅ | `custom_theme.rs` 12 项单测；覆盖最小文件、错类型、越界、未知键、版本 1、缺 id、BOM、颜色形式 |
| 3 | 热重载保存后 1 秒内生效；失败保持原主题 | ✅ | `DirWatcher`（非递归）监听整个 themes/；`on_themes_changed → refresh_visuals`；解析失败返回 `Err`，`custom` 为 `None` 即沿用当前 |
| 4 | 四套主题 × 四种格子形态目检通过 | ⏳ 待目检 | 四套均已真实加载成功（`mode`/`radius`/`gradient` 全部生效）；形态目检需部署新二进制后截图确认 |
| 5 | 渲染层字面量颜色扫描为零 | ✅ | `python scripts/check-theme-colours.py` → *No hard-coded colours in 14 render source files*；反向注入 `#FF0000` 可被抓出（exit 1） |
| 6 | motion.enabled=false 与系统减弱动效下完全静态 | ✅ | `Motion::is_active` 双条件；单测 `motion_respects_the_theme_switch_and_the_system_preference` 验证四种组合 |
| 7 | light 主题对比度抽检通过 | ✅ | 曙银实测 text_primary/surface = **4.66:1**（≥4.5）；其 base 明度 97%，符合亮色 ≥92% |

## 四、四套主题实测数据

| 主题 | scheme | 主对比度 | 圆角 | 模糊 | 颗粒 | 呼吸 | 漂移 | 背景 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 玄金·暗黑皇族金 | dark | 7.78:1 | 14 | 12 | 3% | 5200ms | 0 | none |
| 琉璃·极光玻璃 | dark | 7.98:1 | 16 | 22 | 2.8% | 6000ms | 60s | aurora |
| 墨玄·水墨朱砂 | dark | 7.71:1 | 12 | 8 | 3.5% | 4800ms | 45s | ink |
| 曙银·拂晓银白 | light | 4.66:1 | 14 | 14 | 2% | 5600ms | 55s | drift |

全部四条红线通过 `check-theme-contrast.py`：无纯黑纯白、文字对比度达标、面板饱和度 ≤20%、明度符合 scheme、颗粒 ≤5%、max_alpha ≤0.3、周期达标。

## 五、未完成 / 需确认

1. **四形态目检尚未执行**：需要把新二进制部署到运行实例后，逐主题逐形态截图确认。
2. **计划任务开机通道**（上一轮遗留）：本机沙箱拦截 `schtasks.exe`，无法实测注册闭环；参数构造有 3 项单测覆盖。

## 六、装饰层扩展（2026-11-28）

规范 v2 的五段键集未改动；为支持「有亮点」的视觉档次，`[material]` 新增一个**可选布尔键** `decor`（缺省 `false`）。老版本解析器遇到它会打印「未知配置项，已忽略」并照常加载主题 —— 向前兼容，不是破坏性变更。

`decor = true` 时，渲染层启用以下能力（全部由主题已有 token 推导，不新增颜色键）：

| 能力 | 实现位置 | 取值来源 |
|---|---|---|
| 图标磁贴 | `draw_icon_tile` | `surface_elevated`→`surface` 渐变；`border` 描边；`accent` 悬停描边+对角微光；`top_highlight` 顶缘 |
| 盘内金雾 | `draw_plate` 径向双层 | `[background] kind="drift"` 的 `layer1/layer2`，随 `drift_s` 慢速漂移（按主题开启；**玄金 `kind="none"`，不铺雾**） |
| 面板颗粒 | `draw_plate` 噪声平铺 | `grain_opacity`（≤5% 红线内） |
| 边缘内发光 | `draw_plate` 四边单向渐变 | `accent_glow`，强度随聚焦度与 `breath_ms` 呼吸 |
| 聚焦描边点亮 | `draw_plate` 末端 rim | `border`→`accent` 按 `attention` 插值 |
| 常驻动效节流 | `fence_window/ambient.rs` | 固定 12 Hz；主题开关与系统减弱动效任一关闭即全静态；窗口隐藏/卷起不请求帧 |

目前只有 `xuanjin-royal` 打开 `decor`，其余三套保持原样（分阶段推广）。
