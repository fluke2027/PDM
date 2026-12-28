// Two small jobs on each page: noticing the "skip PDM" key while a link is clicked, and showing a download button on videos.
(() => {
  let key = "Alt", host, box, video, closed = false;
  chrome.storage.local.get("rules").then(({ rules }) => { if (rules && rules.key) key = rules.key; }); chrome.storage.onChanged.addListener(c => { if (c.rules && c.rules.newValue) key = c.rules.newValue.key; });
  const held = e => ({ Alt: e.altKey, Ctrl: e.ctrlKey, Shift: e.shiftKey })[key] === true;
  for (const t of ["pointerdown", "click"]) addEventListener(t, e => { if (e.isTrusted && held(e)) ask({ type: "skip" }); }, true);
  // Firefox does nothing on Alt and a click, so there the click is repeated without the key.
  if (chrome.runtime.getURL("").startsWith("moz-")) addEventListener("click", async e => { const a = e.isTrusted && !e.defaultPrevented && e.button === 0 && e.altKey && key === "Alt" && e.composedPath().find(n => n.localName === "a" && n.href); if (!a) return; e.preventDefault(); await ask({ type: "skip" }); a.click(); });
  async function ask(m) { try { return await chrome.runtime.sendMessage(m); } catch { return null; } }   // the extension was reloaded

  chrome.runtime.onMessage.addListener(m => { if (m.type === "videos") look(); });
  // On YouTube the page's address says which video it is, and moving to another one doesn't load a new page.
  const tube = /(^|\.)youtube(-nocookie)?\.com$/.test(location.hostname), playing = () => /^\/(watch|shorts\/|embed\/|live\/)/.test(location.pathname);
  if (tube) { let asked = ""; const wait = setInterval(() => { if (closed || host) clearInterval(wait); else if (playing() && asked !== location.href && pick()) { asked = location.href; look(); } }, 1500); }
  // The video being looked at: the one under the mouse, or else the one with most of it on screen. `since` is when it began to show what it shows now.
  let mx = -1, my = -1; const began = new WeakMap(); addEventListener("mousemove", e => { mx = e.clientX; my = e.clientY; }, { passive: true, capture: true });
  function pick() {
    let best, most = 0;
    for (const v of document.querySelectorAll("video")) {
      const r = v.getBoundingClientRect(), w = Math.min(r.right, innerWidth) - Math.max(r.left, 0), h = Math.min(r.bottom, innerHeight) - Math.max(r.top, 0), b = began.get(v); if (!b || b.src !== v.currentSrc) began.set(v, { src: v.currentSrc, at: Date.now() });
      if (r.width * r.height < 200 * 110 || w < 100 || h < 60 || getComputedStyle(v).visibility === "hidden") continue; const under = mx >= r.left && mx < r.right && my >= r.top && my < r.bottom, n = w * h * (under ? 1000 : v === video ? 1.3 : 1); if (n > most) { most = n; best = v; }
    } return best;
  }
  const on = () => ({ src: video.currentSrc, secs: Number.isFinite(video.duration) ? video.duration : 0, since: (began.get(video) || {}).at || 0 });
  async function look() {
    if (closed || host || !(video = pick())) { if (!closed && !host && !tube) setTimeout(() => { if (!host && pick()) look(); }, 1500); return; }
    if (!await ask({ type: "any", page: location.href }) || host) return; show();
  }
  function show() {
    host = document.createElement("div"); host.style.cssText = "all:initial;position:fixed;z-index:2147483647;display:none"; box = host.attachShadow({ mode: "closed" });
    box.innerHTML = `<style>
      :host{color-scheme:dark}div,button{font:13px "Segoe UI",system-ui,sans-serif;box-sizing:border-box}
      .bar{display:flex;background:#2b2d31;border:1px solid #43464c;border-radius:6px;overflow:hidden;box-shadow:0 2px 8px #0008}
      button{border:0;background:none;color:#e8eaed;padding:7px 11px;cursor:pointer;text-align:left}button:hover,button:focus-visible{background:#383b41;outline:0}
      .x{color:#a0a6ae;border-left:1px solid #43464c;padding:7px 9px}.list{margin-top:4px;background:#2b2d31;border:1px solid #43464c;border-radius:6px;max-width:320px;overflow:hidden;box-shadow:0 2px 8px #0008}
      .list button{display:block;width:100%}.list small{display:block;color:#a0a6ae;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
    </style><div class="bar"><button class="go">Download video</button><button class="x" title="Hide" aria-label="Hide">\u2715</button></div><div class="list" hidden></div>`;
    const $ = s => box.querySelector(s), say = t => { $(".go").textContent = t; setTimeout(() => { $(".go").textContent = "Download video"; }, 2500); };
    let from = null; const take = async i => { $(".list").hidden = true; say(await ask({ type: "grab", i, page: location.href }) ? "Sent to PDM" : "PDM didn't answer"); };
    $(".x").onclick = e => { if (e.isTrusted) { closed = true; host.remove(); clearInterval(timer); } };
    $(".go").onclick = async e => {
      if (!e.isTrusted) return; const l = $(".list"); if (!l.hidden) { l.hidden = true; return; } from = video; $(".go").textContent = "Looking..."; const list = await ask({ type: "videos", page: location.href, on: on() }) || []; $(".go").textContent = "Download video";
      if (!list.length) return say("PDM didn't find it"); if (list[0].sure) return take(list[0].i); l.replaceChildren();
      for (const v of list) { const b = document.createElement("button"), s = document.createElement("small"); b.textContent = v.label; s.textContent = v.name; b.append(s); b.onclick = e => { if (e.isTrusted) take(v.i); }; l.append(b); } l.hidden = false;
    };
    const place = () => {
      if ($(".list").hidden || !video.isConnected) video = pick() || video; if (from && from !== video) { $(".list").hidden = true; from = null; } const r = video.getBoundingClientRect(), ok = video.isConnected && (!tube || playing()) && r.width >= 200 && r.height >= 110 && r.bottom > 40 && r.top < innerHeight && !document.fullscreenElement;
      host.style.display = ok ? "block" : "none"; if (ok) { host.style.top = Math.max(4, r.top + 10) + "px"; host.style.right = Math.max(4, document.documentElement.clientWidth - r.right + 10) + "px"; }
    };
    (document.body || document.documentElement).append(host); place(); const timer = setInterval(place, 400); addEventListener("scroll", place, { passive: true, capture: true });
  }
})();
