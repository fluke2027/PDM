// Two small jobs on each page: noticing the "skip PDM" key while a link is clicked, and showing a download button on videos.
(() => {
  let key = "Alt", host, box, video, closed = false;
  chrome.storage.local.get("rules").then(({ rules }) => { if (rules && rules.key) key = rules.key; }); chrome.storage.onChanged.addListener(c => { if (c.rules && c.rules.newValue) key = c.rules.newValue.key; });
  const held = e => ({ Alt: e.altKey, Ctrl: e.ctrlKey, Shift: e.shiftKey })[key] === true;
  for (const t of ["pointerdown", "click"]) addEventListener(t, e => { if (e.isTrusted && held(e)) ask({ type: "skip" }); }, true);
  async function ask(m) { try { return await chrome.runtime.sendMessage(m); } catch { return null; } }   // the extension was reloaded

  chrome.runtime.onMessage.addListener(m => { if (m.type === "videos") look(); });
  // On YouTube the page's address says which video it is, and moving to another one doesn't load a new page.
  const tube = /(^|\.)youtube(-nocookie)?\.com$/.test(location.hostname), playing = () => /^\/(watch|shorts\/|embed\/|live\/)/.test(location.pathname);
  if (tube) { let asked = ""; const wait = setInterval(() => { if (closed || host) clearInterval(wait); else if (playing() && asked !== location.href && biggest()) { asked = location.href; look(); } }, 1500); }
  function biggest() { let best, area = 200 * 110; for (const v of document.querySelectorAll("video")) { const r = v.getBoundingClientRect(), a = r.width * r.height; if (a >= area && getComputedStyle(v).visibility !== "hidden") { best = v; area = a; } } return best; }
  async function look() {
    if (closed || host || !(video = biggest())) { if (!closed && !host && !tube) setTimeout(() => { if (!host && biggest()) look(); }, 1500); return; }
    const list = await ask({ type: "videos", page: location.href }); if (!list || !list.length || host) return; show();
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
    const take = async i => { $(".list").hidden = true; say(await ask({ type: "grab", i, page: location.href }) ? "Sent to PDM" : "PDM didn't answer"); };
    $(".x").onclick = e => { if (e.isTrusted) { closed = true; host.remove(); clearInterval(timer); } };
    $(".go").onclick = async e => {
      if (!e.isTrusted) return; const list = await ask({ type: "videos", page: location.href }) || []; if (list.length === 1) return take(list[0].i); const l = $(".list"); if (!l.hidden) { l.hidden = true; return; } l.replaceChildren();
      for (const v of list) { const b = document.createElement("button"), s = document.createElement("small"); b.textContent = v.label; s.textContent = v.name; b.append(s); b.onclick = e => { if (e.isTrusted) take(v.i); }; l.append(b); } l.hidden = !list.length;
    };
    const place = () => {
      if (!video.isConnected) video = biggest() || video; const r = video.getBoundingClientRect(), ok = video.isConnected && (!tube || playing()) && r.width >= 200 && r.height >= 110 && r.bottom > 40 && r.top < innerHeight && !document.fullscreenElement;
      host.style.display = ok ? "block" : "none"; if (ok) { host.style.top = Math.max(4, r.top + 10) + "px"; host.style.right = Math.max(4, document.documentElement.clientWidth - r.right + 10) + "px"; }
    };
    (document.body || document.documentElement).append(host); place(); const timer = setInterval(place, 400); addEventListener("scroll", place, { passive: true, capture: true });
  }
})();
