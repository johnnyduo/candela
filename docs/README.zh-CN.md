# TCS-1 v1.1.0 (Candela): 无套利、多分辨率金融图表分词标准

**语言:** [English](../README.md) · **中文** · [日本語](README.ja.md) · [Español](README.es.md) · [ภาษาไทย](README.th.md)

**Candela (TCS-1)** 是一个开源、零权重（`0 B` 神经网络参数）的金融图表分词规范，可将 12 种图表类型（OHLCV、平均 K 线 Heikin-Ashi、砖形图 Renko、区间图 Range、卡吉图 Kagi、点数图 P&F、成交量柱、成交额柱、Tick 柱、三线反转、失衡柱 Imbalance、足迹图 Footprint Delta）以及 1D–4D 张量统一映射为单个格雷码 64 位整数（`KToken64: u64`）。

标准不依赖训练后的编码器权重：通过规范对数流形、`asinh` 压缩（覆盖 ±60σ 极端波动）、格雷码分层前缀（`T0` 12b | `T1` 20b | `T2` 32b）及闭环因果状态更新，在任意平台保证 `0.00%` 套利违规与位级一致。项目同时提供 5 种开源图表库适配器（Lightweight Charts、Apache ECharts、Plotly.js、uPlot、Highcharts Stock）、HAR-RV + CTW 零权重波动率预测、多线程矩阵回测、通用 AI Agent Skill 以及零依赖 MCP JSON-RPC 2.0 服务端。

## 安装为 AI Agent Skill（Claude / Gemini / OpenAI Codex / Cursor 等）

```sh
npx skills add johnnyduo/candela
```

Skill 源文件：[skills/candela/SKILL.md](../skills/candela/SKILL.md)

## 实测结果（`benchmarks/results.json`，每种机制 N = 10,000）

*注: 以下对比行评估闭式离散化代理（不含预训练神经网络权重），用于隔离检验量化精度、极端尾值保留、无套利约束与回测一致性。*

- **套利违规率:** TCS-1 全层级 **0.00%**；对比 BSQ-20b 代理 **57.48% – 65.38%**、FSQ `[8,5,5,5]` 代理 **59.64% – 68.08%**
- **Heston–Merton 股票 RMSE:** `T2` **0.299 bps**（`T0+T1` 32 位前缀为 **4.74 bps**）对比 BSQ 代理 **104.60 bps**（MSE 降低 **122,304×**）
- **加密闪崩 (-35%) RMSE:** `T2` **0.464 bps**（单根闪崩 K 线误差 **5.48 bps**）对比 BSQ 代理 **151.59 bps**（**1,512.2 bps**）
- **并行矩阵回测 (50,000 × 1,000):** 4 线程 **64.6 ms**（**773.5M strat-bars/s**，较单线程 **241.7 ms** 快 **3.74×**），Sharpe MAE **0.00096** 对比 BSQ 代理 **0.3148**
- **HAR-RV + CTW 预测 (256 路径, H = 12):** **0.480 ms/窗口**，波动率 MAE **34.12 bps**，80%/90% 区间覆盖率 **83.9% / 87.1%**，样本内均值 R² = **0.197**
- **4D 金字塔一致性 (4 资产 × `[1,5,15,60]`):** 全 OHLC 最大偏差 **4.787 bps**，Ledoit–Wolf 收缩系数 δ = **0.712**
- **吞吐与体积:** Rust 100 万根 **3.54M enc/s · 6.02M dec/s**（**7,843.1 KiB `.kbin`**，`8.03 B/bar`）；Node WASM 10 万根 **1.70M/s · 2.92M/s**（**174.4 KiB `.wasm`**）；Python `ctypes` 10 万根 **1.18M/s · 2.30M/s**
- **币安实盘数据与实时 WSS (`BTC/ETH/SOL/BNB`):** `BTCUSDT 1m`（4,995 根）`T2` RMSE **0.020 bps**（SQNR **50.64 dB**，**0.00%** 套利违规，回测 ρ = **0.9995**）；`BTCUSDT 1d`（1,000 根）**0.716 bps**（对比 BSQ 代理 **269.07 bps**）；官方 5m/15m K 线聚合误差 **0.000000 bps**（`T2`: **0.0209 / 0.0210 bps**）；12 秒实时 WSS 20 帧延迟 `p50 = 42.63 µs`，WASM↔CLI 位级一致

## 快速运行

```sh
npx skills add johnnyduo/candela
cargo test --workspace && cargo build --release --workspace
cargo build --release --target wasm32-unknown-unknown -p tokcandle-wasm
python3 benchmarks/run_benchmarks.py
node mcp/test_mcp.mjs
node web/server.mjs   # 访问 http://127.0.0.1:8787/
```

协议规范：[docs/SPEC-TCS1.md](SPEC-TCS1.md) · Skill：[skills/candela/SKILL.md](../skills/candela/SKILL.md)
