const $ = id => document.getElementById(id);
(async () => {
  const { on = true, skip = [] } = await chrome.storage.local.get(["on", "skip"]);
  $("on").checked = on; $("on").onchange = () => chrome.storage.local.set({ on: $("on").checked });
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  let site = ""; try { const u = new URL(tab.url); if (/^https?:$/.test(u.protocol)) site = u.hostname; } catch { /* not a website */ }
  if (site) {
    $("row").hidden = false; $("site").textContent = site; $("skip").checked = skip.includes(site);
    $("skip").onchange = () => chrome.storage.local.set({ skip: $("skip").checked ? [...new Set([...skip, site])] : skip.filter(s => s !== site) });
    $("more").hidden = false; $("links").onclick = async () => { await chrome.runtime.sendMessage({ type: "popupLinks", tab: tab.id }); close(); };
  }
  const r = await chrome.runtime.sendMessage({ type: "popup", tab: tab ? tab.id : -1 }) || {};
  if (r.rules) { $("state").textContent = "Connected"; $("state").className = "ok"; chrome.action.setBadgeText({ text: "" }); }
  else { $("state").textContent = "Not connected. In PDM, open Options, then Browser, and choose Connect."; $("state").className = "bad"; }
  for (const v of r.videos || []) { const b = document.createElement("button"), s = document.createElement("small"); b.textContent = v.label; s.textContent = v.name; b.append(s); b.onclick = async () => { await chrome.runtime.sendMessage({ type: "popupGrab", tab: tab.id, i: v.i }); close(); }; $("videos").append(b); $("videos").hidden = false; }
})();
