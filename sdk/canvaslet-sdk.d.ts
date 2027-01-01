// canvaslet 契约 v1 注入对象的类型声明。
// schema 策略是「最简先行、只许追加」——这里与 data/ 的 provider 手写同步。

export interface TimeSample {
  /** Unix 毫秒（锚点） */
  epochMs: number;
  /** 本地时区偏移（分钟，东八区 = 480） */
  tzOffsetMin: number;
}

export interface MonitorInfo {
  name: string;
  number: number | null;
  primary: boolean;
  /** 物理像素 */
  position: [number, number];
  /** 物理像素 */
  size: [number, number];
  /** 系统缩放（1.0 = 100%） */
  scale: number;
}

export interface ScreenSample {
  /** 全拓扑 */
  monitors: MonitorInfo[];
  /** 本画布所在屏（出口注入；不在已知屏上 → null） */
  self: MonitorInfo | null;
}

export interface MediaSample {
  /** false = 无媒体会话（此时只有本字段） */
  active: boolean;
  /** 来源应用标识符 */
  sourceAppId?: string | null;
  title?: string | null;
  artist?: string | null;
  album?: string | null;
  status?: "playing" | "paused" | "stopped" | "closed" | "changing" | "opened";
  /** 进度锚点：真实进度 ≈ positionMs + (now − atEpochMs)（仅播放中插值；收到样本即采纳为新锚点） */
  positionMs?: number;
  /** 0 = 播放器未上报时间轴（此时不显示进度条） */
  durationMs?: number;
  /** 锚点时刻（Unix 毫秒；元数据，不参与变化判定） */
  atEpochMs?: number;
  /** 封面（data URL；无封面 = null） */
  cover?: string | null;
}

export interface AudioSample {
  /** 总电平 0–1 */
  level: number;
  /** 32 段频谱（0–1，低频 → 高频） */
  bars: number[];
  /** 采样锚点（Unix 毫秒） */
  atEpochMs: number;
}

export interface SystemSample {
  /** 无电池设备 = null；percent 未知 = null */
  battery: { percent: number | null; charging: boolean; ac: boolean | null } | null;
  /** 差值型：首帧 percent = null */
  cpu: { percent: number | null } | null;
  mem: { usedMb: number; totalMb: number } | null;
  /** up = 是否有活动物理网卡；速率差值型：首帧 null */
  net: { up: boolean; downBps: number | null; upBps: number | null } | null;
}

export interface AlmanacSample {
  /** 采样锚点（Unix 毫秒） */
  epochMs: number;
  /** 农历（系统历法直读；失败 = null）；year 为公历形式的农历年号，month 为月名号 1–12 */
  lunar: { year: number; month: number; day: number; leap: boolean } | null;
  /** 月相 0–1：0 新月 / 0.25 上弦 / 0.5 满月 / 0.75 下弦 */
  moonPhase: number;
}

export interface RegionRect {
  /** CSS px、视口坐标 */
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface ActionInfo {
  /** 动作名（[a-z0-9-] 字符集） */
  name: string;
  /** 参数说明（人话描述；能力清单展示用） */
  params: string;
}

export interface CanvasletTopics {
  time: TimeSample;
  screen: ScreenSample;
  media: MediaSample;
  audio: AudioSample;
  system: SystemSample;
  almanac: AlmanacSample;
}

export interface CanvasletApi {
  /** 引擎支持的契约版本 */
  readonly api: number;
  /** 握手完成（引擎拒载时 reject；画布会先被导航到安全模式页） */
  readonly ready: Promise<unknown>;
  /** 读·持续（推）：首帧立即回调，之后新样本走推送；返回退订函数 */
  subscribe<K extends keyof CanvasletTopics>(
    topic: K,
    cb: (sample: CanvasletTopics[K]) => void,
  ): Promise<() => Promise<void>>;
  /** 读·一次（拉） */
  get<K extends keyof CanvasletTopics>(topic: K): Promise<CanvasletTopics[K]>;
  /** 写·区域：声明可点区域（整表替换；[] = 清空 → 全穿透）；元素自动跟踪重报 */
  regions(targets: Array<Element | RegionRect>): Promise<unknown>;
  /** 写·动作：命令引擎做事（名字 + JSON 参数对象；参数由各动作自己把关） */
  action(name: string, args?: unknown): Promise<unknown>;
  /** 读·能力清单：可用动作与参数说明 */
  actions(): Promise<ActionInfo[]>;
}

declare global {
  interface Window {
    canvaslet: CanvasletApi;
  }
  const canvaslet: CanvasletApi;
}
