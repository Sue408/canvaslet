/* 假数据替身（浏览器开发用）：引擎不在场时顶替真 SDK。
 *
 * 用法：组件页面 <script src="../sdk/mock.js"></script>——真 SDK 已在场（引擎注入）时
 * 本文件自动让位。API 形状与真 SDK 一致（subscribe / get）；数据是假的、节奏是真的。
 * 话题假数据按真 schema 增补：六个话题（time / screen / media / audio / system / almanac）。
 */
(() => {
  "use strict";
  if (window.canvaslet) {
    return; // 真 SDK 已在场（引擎注入）→ 让位
  }

  const API = 1;
  const subs = new Map(); // topic → Set<cb>
  const mockStart = Date.now();
  let mockPhase = 0;
  let mockTick = 0;

  function makeSample(topic) {
    if (topic === "time") {
      const now = new Date();
      return { epochMs: now.getTime(), tzOffsetMin: -now.getTimezoneOffset() };
    }
    if (topic === "screen") {
      // 单屏假数据（与真 schema 同步：monitors 全拓扑 + self 本画布所在屏）
      const me = {
        name: "\\\\.\\DISPLAY1",
        number: 1,
        primary: true,
        position: [0, 0],
        size: [1920, 1080],
        scale: 1,
      };
      return { monitors: [me], self: me };
    }
    if (topic === "media") {
      // 假曲目：进度按真实时钟自走（锚点语义与真引擎一致）
      const pos = (Date.now() - mockStart) % 180_000;
      return {
        active: true,
        sourceAppId: "mock.exe",
        title: "假数据替身 · 示例曲目",
        artist: "Mock Artist",
        album: "Mock Album",
        status: "playing",
        positionMs: Math.round(pos),
        durationMs: 180_000,
        atEpochMs: Date.now(),
        cover: null,
      };
    }
    if (topic === "audio") {
      // 假频谱：两个正弦叠加 + 高频滚降（视觉上像音乐）
      mockPhase += 0.16;
      const bars = Array.from({ length: 32 }, (_, i) => {
        const wobble = Math.abs(Math.sin(mockPhase + i * 0.35));
        const roam = 0.45 + 0.55 * Math.abs(Math.sin(mockPhase * 0.63 - i * 0.21));
        return Math.min(1, wobble * roam * (1 - i / 70));
      });
      const level = Math.min(1, (bars.reduce((a, b) => a + b, 0) / bars.length) * 2.4);
      return { level: Number(level.toFixed(3)), bars, atEpochMs: Date.now() };
    }
    if (topic === "system") {
      // 假系统状态：数值随身波动（预览用）
      mockTick += 1;
      const wave = Math.sin(mockTick * 0.23);
      return {
        battery: { percent: 87, charging: false, ac: false },
        cpu: { percent: Math.round((18 + 12 * wave) * 10) / 10 },
        mem: { usedMb: 12288 + Math.round(wave * 256), totalMb: 32768 },
        net: {
          up: true,
          downBps: Math.round(2_000_000 + wave * 1_500_000),
          upBps: Math.round(80_000 + wave * 60_000),
        },
      };
    }
    if (topic === "almanac") {
      return {
        epochMs: Date.now(),
        lunar: { year: 2026, month: 8, day: 28, leap: false },
        moonPhase: 0.42,
      };
    }
    throw new Error(`[mock] 未知话题：${topic}（假数据替身只供 time / screen / media / audio / system / almanac）`);
  }

  // 推送节奏（与真引擎对齐：time 30s 校时 / media 1s 对账 / audio 30fps 流）
  const CADENCE = { time: 30_000, screen: 5_000, media: 1_000, audio: 33, system: 2_000, almanac: 60_000 };
  const timers = new Map();

  function ensureTimer(topic) {
    if (timers.has(topic) || !CADENCE[topic]) return;
    timers.set(
      topic,
      setInterval(() => {
        const set = subs.get(topic);
        if (!set || set.size === 0) return;
        let sample;
        try {
          sample = makeSample(topic);
        } catch {
          return;
        }
        for (const cb of set) {
          try {
            cb(sample);
          } catch {
            /* 单个订阅者异常不影响其他订阅者 */
          }
        }
      }, CADENCE[topic]),
    );
  }

  window.canvaslet = {
    api: API,
    ready: Promise.resolve(),
    async subscribe(topic, cb) {
      const sample = makeSample(topic);
      let set = subs.get(topic);
      if (!set) {
        set = new Set();
        subs.set(topic, set);
      }
      set.add(cb);
      ensureTimer(topic);
      cb(sample);
      return async function unsubscribe() {
        set.delete(cb);
      };
    },
    async get(topic) {
      return makeSample(topic);
    },
    async regions(targets) {
      // 浏览器开发里没有引擎（没有原生窗口可控制）：只记日志、返回假成功
      console.debug("[mock] regions 声明：", targets);
      return { ok: true, count: Array.isArray(targets) ? targets.length : 0 };
    },
    async action(name, args) {
      // 浏览器开发里没有引擎：只记日志、返回假成功
      console.debug("[mock] action：", name, args);
      return { ok: true };
    },
    async actions() {
      return [
        { name: "launch", params: "alias: string —— [launcher] 注册的别名（假数据替身）" },
        { name: "media-control", params: 'op: "play-pause" | "next" | "previous" | "stop"' },
      ];
    },
  };
})();
