// Offers browser downloads, videos and links to PDM. If PDM can't take a download, the browser carries on as if nothing happened.
const HOST = "app.pdm.host";
const isMagnet = u => /^magnet:\?/i.test(u || "");
const isWeb = u => /^https?:\/\//i.test(u || "");
const siteOf = u => { try { return new URL(u).hostname; } catch { return ""; } };
const words = s => (s || "").toLowerCase().split(/\s+/).filter(Boolean);
const under = (host, sites) => sites.some(s => host === s || host.endsWith("." + s));
const native = m => chrome.runtime.sendNativeMessage(HOST, m);
function mark(ok) { chrome.action.setBadgeText({ text: ok ? "" : "!" }); if (!ok) chrome.action.setBadgeBackgroundColor({ color: "#c0362c" }); }

// ---- staying up to date ----
// PDM updates this extension's files. Loading them restarts the extension, so that waits until nothing is being handed to PDM;
// otherwise the browser would keep the download that happened to be on its way. Once per version, so it can't loop.
let busy = 0, fresh = "";
async function during(f) { busy++; try { return await f(); } finally { busy--; renew(); } }
function renew() { if (fresh && !busy) setTimeout(async () => { if (busy || !fresh) return; const v = fresh; fresh = ""; await chrome.storage.local.set({ tried: v }); if (busy) fresh = v; else chrome.runtime.reload(); }, 1500); }

// ---- rules from PDM's Options ----
async function rules() {
  try {
    const r = await native({ type: "rules" }); if (!r || !r.ok) throw 0;
    await chrome.storage.local.set({ rules: { types: r.types, minMB: r.minMB, skip: r.skip, key: r.key, video: r.video } });
    const { tried } = await chrome.storage.local.get("tried"), now = r.current; if (now && now !== chrome.runtime.getManifest().version && tried !== now) { fresh = now; renew(); }
    return r;
  } catch { return null; }
}
async function savedRules() { const { rules: r = { types: "", minMB: 5, skip: "", key: "Alt", video: true } } = await chrome.storage.local.get("rules"); return r; }

// ---- sending ----
async function cookiesFor(urls) {
  const seen = new Map();
  for (const url of urls) for (const c of await chrome.cookies.getAll({ url })) seen.set([c.domain, c.path, c.name].join("\n"), { domain: c.domain, path: c.path, secure: c.secure, hostOnly: c.hostOnly, name: c.name, value: c.value });
  return [...seen.values()];
}
async function send(type, m, cookieUrls) {
  try { const r = await native({ type, userAgent: navigator.userAgent, cookies: await cookiesFor(new Set(cookieUrls.filter(isWeb))), ...m }); mark(r && r.ok); return !!(r && r.ok); }
  catch { mark(false); return false; }
}

// ---- downloads ----
// A download that answers a submitted form can't be fetched again with a plain request, so those stay in the browser.
const posts = new Map();
chrome.webRequest.onBeforeRequest.addListener(d => {
  if (d.type === "main_frame" && d.tabId >= 0) chrome.storage.session.remove("v" + d.tabId);
  if (d.method === "GET") posts.delete(d.url); else posts.set(d.url, Date.now());
  for (const [u, t] of posts) if (Date.now() - t > 300000) posts.delete(u);
}, { urls: ["http://*/*", "https://*/*"], types: ["main_frame", "sub_frame", "other"] });

let skipUntil = 0;
async function wants(item, name) {
  const url = item.finalUrl || item.url;
  if (item.incognito || item.byExtensionId || !isWeb(url) || posts.has(url) || Date.now() < skipUntil) return false;
  const { on = true, skip = [] } = await chrome.storage.local.get(["on", "skip"]); if (!on) return false;
  const r = await rules(); if (!r) { mark(false); return false; }
  const sites = [...skip, ...words(r.skip)]; if (under(siteOf(item.referrer), sites) || under(siteOf(url), sites)) return false;
  const ext = name.includes(".") ? name.split(".").pop().toLowerCase() : "";
  return words(r.types).includes(ext) || Math.max(item.totalBytes, item.fileSize) >= Math.max(r.minMB, 0) * 1048576 && r.minMB > 0;
}
chrome.downloads.onDeterminingFilename.addListener((item, suggest) => {
  during(async () => {
    try {
      const name = item.filename.split(/[\\/]/).pop();
      if (await wants(item, name)) {
        // The first address survives expiring redirects better, unless it was a form.
        const last = item.finalUrl || item.url, url = isWeb(item.url) && !posts.has(item.url) ? item.url : last, size = Math.max(item.totalBytes, item.fileSize);
        if (await send("download", { url, referrer: item.referrer || "", filename: name, size: size > 0 ? size : -1 }, [url, last])) { await chrome.downloads.cancel(item.id); await chrome.downloads.erase({ id: item.id }); }
      }
    } catch (e) { console.warn(e); }
    try { suggest(); } catch { /* already cancelled */ }
  });
  return true;
});

