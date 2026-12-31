# TCS-1 v1.1.0 (Candela): มาตรฐานการแปลงกราฟการเงินเป็นโทเค็นแบบไร้อาร์บิทราจ

**ภาษา:** [English](../README.md) · [中文](README.zh-CN.md) · [日本語](README.ja.md) · [Español](README.es.md) · **ภาษาไทย**

**Candela (TCS-1)** เป็นมาตรฐานเปิดที่ไม่ต้องใช้น้ำหนักโมเดล (`0 B`) สำหรับแปลงกราฟการเงิน 12 รูปแบบ (OHLCV, Heikin-Ashi, Renko, Range, Kagi, Point & Figure, Volume, Dollar, Tick, 3-Line Break, Imbalance และ Footprint Delta) รวมถึงเทนเซอร์ 1D–4D ให้เป็นเลขจำนวนเต็ม 64 บิตแบบ Gray code (`KToken64: u64`)

การใช้พิกัดลอการิทึมแบบ canonical ควบคู่กับฟังก์ชัน `asinh` (รองรับถึง ±60σ) การแบ่งชั้นบิต (`T0` 12b | `T1` 20b | `T2` 32b) และการอัปเดตสถานะแบบปิดวงรอบ ทำให้ TCS-1 รักษาอัตราผิดกฎอาร์บิทราจ `0.00%` ได้ทุกระดับความละเอียด พร้อมตัวส่งออกสำหรับไลบรารีกราฟโอเพนซอร์ส 5 ตัว (Lightweight Charts, Apache ECharts, Plotly.js, uPlot, Highcharts Stock), แบบจำลองพยากรณ์ HAR-RV + CTW, ระบบแบ็คเทสต์แบบขนาน, Agent Skill แบบ `npx`, และเซิร์ฟเวอร์ MCP JSON-RPC 2.0 ที่ไม่มี dependency ภายนอก

## ติดตั้งเป็น AI Agent Skill (Claude, Gemini, OpenAI Codex, Cursor ฯลฯ)

```sh
npx skills add johnnyduo/candela
```

ไฟล์ skill: [skills/candela/SKILL.md](../skills/candela/SKILL.md)

## ผลวัดจริง (`benchmarks/results.json`, N = 10,000 ต่อสภาวะตลาด)

*หมายเหตุ: แถวเปรียบเทียบวัดกับตัวแทนการควอนไทซ์แบบ closed-form (proxy, ไม่ใช่ checkpoint โมเดลที่เทรนแล้ว) เพื่อแยกวัดความแม่นยำ ช่วงหาง ความถูกต้องเชิงเรขาคณิต และความสอดคล้องของแบ็คเทสต์*

- **อัตราผิดกฎอาร์บิทราจ:** TCS-1 **0.00%** เทียบกับ BSQ-20b proxy **57.48% – 65.38%** และ FSQ `[8,5,5,5]` proxy **59.64% – 68.08%**
- **RMSE หุ้น Heston–Merton:** `T2` **0.299 bps** (พรีฟิกซ์ `T0+T1` 32b: **4.74 bps**) เทียบกับ BSQ proxy **104.60 bps** (MSE ต่ำกว่า **122,304×**)
- **คริปโตแฟลชแครช (-35%):** `T2` **0.464 bps** (แท่งแครช **5.48 bps**) เทียบกับ BSQ proxy **151.59 bps** (**1,512.2 bps**)
- **แบ็คเทสต์ขนาน (50,000 × 1,000):** 4 เธรด **64.6 ms** (**773.5M strat-bars/s**, เร็วกว่า 1 เธรด **241.7 ms** ถึง **3.74×**), Sharpe MAE **0.00096** เทียบกับ BSQ proxy **0.3148**
- **พยากรณ์ HAR-RV + CTW (256 เส้นทาง, H = 12):** **0.480 ms/หน้าต่าง**, vol MAE **34.12 bps**, ครอบคลุมช่วง 80%/90% ที่ **83.9% / 87.1%**, R² ในตัวอย่างเฉลี่ย = **0.197**
- **พีระมิด 4D (4 สินทรัพย์ × `[1,5,15,60]`):** ความต่างสูงสุดทุกค่า OHLC **4.787 bps**, Ledoit–Wolf δ = **0.712**
- **ความเร็วและขนาด:** Rust 1M แท่ง **3.54M enc/s · 6.02M dec/s** (**7,843.1 KiB `.kbin`**, `8.03 B/bar`) | Node WASM 100k **1.70M/s · 2.92M/s** (**174.4 KiB `.wasm`**) | Python `ctypes` **1.18M/s · 2.30M/s**
- **ผลทดสอบจริงจาก Binance และ WSS สด (`BTC/ETH/SOL/BNB`):** `BTCUSDT 1m` (4,995 แท่ง) `T2` RMSE **0.020 bps** (SQNR **50.64 dB**, arb **0.00%**, ρ = **0.9995**); `1d` (1,000 แท่ง) **0.716 bps** (BSQ proxy **269.07 bps**); รวมแท่งเทียบข้อมูลทางการ 5m/15m **0.000000 bps** (`T2`: **0.0209 / 0.0210 bps**); ทดสอบ WSS สด 12 วินาที `p50 = 42.63 µs` และตรงกันระดับบิตระหว่าง WASM↔CLI

## เริ่มใช้งานอย่างเร็ว

```sh
npx skills add johnnyduo/candela
cargo test --workspace && node mcp/test_mcp.mjs
node web/server.mjs   # http://127.0.0.1:8787/
```

สเปกมาตรฐาน: [docs/SPEC-TCS1.md](SPEC-TCS1.md) · Skill: [skills/candela/SKILL.md](../skills/candela/SKILL.md)
