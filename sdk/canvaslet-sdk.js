/* canvaslet 契约 SDK · v1
 *
 * 由引擎注入到每个画布页面（在页面脚本之前执行）；浏览器开发时由 sdk/mock.js 顶替。
 * 单一真源：引擎编译期内嵌本文件（src-tauri/src/desktop/window.rs 的 include_str!）。
 *
 * 心智模型：读走话题（推拉两种），写走动作，点到靠区域，搬家听生命周期。
 * 提供：handshake（自动）+ subscribe（推，首帧随返回值）+ unsubscribe + get（拉）+
 *       regions（区域）+ action（写）/ actions（能力清单）。
 * 错误处理：所有 Promise 拒绝都可被组件捕获；引擎拒载（版本不符）时画布会被导航到安全模式页。
 */
(() => {
  "use strict";
  // 引擎自带页（安全模式页等）不参与契约：本 SDK 挂在 webview 上、每次导航后都会重跑
  // （拒载导航到安全页时也会执行）——这里自我禁用，不给安全页建会话。
  // 注意：自定义协议在 Windows 上形如 http://canvaslet-engine.localhost/…（协议名在主机名里）。
  if (location.hostname === "canvaslet-engine.localhost") {
    return;
  }
  const internals = window.__TAURI_INTERNALS__;
  if (!internals || typeof internals.invoke !== "function") {
    return; // 浏览器环境：让位给 sdk/mock.js（假数据替身）
  }

  // 渲染环境策略：桌面画布不是浏览器——禁用 WebView2 默认右键菜单（它带着「刷新 / 打印 /
  // 另存为」，既暴露 Web 本质，也会打断渲染）。只是 preventDefault、不吞事件：组件要右键
  // 交互，照常监听 contextmenu 自己画 DOM 菜单即可。
  window.addEventListener("contextmenu", (e) => e.preventDefault());

  const API = 1;
  const invoke = (cmd, args) => internals.invoke(cmd, args);

  // 懒握手：第一次使用契约（ready / subscribe / get）时才声明版本。
  // 纯展示组件（不碰 canvaslet.*）零登记——引擎侧没有它的会话；版本对不上 → 引擎把画布
  // 导航去安全模式页（拒载，不裸奔）。
  let handshake = null;
  function ensureReady() {
    if (handshake === null) {
      handshake = invoke("canvaslet_handshake", { api: API });
      handshake.catch(() => {
        // 防「组件没 await」时的未处理拒绝刷屏；真实失败仍经同一 Promise 向组件传播
      });
    }
    return handshake;
  }

  /**
   * 读·持续（推）：首帧立即回调（sticky），之后每次新样本走事件推送。
   * @param {string} topic
   * @param {(sample: unknown) => void} cb
   * @returns {Promise<() => Promise<void>>} 退订函数
   */
  async function subscribe(topic, cb) {
    await ensureReady();
    const event = `topic:${topic}`;
    const handler = internals.transformCallback((msg) => cb(msg.payload), false);
    // 监听目标 = **本窗口**。别写 `{kind:"Any"}`：那是「所有窗口的事件都收」——每块画布
    // 都会把别块画布的话题事件再跑一遍（双画布实测：audio 的处理器每拍跑两次，
    // 静音心跳从 2 条/秒变成 4 条/秒），而且 screen 话题按画布注入的 `self` 会串台
    // （2026-10-20 实机发现，见 NOTES §二）。
    const eventId = await invoke("plugin:event|listen", {
      event,
      target: { kind: "WebviewWindow", label: internals.metadata.currentWindow.label },
      handler,
    });
    let res;
    try {
      res = await invoke("canvaslet_subscribe", { topic });
    } catch (err) {
      // 订阅失败：撤掉已挂的监听，不吞错
      await invoke("plugin:event|unlisten", { event, eventId }).catch(() => {});
      throw err;
    }
    cb(res.sample);
    return async function unsubscribe() {
      await invoke("canvaslet_unsubscribe", { topic }).catch(() => {});
      await invoke("plugin:event|unlisten", { event, eventId }).catch(() => {});
    };
  }

  /** 读·一次（拉）：拿一份最新样本（不建订阅）。 */
  async function get(topic) {
    await ensureReady();
    const res = await invoke("canvaslet_get", { topic });
    return res.sample;
  }

  // ===== 区域（点到靠区域）：声明可点区域，其余位置保持全穿透 =====
  // 只上报几何数字（客户区物理像素）；点击不经过 SDK——「门」（整窗穿透）由引擎按这份声明
  // 开合，门一开，真实鼠标事件走原生链路进 DOM（组件写普通 addEventListener 即可）。
  const REGION_SYNC_MS = 250;
  let regionWatch = null; // { timer }：元素区域表的自动对账器

  function stopRegionWatch() {
    if (regionWatch !== null) {
      clearInterval(regionWatch.timer);
      regionWatch = null;
    }
  }

  // DOM 元素与数值矩形统一换算成「客户区物理像素」[x, y, w, h]（视口原点 ≈ 客户区原点）。
  function rectsFor(elements, staticRects) {
    const dpr = window.devicePixelRatio || 1;
    const out = [];
    for (const el of elements) {
      const r = el.getBoundingClientRect();
      if (r.width > 0 && r.height > 0) {
        out.push([r.left * dpr, r.top * dpr, r.width * dpr, r.height * dpr]);
      }
    }
    for (const [x, y, w, h] of staticRects) {
      if (w > 0 && h > 0) {
        out.push([x * dpr, y * dpr, w * dpr, h * dpr]);
      }
    }
    return out;
  }

  /**
   * 写·区域（点到靠区域）：声明可点区域，**整表替换**（传 [] = 清空 → 全穿透）。
   * @param {(Element | {x:number,y:number,w:number,h:number})[]} targets
   *   DOM 元素（推荐）或数值矩形——都是 CSS px、视口坐标，SDK 统一 ×DPR 换算成物理像素。
   *   元素会被持续跟踪：布局 / DPR 变化自动重报（约 250ms 对账、变了才发）；数值矩形是静态快照。
   */
  async function regions(targets) {
    await ensureReady();
    stopRegionWatch();
    const list = Array.isArray(targets) ? targets : [];
    const elements = [];
    const staticRects = [];
    for (const t of list) {
      if (typeof Element !== "undefined" && t instanceof Element) {
        elements.push(t);
      } else if (
        t &&
        typeof t === "object" &&
        ["x", "y", "w", "h"].every((k) => typeof t[k] === "number")
      ) {
        staticRects.push([t.x, t.y, t.w, t.h]);
      }
    }
    const res = await invoke("canvaslet_regions", { rects: rectsFor(elements, staticRects) });
    if (elements.length > 0) {
      let last = JSON.stringify(rectsFor(elements, staticRects));
      const timer = setInterval(() => {
        const next = rectsFor(elements, staticRects);
        const key = JSON.stringify(next);
        if (key === last) return;
        last = key;
        // 自动重报失败不打断组件（引擎侧有日志；被拒时旧表不动）
        invoke("canvaslet_regions", { rects: next }).catch(() => {});
      }, REGION_SYNC_MS);
      regionWatch = { timer };
    }
    return res;
  }

  /**
   * 写·动作：命令引擎做事（名字 + JSON 参数对象；参数由各动作自己把关）。
   * @param {string} name 动作名（`canvaslet.actions()` 可查）
   * @param {unknown} [args] JSON 参数对象（各动作自定义；可省）
   * @returns {Promise<unknown>} 动作结果
   */
  async function action(name, args) {
    await ensureReady();
    const res = await invoke("canvaslet_action", { name, args: args ?? null });
    return res.result;
  }

  /** 读·能力清单：引擎支持的动作与参数说明（能力可发现）。 */
  async function actions() {
    await ensureReady();
    const res = await invoke("canvaslet_actions", {});
    return res.actions;
  }

  window.canvaslet = {
    api: API,
    get ready() {
      return ensureReady();
    },
    subscribe,
    get,
    regions,
    action,
    actions,
  };
})();
