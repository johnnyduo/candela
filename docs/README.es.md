# TCS-1 v1.1.0 (Candela): Estándar Libre de Arbitraje para Tokenización de Gráficos Financieros

**Idiomas:** [English](../README.md) · [中文](README.zh-CN.md) · [日本語](README.ja.md) · **Español** · [ภาษาไทย](README.th.md)

**Candela (TCS-1)** es una especificación abierta y sin pesos neuronales (`0 B`) que codifica 12 tipos de gráficos (OHLCV, Heikin-Ashi, Renko, Range, Kagi, Point & Figure, Volumen, Dólar, Tick, 3-Line Break, Imbalance y Footprint Delta) y tensores 1D–4D en un único entero de 64 bits con código Gray (`KToken64: u64`).

Mediante coordenadas logarítmicas canónicas, compansión `asinh` hasta ±60σ, planos jerárquicos (`T0` 12b | `T1` 20b | `T2` 32b) y actualización causal en lazo cerrado, TCS-1 garantiza `0.00%` de violaciones de arbitraje en todos los niveles. Incluye exportadores para 5 librerías de gráficos (Lightweight Charts, Apache ECharts, Plotly.js, uPlot, Highcharts Stock), pronóstico HAR-RV + CTW, backtest matricial paralelo, un Agent Skill instalable con `npx` y un servidor MCP JSON-RPC 2.0 sin dependencias.

## Instalar como Agent Skill (Claude, Gemini, OpenAI Codex, Cursor, etc.)

```sh
npx skills add johnnyduo/candela
```

Archivo del skill: [skills/candela/SKILL.md](../skills/candela/SKILL.md)

## Resultados Medidos (`benchmarks/results.json`, N = 10,000)

*Nota: las filas comparativas evalúan proxies cerrados de discretización (sin pesos neuronales preentrenados) para aislar fidelidad, colas, validez geométrica y paridad de backtest.*

- **Violaciones de arbitraje:** TCS-1 **0.00%** frente a proxy BSQ-20b **57.48% – 65.38%** y proxy FSQ `[8,5,5,5]` **59.64% – 68.08%**
- **RMSE Heston–Merton:** `T2` **0.299 bps** (prefijo `T0+T1` 32b: **4.74 bps**) frente a proxy BSQ **104.60 bps** (MSE **122,304×** menor)
- **Flash Crash Cripto (-35%):** `T2` **0.464 bps** (vela del choque **5.48 bps**) frente a proxy BSQ **151.59 bps** (**1,512.2 bps**)
- **Backtest paralelo (50,000 × 1,000):** 4 hilos **64.6 ms** (**773.5M strat-bars/s**, **3.74×** frente a 1 hilo **241.7 ms**), MAE Sharpe **0.00096** frente a proxy BSQ **0.3148**
- **Pronóstico HAR-RV + CTW (256 rutas, H = 12):** **0.480 ms/ventana**, MAE vol. **34.12 bps**, cobertura PI 80%/90% **83.9% / 87.1%**, R² medio en muestra = **0.197**
- **Pirámide 4D (4 activos × `[1,5,15,60]`):** discrepancia máx. OHLC **4.787 bps**, Ledoit–Wolf δ = **0.712**
- **Rendimiento:** Rust 1M velas **3.54M enc/s · 6.02M dec/s** (**7,843.1 KiB `.kbin`**, `8.03 B/bar`) | Node WASM 100k **1.70M/s · 2.92M/s** (**174.4 KiB `.wasm`**) | Python `ctypes` **1.18M/s · 2.30M/s**
- **Validación Real Binance y WSS en Vivo (`BTC/ETH/SOL/BNB`):** `BTCUSDT 1m` (4,995 velas) `T2` RMSE **0.020 bps** (SQNR **50.64 dB**, **0.00%** arb., ρ = **0.9995**); `1d` (1,000 velas) **0.716 bps** (proxy BSQ **269.07 bps**); agregación oficial 5m/15m **0.000000 bps** (`T2`: **0.0209 / 0.0210 bps**); prueba WSS 12s `p50 = 42.63 µs`, paridad exacta WASM↔CLI

## Inicio Rápido

```sh
npx skills add johnnyduo/candela
cargo test --workspace && node mcp/test_mcp.mjs
node web/server.mjs   # http://127.0.0.1:8787/
```

Especificación: [docs/SPEC-TCS1.md](SPEC-TCS1.md) · Skill: [skills/candela/SKILL.md](../skills/candela/SKILL.md)