// ---- videos ----
const header = (d, n) => ((d.responseHeaders || []).find(h => h.name.toLowerCase() === n) || {}).value || "";
function kindOf(d) {
  const t = header(d, "content-type").toLowerCase(), path = (() => { try { return new URL(d.url).pathname.toLowerCase(); } catch { return ""; } })();
  if (t.includes("mpegurl") || path.endsWith(".m3u8")) return "hls"; if (t.includes("dash+xml") || path.endsWith(".mpd")) return "dash";
  const size = +(header(d, "content-range").split("/")[1] || header(d, "content-length")) || 0; return /^video\/(mp4|webm|x-matroska|quicktime)/.test(t) && size > 1048576 ? "file" : "";
}
let chain = Promise.resolve();   // one change at a time, so two videos found together aren't lost
chrome.webRequest.onHeadersReceived.addListener(d => {
  if (d.tabId < 0 || d.statusCode >= 400 || under(siteOf(d.url), ["youtube.com", "googlevideo.com"])) return; const kind = kindOf(d); if (!kind) return;
  chain = chain.then(async () => {
    const k = "v" + d.tabId, all = (await chrome.storage.session.get(k))[k] || [], key = d.url.split("#")[0]; if (all.some(v => v.url === key) || all.length >= 12) return;
    // The playlists for each quality follow the main one straight away; only the main one is worth showing.
    const now = Date.now(); if (kind === "hls" && all.some(v => v.kind === "hls" && v.frame === d.frameId && siteOf(v.url) === siteOf(d.url) && now - v.at < 5000)) return;
    const size = +(header(d, "content-range").split("/")[1] || header(d, "content-length")) || 0;
    all.push({ url: key, kind, at: now, frame: d.frameId, size: kind === "file" ? size : 0, type: header(d, "content-type").split(";")[0], page: d.documentUrl || d.initiator || "" }); await chrome.storage.session.set({ [k]: all });
    chrome.tabs.sendMessage(d.tabId, { type: "videos", n: all.length }).catch(() => {});
  }).catch(e => console.warn(e));
}, { urls: ["http://*/*", "https://*/*"], types: ["xmlhttprequest", "media", "other", "object"] }, ["responseHeaders"]);
chrome.tabs.onRemoved.addListener(id => chrome.storage.session.remove("v" + id));
// YouTube hands out its videos in a way of its own, so PDM only gets the page's address and finds the rest out itself. No cookies are sent.
function youtubeId(u) {
  let x; try { x = new URL(u); } catch { return ""; } const [a, b] = x.pathname.split("/").filter(Boolean);
  const id = under(x.hostname, ["youtu.be"]) ? a : !under(x.hostname, ["youtube.com", "youtube-nocookie.com"]) ? "" : a === "watch" ? x.searchParams.get("v") : ["shorts", "embed", "live", "v"].includes(a) ? b : "";
  return /^[\w-]{11}$/.test(id || "") && !["videoseries", "live_stream"].includes(id) ? id : "";
}
const tubeTitle = t => (t || "").replace(/^\(\d+\+?\) /, "").replace(/ - YouTube$/, "").trim();
async function grabTube(tab, page) {
  const id = youtubeId(page); if (!id || tab.incognito) return false;
  return send("video", { url: "https://www.youtube.com/watch?v=" + id, kind: "youtube", filename: "", size: -1, referrer: "" }, []);
}
async function videosIn(tab, page) {
  if (youtubeId(page)) return [{ i: "youtube", label: "YouTube video, choose quality", name: tubeTitle(page.includes("/embed/") ? "" : (await chrome.tabs.get(tab)).title) }];
  const all = (await chrome.storage.session.get("v" + tab))["v" + tab] || [];
  return all.map((v, i) => ({ i, label: v.kind === "file" ? `Video ${(v.type.split("/")[1] || "").toUpperCase()}, ${(v.size / 1048576).toFixed(1)} MB` : "Video, choose quality", name: decodeURIComponent((v.url.split("?")[0].split("/").pop() || "").replace(/%(?![0-9a-f]{2})/gi, "%25")) }));
}
async function grab(tab, i, page) {
  if (i === "youtube") return grabTube(tab, page);
  const v = ((await chrome.storage.session.get("v" + tab.id))["v" + tab.id] || [])[i]; if (!v || tab.incognito) return false;
  const title = (tab.title || "video").slice(0, 120), ext = v.type.includes("webm") ? ".webm" : v.type.includes("matroska") ? ".mkv" : ".mp4";
  return send("video", { url: v.url, kind: v.kind, filename: title + (v.kind === "file" ? ext : ""), size: v.size || -1, referrer: isWeb(v.page) ? v.page : tab.url }, [v.url, tab.url]);
}

