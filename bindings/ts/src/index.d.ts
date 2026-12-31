export declare const Tier: {
  readonly T0: 0;
  readonly T1: 1;
  readonly T2: 2;
};
export type Tier = (typeof Tier)[keyof typeof Tier];

export declare const ChartType: {
  readonly Ohlcv: 0;
  readonly HeikinAshi: 1;
  readonly Renko: 2;
  readonly Range: 3;
  readonly Kagi: 4;
  readonly PointAndFigure: 5;
  readonly VolumeBar: 6;
  readonly DollarBar: 7;
  readonly TickBar: 8;
  readonly LineBreak: 9;
  readonly ImbalanceBar: 10;
  readonly Footprint: 11;
};
export type ChartType = (typeof ChartType)[keyof typeof ChartType];

export declare const CompetitorKind: {
  readonly KronosBsq20: 0;
  readonly ChronosBin4096: 1;
  readonly Fsq1000: 2;
  readonly PatchRevIn8: 3;
  readonly KronosBsq20Repaired: 4;
  readonly KitLogRatio40: 5;
  readonly LinearCanonical64: 6;
};
export type CompetitorKind = (typeof CompetitorKind)[keyof typeof CompetitorKind];

export type ChartExportFormat =
  | 'lightweight-charts'
  | 'echarts'
  | 'plotly'
  | 'uplot'
  | 'highcharts';

export interface FidelityReport {
  rmseBps: number;
  maeBps: number;
  mseBps2: number;
  p999ErrBps: number;
  maxErrBps: number;
  gkVolErrPct: number;
  rsVolErrPct: number;
  arbitrageViolationRate: number;
}

export interface BacktestMetric {
  totalReturn: number;
  cagr: number;
  sharpe: number;
  sortino: number;
  calmar: number;
  maxDrawdown: number;
  winRate: number;
  turnover: number;
  finalEquity: number;
}

export interface ForecastOutput {
  median: Float64Array;
  p10: Float64Array;
  p25: Float64Array;
  p75: Float64Array;
  p90: Float64Array;
  predVolatility: Float64Array;
  probUp: Float64Array;
}

export interface ForecastOutputV2 extends ForecastOutput {
  p05: Float64Array;
  p95: Float64Array;
  var95Pct: number;
  cvar95Pct: number;
  harR2: number;
}

export interface Panel3dCovResult {
  shrinkageIntensity: number;
  corr: Float64Array;
  vols: Float64Array;
}

export function exportChartData(
  ohlcv: Float64Array | readonly number[],
  format?: ChartExportFormat | string,
  startTs?: number,
  stepSecs?: number
): unknown;

export interface TcsEngine {
  rawExports: WebAssembly.Exports;
  versionCode(): number;
  generateRegime(n: number, regime?: number, startPrice?: number, seed?: bigint): Float64Array;
  encode(ohlcv: Float64Array | readonly number[], anchorSigma?: number, dtRef?: number): { tokens: BigUint64Array; anchor: Float64Array };
  decode(tokens: BigUint64Array | readonly bigint[], anchor: Float64Array | readonly number[], tier?: Tier, dtRef?: number): Float64Array;
  bsqRoundtrip(ohlcv: Float64Array | readonly number[], window?: number): Float64Array;
  competitorRoundtrip(ohlcv: Float64Array | readonly number[], kind?: CompetitorKind, window?: number): Float64Array;
  convertChart(ohlcv: Float64Array | readonly number[], chartType: ChartType, param?: number): Float64Array;
  aggregateMonoid(ohlcv: Float64Array | readonly number[], factor?: number): Float64Array;
  backtestSweep(ohlcv: Float64Array | readonly number[], numStrats?: number, costBps?: number, barsPerYear?: number): BacktestMetric[];
  forecastMc(ohlcv: Float64Array | readonly number[], horizon?: number, numPaths?: number, dtRef?: number, seed?: bigint): ForecastOutputV2;
  forecastMcV2(ohlcv: Float64Array | readonly number[], horizon?: number, numPaths?: number, dtRef?: number, seed?: bigint): ForecastOutputV2;
  panel3dCov(panelOhlcv: Float64Array | readonly number[], numAssets: number, numBars: number): Panel3dCovResult;
  evaluateFidelity(refOhlcv: Float64Array | readonly number[], recOhlcv: Float64Array | readonly number[]): FidelityReport;
  unpackTokenInfo(token: bigint, sigma: number, tier?: Tier): Float64Array;
}

export function loadTcsWasm(source?: URL | string | ArrayBuffer | Uint8Array): Promise<TcsEngine>;
