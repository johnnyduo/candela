# TCS-1 v1.1.0 (Candela): 無裁定・多重解像度の金融チャートトークン化標準

**言語:** [English](../README.md) · [中文](README.zh-CN.md) · **日本語** · [Español](README.es.md) · [ภาษาไทย](README.th.md)

**Candela (TCS-1)** は、12 種類の金融チャート（OHLCV、平均足、練行足、レンジバー、カギ足、P&F、出来高バー、売買代金バー、ティックバー、3 本新値足、インバランスバー、フットプリント）と 1D–4D テンソルを、単一のグレイコード化 64 ビット整数（`KToken64: u64`）へ変換する重みゼロ（`0 B`）のオープン標準です。

正規対数座標、±60σ まで対応する `asinh` 圧伸、3 段階プレフィックス（`T0` 12b | `T1` 20b | `T2` 32b）、および閉ループ状態更新により、全階層で裁定違反 `0.00%` とプラットフォーム間のビット一致を保証します。5 種類の OSS チャート出力（Lightweight Charts、Apache ECharts、Plotly.js、uPlot、Highcharts Stock）、HAR-RV + CTW 予測、並列行列バックテスト、AI Agent Skill、依存ゼロの MCP サーバーを同梱しています。

> **適用範囲:** TCS-1 は重みゼロの離散トークン化標準であり、Google TimesFM や Moirai のような学習済み予測モデルではありません。以下の比較行は閉形式の離散化プロキシを対象に、幾何整合性・テール保持・バックテスト再現性を検証した結果です。

## AI Agent Skill としてインストール（Claude / Gemini / OpenAI Codex / Cursor 等）

```sh
npx skills add johnnyduo/candela
```

Skill 定義：[skills/candela/SKILL.md](../skills/candela/SKILL.md)

## 実測値（`benchmarks/results.json`, 各レジーム N = 10,000）

- **裁定違反率:** TCS-1 **0.00%**（比較: BSQ-20b プロキシ **52.11% – 62.50%**、FSQ `[8,5,5,5]` プロキシ **53.41% – 73.68%**）
- **Heston–Merton RMSE:** `T2` **0.299 bps**（`T0+T1` 32b: **4.74 bps**）vs. BSQ プロキシ **119.96 bps**（MSE **160,858×** 低下）
- **暗号資産フラッシュクラッシュ (-35%):** `T2` **0.464 bps**（急落バー単体 **5.48 bps**）vs. BSQ プロキシ **173.96 bps**（**1,911.8 bps**）
- **並列バックテスト (50,000 × 1,000):** 4 スレッド **61.3 ms**（**815.9M strat-bars/s**／単一スレッド **222.7 ms** 比 **3.63×**）、Sharpe MAE **0.00096** vs. BSQ プロキシ **0.2383**
- **HAR-RV + CTW 予測 (256 パス, H = 12):** **0.459 ms/ウィンドウ**、ボラティリティ MAE **34.22 bps**、80%/90% 被覆率 **83.9% / 87.1%**、平均 R² = **0.196**
- **4D ピラミッド整合性 (4 資産 × `[1,5,15,60]`):** 最大誤差 **3.825 bps**、Ledoit–Wolf 縮小係数 δ = **0.712**
- **処理速度とサイズ:** Rust 100 万バー **3.92M enc/s · 6.25M dec/s**（**7,843.1 KB / 8.03 MB `.kbin`**、CSV 比 **8.47×** 小型）／Node WASM 10 万バー **1.65M/s · 2.92M/s**（**167.0 KB `.wasm`**）／Python `ctypes` **0.87M/s · 2.19M/s**
- **Binance 実データ & ライブ WSS (`BTC/ETH/SOL/BNB`):** `BTCUSDT 1m`（4,995 本）`T2` RMSE **0.020 bps**（SQNR **50.64 dB**、裁定違反 **0.00%**、ρ = **0.9995**）／`1d`（1,000 本）**0.716 bps**（BSQ プロキシ **313.56 bps**）／公式 5m・15m 集約誤差 **0.000000 bps**（`T2`: **0.0209 / 0.0210 bps**）／WSS 遅延 `p50 = 42.63 µs`、WASM↔CLI ビット一致

## クイックスタート

```sh
npx skills add johnnyduo/candela
cargo test --workspace && node mcp/test_mcp.mjs
node web/server.mjs   # http://127.0.0.1:8787/
```

仕様書：[docs/SPEC-TCS1.md](SPEC-TCS1.md) · Skill：[skills/candela/SKILL.md](../skills/candela/SKILL.md)