// ---- all links on a page ----
function collect(selected) {   // runs inside the page
  const s = getSelection(), out = new Map(), add = (u, t) => { if (/^(https?|ftp):/i.test(u || "") && !out.has(u) && out.size < 5000) out.set(u, (t || "").replace(/\s+/g, " ").trim().slice(0, 200)); };
  const inside = e => !selected || s.containsNode(e, true);
  for (const e of document.querySelectorAll("a[href],area[href]")) if (inside(e)) add(e.href, e.innerText || e.title || (e.querySelector("img") || {}).alt);
  for (const e of document.querySelectorAll("img,video,audio,source,embed")) if (inside(e)) add(e.currentSrc || e.src, e.alt || e.title);
  return [...out].map(([url, text]) => ({ url, text }));
}
async function allLinks(tab, selected) {
  if (!tab || tab.incognito || !isWeb(tab.url)) return mark(false), false; const got = await chrome.scripting.executeScript({ target: { tabId: tab.id, allFrames: !selected }, func: collect, args: [!!selected] });
  const links = [...new Map(got.flatMap(r => r.result || []).map(l => [l.url, l])).values()].slice(0, 8000); if (!links.length) return mark(false), false;
  const hosts = [...new Map(links.map(l => [siteOf(l.url), l.url])).values()].slice(0, 20); return send("links", { links, referrer: tab.url }, [tab.url, ...hosts]);
}

// ---- menus and messages ----
chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.removeAll(() => {
    chrome.contextMenus.create({ id: "get", title: "Download with PDM", contexts: ["link", "image", "video", "audio"] });
    chrome.contextMenus.create({ id: "all", title: "Download all links with PDM", contexts: ["page", "link", "image"] });
    chrome.contextMenus.create({ id: "sel", title: "Download selected links with PDM", contexts: ["selection"] });
  });
  rules();
});
chrome.runtime.onStartup.addListener(rules);
chrome.contextMenus.onClicked.addListener((info, tab) => during(async () => {
  if (info.menuItemId !== "get") return allLinks(tab, info.menuItemId === "sel");
  const url = info.linkUrl || info.srcUrl; if ((isWeb(url) || isMagnet(url)) && !(tab && tab.incognito)) await send("download", { url, referrer: info.frameUrl || info.pageUrl, filename: "", size: -1 }, [url]); else mark(false);
}));
chrome.runtime.onMessage.addListener((m, from, reply) => {
  const work = {
    skip: async () => { skipUntil = Date.now() + 4000; },
    videos: async () => { const r = await savedRules(), tab = from.tab, { skip = [], on = true } = await chrome.storage.local.get(["skip", "on"]); return on && r.video !== false && tab && !tab.incognito && !under(siteOf(tab.url), [...skip, ...words(r.skip)]) ? videosIn(tab.id, m.page) : []; },
    grab: async () => grab(from.tab, m.i, m.page),
    popup: async () => ({ videos: await videosIn(m.tab, ((await chrome.tabs.get(m.tab).catch(() => null)) || {}).url), rules: await rules() }),
    popupGrab: async () => { const t = await chrome.tabs.get(m.tab); return grab(t, m.i, t.url); },
    popupLinks: async () => allLinks(await chrome.tabs.get(m.tab), false),
  }[m.type]; if (!work) return;
  // Only PDM's own popup may ask about other tabs, never a web page's frame.
  if (m.type.startsWith("popup") && !(from.url || "").startsWith(chrome.runtime.getURL(""))) return; during(work).then(reply, () => reply(null)); return true;
});
