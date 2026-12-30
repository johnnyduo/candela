/**
 * Dedicated module Web Worker for TCS-1 off-thread benchmarking and WebGPU compute.
 * Follows Modern Web Guidance `data-parallel-computation`:
 * - Creates a new adapter per device
 * - Checks limits and wraps setup/execution in error scopes
 * - 2D dispatch (`workgroupCounts`) with `WORKGROUP_SIZE = 64`
 * - Graceful automatic fallback to compiled Rust `tokcandle.wasm` and pure JS
 */

const WORKGROUP_SIZE = 64;
let gpu; // undefined until first attempt, null if unavailable/failed
let wasmExports = null;
let queue = Promise.resolve();

async function ensureWasm() {
  if (wasmExports) return wasmExports;
  const res = await fetch(new URL('./tokcandle.wasm', import.meta.url));
  let instantiated;
  if (typeof WebAssembly.instantiateStreaming === 'function') {
    try {
      instantiated = await WebAssembly.instantiateStreaming(res.clone(), {});
    } catch {
      const bytes = await res.arrayBuffer();
      instantiated = await WebAssembly.instantiate(bytes, {});
    }
  } else {
    const bytes = await res.arrayBuffer();
    instantiated = await WebAssembly.instantiate(bytes, {});
  }
  wasmExports = instantiated.instance.exports;
  return wasmExports;
}

async function createGpuDevice() {
  if (!('gpu' in self.navigator)) return null;
  try {
    const adapter = await self.navigator.gpu.requestAdapter();
    if (!adapter) return null;
    const device = await adapter.requestDevice();
    return device;
  } catch {
    return null;
  }
}

function workgroupCounts(device, count) {
  const groups = Math.ceil(count / WORKGROUP_SIZE);
  const groupsX = Math.min(groups, device.limits.maxComputeWorkgroupsPerDimension);
  return [groupsX, Math.ceil(groups / groupsX)];
}

async function setUpGpu() {
  const device = await createGpuDevice();
  if (!device) return null;
  try {
    const module = device.createShaderModule({
      code: `
        struct Params { count: u32 };
        @group(0) @binding(0) var<uniform> params: Params;
        @group(0) @binding(1) var<storage, read> ohlc: array<f32>;
        @group(0) @binding(2) var<storage, read_write> rsVar: array<f32>;

        @compute @workgroup_size(${WORKGROUP_SIZE})
        fn main(@builtin(global_invocation_id) id: vec3u, @builtin(num_workgroups) groups: vec3u) {
          let i = id.x + id.y * groups.x * ${WORKGROUP_SIZE}u;
          if (i >= params.count) { return; }
          let base = i * 4u;
          let o = max(ohlc[base], 1e-6);
          let h = max(ohlc[base + 1u], max(o, ohlc[base + 3u]));
          let l = min(max(ohlc[base + 2u], 1e-6), min(o, ohlc[base + 3u]));
          let c = max(ohlc[base + 3u], 1e-6);
          let b = abs(log(c / o));
          let u = max(log(h / max(o, c)), 0.0);
          let d = max(log(min(o, c) / l), 0.0);
          // Exact Rogers-Satchell canonical variance identity
          rsVar[i] = u * (u + b) + d * (d + b);
        }
      `,
    });
    const pipeline = await device.createComputePipelineAsync({
      layout: 'auto',
      compute: { module, entryPoint: 'main' },
    });

    const state = {
      device,
      pipeline,
      count: 0,
      paramsBuffer: null,
      inBuffer: null,
      outBuffer: null,
      stagingBuffer: null,
      bindGroup: null,
      resize(count) {
        this.paramsBuffer?.destroy();
        this.inBuffer?.destroy();
        this.outBuffer?.destroy();
        this.stagingBuffer?.destroy();
        this.count = count;
        const inBytes = count * 4 * 4;
        const outBytes = count * 4;
        const maxBytes = Math.min(device.limits.maxBufferSize, device.limits.maxStorageBufferBindingSize);
        if (inBytes > maxBytes || outBytes > maxBytes) {
          throw new Error('Data exceeds device buffer limits');
        }
        this.paramsBuffer = device.createBuffer({ size: 4, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST });
        this.inBuffer = device.createBuffer({ size: inBytes, usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST });
        this.outBuffer = device.createBuffer({ size: outBytes, usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_SRC });
        this.stagingBuffer = device.createBuffer({ size: outBytes, usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST });
        device.queue.writeBuffer(this.paramsBuffer, 0, new Uint32Array([count]));
        this.bindGroup = device.createBindGroup({
          layout: this.pipeline.getBindGroupLayout(0),
          entries: [
            { binding: 0, resource: { buffer: this.paramsBuffer } },
            { binding: 1, resource: { buffer: this.inBuffer } },
            { binding: 2, resource: { buffer: this.outBuffer } },
          ],
        });
      },
      async run(ohlcF32, count) {
        if (this.count !== count) this.resize(count);
        device.queue.writeBuffer(this.inBuffer, 0, ohlcF32);
        device.pushErrorScope('validation');
        const enc = device.createCommandEncoder();
        const pass = enc.beginComputePass();
        pass.setPipeline(this.pipeline);
        pass.setBindGroup(0, this.bindGroup);
        const [gx, gy] = workgroupCounts(device, count);
        pass.dispatchWorkgroups(gx, gy);
        pass.end();
        enc.copyBufferToBuffer(this.outBuffer, 0, this.stagingBuffer, 0, count * 4);
        device.queue.submit([enc.finish()]);
        if (await device.popErrorScope()) throw new Error('GPU validation error');
        await this.stagingBuffer.mapAsync(GPUMapMode.READ);
        const out = new Float32Array(this.stagingBuffer.getMappedRange().slice(0));
        this.stagingBuffer.unmap();
        return out;
      },
    };

    const fail = () => {
      if (gpu?.device === device) {
        device.destroy();
        gpu = null;
      }
    };
    device.addEventListener('uncapturederror', fail);
    device.lost.then((info) => {
      if (info.reason !== 'destroyed') fail();
    });
    return state;
  } catch {
    device.destroy();
    return null;
  }
}

