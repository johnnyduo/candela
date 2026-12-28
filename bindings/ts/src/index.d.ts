export enum Tier {
  T0 = 0,
  T1 = 1,
  T2 = 2,
}

export enum ChartType {
  Ohlcv = 0,
  HeikinAshi = 1,
  Renko = 2,
  Range = 3,
  Kagi = 4,
  PointAndFigure = 5,
  VolumeBar = 6,
  DollarBar = 7,
  TickBar = 8,
  LineBreak = 9,
  ImbalanceBar = 10,
  Footprint = 11,
}

export enum CompetitorKind {
  KronosBsq20 = 0,
  ChronosBin4096 = 1,
  Fsq1000 = 2,
  PatchRevIn8 = 3,
}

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
  ohlcv: Float64Array,
  format?: ChartExportFormat | string,
  startTs?: number,
  stepSecs?: number
): unknown;

export interface TcsEngine {
  rawExports: WebAssembly.Exports;
  versionCode(): number;
  generateRegime(n: number, regime?: number, startPrice?: number, seed?: bigint): Float64Array;
  encode(ohlcv: Float64Array, anchorSigma?: number, dtRef?: number): { tokens: BigUint64Array; anchor: Float64Array };
  decode(tokens: BigUint64Array, anchor: Float64Array, tier?: Tier, dtRef?: number): Float64Array;
  bsqRoundtrip(ohlcv: Float64Array, window?: number): Float64Array;
  competitorRoundtrip(ohlcv: Float64Array, kind?: CompetitorKind, window?: number): Float64Array;
  convertChart(ohlcv: Float64Array, chartType: ChartType, param?: number): Float64Array;
  aggregateMonoid(ohlcv: Float64Array, factor?: number): Float64Array;
  backtestSweep(ohlcv: Float64Array, numStrats?: number, costBps?: number, barsPerYear?: number): BacktestMetric[];
  forecastMc(ohlcv: Float64Array, horizon?: number, numPaths?: number, dtRef?: number, seed?: bigint): ForecastOutputV2;
  forecastMcV2(ohlcv: Float64Array, horizon?: number, numPaths?: number, dtRef?: number, seed?: bigint): ForecastOutputV2;
  panel3dCov(panelOhlcv: Float64Array, numAssets: number, numBars: number): Panel3dCovResult;
  evaluateFidelity(refOhlcv: Float64Array, recOhlcv: Float64Array): FidelityReport;
  unpackTokenInfo(token: bigint, sigma: number, tier?: Tier): Float64Array;
}

export function loadTcsWasm(source?: URL | string | ArrayBuffer | Uint8Array): Promise<TcsEngine>;