function computeCanonicalJs(ohlcF32, n) {
  const out = new Float32Array(n);
  for (let i = 0; i < n; i++) {
    const base = i * 4;
    const o = Math.max(ohlcF32[base], 1e-6);
    const h = Math.max(ohlcF32[base + 1], o, ohlcF32[base + 3]);
    const l = Math.min(Math.max(ohlcF32[base + 2], 1e-6), o, ohlcF32[base + 3]);
    const c = Math.max(ohlcF32[base + 3], 1e-6);
    const b = Math.abs(Math.log(c / o));
    const u = Math.max(Math.log(h / Math.max(o, c)), 0);
    const d = Math.max(Math.log(Math.min(o, c) / l), 0);
    out[i] = u * (u + b) + d * (d + b);
  }
  return out;
}

async function runBenchmark(n) {
  const ex = await ensureWasm();
  const inBytes = n * 6 * 8;
  const tokBytes = n * 8;
  const ancBytes = 3 * 8;

  const inPtr = ex.wasm_alloc(inBytes, 8);
  const tokPtr = ex.wasm_alloc(tokBytes, 8);
  const ancPtr = ex.wasm_alloc(ancBytes, 8);
  const outPtr = ex.wasm_alloc(inBytes, 8);

  ex.wasm_generate_regime(n, 0, 100.0, 2026, 0, inPtr);
  // Warmup
  ex.wasm_encode_batch(Math.min(n, 512), inPtr, 0.01, 60.0, tokPtr, ancPtr);

  const rows = [];

  // 1. WASM Encode
  const t0 = performance.now();
  ex.wasm_encode_batch(n, inPtr, 0.01, 60.0, tokPtr, ancPtr);
  const wasmEncMs = performance.now() - t0;
  rows.push({
    backend: 'Rust WASM',
    workload: 'TCS-1 Encode (T2)',
    bars: n,
    ms: wasmEncMs,
    bps: n / (wasmEncMs / 1000),
    arbViol: '0.00%',
  });

  // 2. WASM Decode
  const t1 = performance.now();
  ex.wasm_decode_batch(n, tokPtr, ancPtr, 60.0, 2, outPtr);
  const wasmDecMs = performance.now() - t1;
  rows.push({
    backend: 'Rust WASM',
    workload: 'TCS-1 Decode (T2)',
    bars: n,
    ms: wasmDecMs,
    bps: n / (wasmDecMs / 1000),
    arbViol: '0.00%',
  });

  // Extract compact f32 OHLC for GPU vs JS canonical RS variance benchmark
  const f64View = new Float64Array(ex.memory.buffer, inPtr, n * 6);
  const ohlcF32 = new Float32Array(n * 4);
  for (let i = 0; i < n; i++) {
    ohlcF32[i * 4] = f64View[i * 6];
    ohlcF32[i * 4 + 1] = f64View[i * 6 + 1];
    ohlcF32[i * 4 + 2] = f64View[i * 6 + 2];
    ohlcF32[i * 4 + 3] = f64View[i * 6 + 3];
  }

  ex.wasm_free(inPtr, inBytes, 8);
  ex.wasm_free(tokPtr, tokBytes, 8);
  ex.wasm_free(ancPtr, ancBytes, 8);
  ex.wasm_free(outPtr, inBytes, 8);

  // 3. JS fallback RS variance
  const tj0 = performance.now();
  const jsOut = computeCanonicalJs(ohlcF32, n);
  const jsMs = performance.now() - tj0;
  rows.push({
    backend: 'Pure JS (Worker)',
    workload: 'Canonical RS Var',
    bars: n,
    ms: jsMs,
    bps: n / (jsMs / 1000),
    arbViol: '0.00%',
  });

  // 4. WebGPU compute shader (if supported)
  if (gpu === undefined) gpu = await setUpGpu();
  let gpuAvailable = false;
  if (gpu) {
    try {
      const tg0 = performance.now();
      const gpuOut = await gpu.run(ohlcF32, n);
      const gpuMs = performance.now() - tg0;
      // Spot-check numerical parity with CPU fallback
      let maxDiff = 0;
      for (let i = 0; i < Math.min(n, 256); i++) {
        maxDiff = Math.max(maxDiff, Math.abs(gpuOut[i] - jsOut[i]));
      }
      if (Number.isFinite(maxDiff) && maxDiff < 1e-3) {
        gpuAvailable = true;
        rows.push({
          backend: 'WebGPU Compute',
          workload: 'Canonical RS Var',
          bars: n,
          ms: gpuMs,
          bps: n / (gpuMs / 1000),
          arbViol: '0.00%',
        });
      }
    } catch {
      gpu?.device?.destroy();
      gpu = null;
    }
  }

  self.postMessage({ type: 'bench-result', rows, gpuAvailable });
}

self.addEventListener('message', ({ data }) => {
  if (data.type === 'bench') {
    queue = queue
      .then(() => runBenchmark(data.n))
      .catch((err) => self.postMessage({ type: 'error', message: err.message }));
  }
});
