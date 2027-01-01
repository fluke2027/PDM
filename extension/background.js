// Offers browser downloads, videos and links to PDM. If PDM can't take a download, the browser carries on as if nothing happened.
const HOST = "app.pdm.host", BUILD = "1.7.0";   // the version of this script; the manifest can be newer than the script a browser has stored
const FIREFOX = !chrome.downloads.onDeterminingFilename;   // it can't hold a download back, and gets this extension from Mozilla, not from PDM's files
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
    const { tried } = await chrome.storage.local.get("tried"), now = r.build; if (!FIREFOX && now && now !== BUILD && tried !== now) { fresh = now; renew(); }
    return r;
  } catch { return null; }
}
async function savedRules() { const { rules: r = { types: "", minMB: 5, skip: "", key: "Alt", video: true } } = await chrome.storage.local.get("rules"); return r; }

// ---- sending ----
async function cookiesFor(urls, storeId) {
  const seen = new Map();
  for (const url of urls) for (const c of await chrome.cookies.getAll(storeId ? { url, storeId } : { url })) seen.set([c.domain, c.path, c.name].join("\n"), { domain: c.domain, path: c.path, secure: c.secure, hostOnly: c.hostOnly, name: c.name, value: c.value });
  return [...seen.values()];
}
async function send(type, m, cookieUrls, store) {
  try { const r = await native({ type, userAgent: navigator.userAgent, cookies: await cookiesFor(new Set(cookieUrls.filter(isWeb)), store), ...m }); mark(r && r.ok); return !!(r && r.ok); }
  catch { mark(false); return false; }
}

// ---- things to remember ----
// Browsers end this script when it has nothing to do, so what a later event needs is kept in the browser's session storage. Changes go one after another.
function memory(name) {
  const m = new Map(), k = "m-" + name; let last = chrome.storage.session.get(k).then(x => { for (const [a, b] of x[k] || []) m.set(a, b); }).catch(() => {});
  return { change: f => { last = last.then(() => { if (f(m) === false) return; while (m.size > 100) m.delete(m.keys().next().value); return chrome.storage.session.set({ [k]: [...m] }); }).catch(e => console.warn(e)); return last; }, read: async () => { await last; return m; } };
}

// ---- downloads ----
// A download that answers a submitted form can't be fetched again with a plain request, so those stay in the browser.
const posts = memory("posts"), skips = memory("skip"), born = Date.now(), asked = new Set(), answered = new Set(), bare = u => (u || "").split("#")[0];
chrome.webRequest.onBeforeRequest.addListener(d => {
  if (d.type === "main_frame" && d.tabId >= 0) chrome.storage.session.remove("v" + d.tabId);
  const u = bare(d.url); if (waking()) asked.add(u);
  posts.change(m => { if (d.method === "GET") return m.delete(u); m.delete(u); m.set(u, Date.now()); });
}, { urls: ["http://*/*", "https://*/*"], types: ["main_frame", "sub_frame", "other"] });

const isPost = async u => Date.now() - ((await posts.read()).get(bare(u)) || 0) < 300000;
// When a download wakes this script, Firefox may tell of the download before the request it came from, and then a form's answer would look
// like any other file. So a script that has just started waits for that request. An older one hears of them in the right order.
const waking = () => Date.now() - born < 3000;
async function settle(url) { const u = bare(url); while (waking() && !(asked.has(u) && answered.has(u))) await new Promise(r => setTimeout(r, 20)); }
async function wants(item, name) {
  const url = item.finalUrl || item.url;
  if (item.incognito || item.byExtensionId || !isWeb(url) || await isPost(url) || Date.now() < ((await skips.read()).get("until") || 0)) return false;
  const { on = true, skip = [] } = await chrome.storage.local.get(["on", "skip"]); if (!on) return false;
  const r = await rules(); if (!r) { mark(false); return false; }
  const sites = [...skip, ...words(r.skip)]; if (under(siteOf(item.referrer), sites) || under(siteOf(url), sites)) return false;
  const ext = name.includes(".") ? name.split(".").pop().toLowerCase() : "";
  return words(r.types).includes(ext) || Math.max(item.totalBytes, item.fileSize) >= Math.max(r.minMB, 0) * 1048576 && r.minMB > 0;
}
// The first address survives expiring redirects better, unless it was a form.
async function hand(item, name) { const last = item.finalUrl || item.url, url = isWeb(item.url) && !await isPost(item.url) ? item.url : last, size = Math.max(item.totalBytes, item.fileSize); return send("download", { url, referrer: item.referrer || "", filename: name, size: size > 0 ? size : -1 }, [url, last], item.cookieStoreId); }
if (FIREFOX) {
  // Firefox goes on with the download while PDM is asked, so nothing is lost if PDM isn't there. Once PDM has it, Firefox's own is dropped.
  const sizes = memory("sizes"); chrome.webRequest.onHeadersReceived.addListener(d => { if (waking()) answered.add(bare(d.url)); const n = +header(d, "content-length"); if (n > 0) sizes.change(m => { m.set(d.url, n); }); }, { urls: ["http://*/*", "https://*/*"], types: ["main_frame", "sub_frame", "other"] }, ["responseHeaders"]);
  // It only tells the last address of a download, so the first one is remembered here.
  const began = memory("began"); chrome.webRequest.onBeforeRedirect.addListener(d => { if (!isWeb(d.redirectUrl)) return; began.change(m => { m.set(d.redirectUrl, m.get(d.url) || d.url); }); }, { urls: ["http://*/*", "https://*/*"], types: ["main_frame", "sub_frame", "other"] });
  const drop = async id => { await chrome.downloads.cancel(id).catch(() => {}); const [d] = await chrome.downloads.search({ id }); if (d && d.state === "complete") await chrome.downloads.removeFile(id).catch(() => {}); await chrome.downloads.erase({ id }).catch(() => {}); };
  chrome.downloads.onCreated.addListener(item => { during(async () => { const name = item.filename.split(/[\\/]/).pop(); await settle(item.url); item.totalBytes = Math.max(item.totalBytes, (await sizes.read()).get(item.url) || -1); item.finalUrl = item.url; item.url = (await began.read()).get(item.url) || item.url; if (await wants(item, name) && await hand(item, name)) await drop(item.id); }).catch(e => console.warn(e)); });
} else chrome.downloads.onDeterminingFilename.addListener((item, suggest) => {
  during(async () => {
    try {
      const name = item.filename.split(/[\\/]/).pop();
      if (await wants(item, name)) {
        if (await hand(item, name)) { await chrome.downloads.cancel(item.id); await chrome.downloads.erase({ id: item.id }); }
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
let chain = Promise.resolve(), count = 0;   // one change at a time, so two videos found together aren't lost
chrome.webRequest.onHeadersReceived.addListener(d => {
  if (d.tabId < 0 || d.statusCode >= 400 || under(siteOf(d.url), ["youtube.com", "googlevideo.com"])) return; const kind = kindOf(d); if (!kind) return;
  chain = chain.then(async () => {
    const k = "v" + d.tabId, all = (await chrome.storage.session.get(k))[k] || [], key = d.url.split("#")[0], now = Date.now(), had = all.find(v => v.url === key);
    if (had) had.at = now;
    else {
      const size = +(header(d, "content-range").split("/")[1] || header(d, "content-length")) || 0; if (all.length >= 80) all.shift();
      all.push({ id: now + "-" + count++, url: key, kind, at: now, size: kind === "file" ? size : 0, type: header(d, "content-type").split(";")[0], page: d.documentUrl || d.initiator || "" });
    }
    await chrome.storage.session.set({ [k]: all }); if (!had) chrome.tabs.sendMessage(d.tabId, { type: "videos", n: all.length }).catch(() => {});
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
// ---- which playlist belongs to which video ----
// A page can load many videos at once, and doesn't say which playlist is behind the one on screen. So PDM reads the playlists: that tells
// apart a video's qualities from other videos, and gives each one's length, which has to be that of the video the button is on.
const plain = u => u.split(/[?#]/)[0], read = new Map();
function text(url) {
  if (!read.has(url)) { if (read.size > 300) read.clear(); read.set(url, fetch(url, { credentials: "include", signal: AbortSignal.timeout(4000) }).then(r => r.ok ? r.text() : "").then(t => t.slice(0, 4 << 20)).catch(() => "")); read.get(url).then(t => { if (!t) read.delete(url); }); }
  return read.get(url);
}
const total = t => t.includes("#EXT-X-ENDLIST") ? [...t.matchAll(/^#EXTINF:([\d.]+)/gm)].reduce((n, m) => n + +m[1], 0) : 0;
const clock = m => m ? (+m[1] || 0) * 86400 + (+m[2] || 0) * 3600 + (+m[3] || 0) * 60 + (+m[4] || 0) : 0;
async function about(v) {
  const t = v.kind === "file" ? "" : await text(v.url); if (!t) return { kids: [], secs: 0, known: v.kind === "file" };
  if (v.kind === "dash") return { kids: [], secs: clock(/mediaPresentationDuration="P(?:([\d.]+)D)?T?(?:([\d.]+)H)?(?:([\d.]+)M)?(?:([\d.]+)S)?"/.exec(t)), known: true };
  const kids = []; let next = false, first = ""; const add = u => { try { const x = new URL(u, v.url).href; kids.push(x); return x; } catch { return ""; } };
  for (const l of t.split("\n").map(l => l.trim())) { if (l.startsWith("#EXT-X-STREAM-INF")) next = true; else if (l.startsWith("#EXT-X-MEDIA:")) { const m = /URI="([^"]+)"/.exec(l); if (m) add(m[1]); } else if (next && l && !l.startsWith("#")) { const u = add(l); first = first || u; next = false; } }
  return { kids, secs: total(first ? await text(first) : t), known: true };
}
const long = n => { const s = Math.round(n), p = x => String(x).padStart(2, "0"); return s >= 3600 ? `${Math.floor(s / 3600)}:${p(Math.floor(s / 60) % 60)}:${p(s % 60)}` : `${Math.floor(s / 60)}:${p(s % 60)}`; };
const saved = async tab => { await chain; return (await chrome.storage.session.get("v" + tab))["v" + tab] || []; };
/** The videos of a tab, newest first. `on` describes the video the button is on; a first entry that is `sure` is that one. */
async function videosIn(tab, page, on) {
  if (youtubeId(page)) return [{ i: "youtube", sure: true, label: "YouTube video, choose quality", name: tubeTitle(page.includes("/embed/") ? "" : (await chrome.tabs.get(tab)).title) }];
  const all = (await saved(tab)).slice(-40).reverse(), src = on && isWeb(on.src) ? on.src.split("#")[0] : "";
  const name = u => { try { return decodeURIComponent(plain(u).split("/").pop() || ""); } catch { return ""; } };
  if (src) { const v = all.find(v => v.url === src); return [{ i: v ? v.id : "src " + src, sure: true, label: "Video", name: name(src) }]; }
  const info = await Promise.all(all.map(about)), kids = new Set(info.flatMap(x => x.kids).map(plain)), first = v => all.some((o, k) => o !== v && o.kind === "hls" && info[k].known && siteOf(o.url) === siteOf(v.url) && v.at >= o.at && v.at - o.at < 5000);
  let list = all.map((v, k) => ({ v, x: info[k] })).filter(({ v, x }) => !kids.has(plain(v.url)) && (x.known || !first(v)));
  const seen = new Set(); list = list.filter(({ v }) => !seen.has(plain(v.url)) && seen.add(plain(v.url)));
  let sure = false; const len = on && on.secs > 0 ? on.secs : 0, off = x => x.secs ? Math.abs(x.secs - len) : Infinity;
  if (len && list.some(({ x }) => x.secs)) {
    const best = Math.min(...list.map(({ x }) => off(x)));
    if (best <= Math.max(1, len * 0.005)) { const same = list.filter(({ x }) => off(x) <= best + 0.1); sure = same.length === 1; list = [...same, ...list.filter(l => !same.includes(l))]; if (!sure) list = same; }
  } else if (list.length === 1) sure = !on || !(on.since > list[0].v.at + 10000);   // a video that came long after the only playlist is another one
  return list.slice(0, 12).map(({ v, x }, k) => ({ i: v.id, sure: sure && k === 0, label: v.kind === "file" ? `Video ${(v.type.split("/")[1] || "").toUpperCase()}, ${(v.size / 1048576).toFixed(1)} MB` : `Video${x.secs ? " " + long(x.secs) : ""}, choose quality`, name: name(v.url) }));
}
async function grab(tab, i, page) {
  if (i === "youtube") return grabTube(tab, page);
  if (tab.incognito) return false; const own = String(i).startsWith("src ") && isWeb(i.slice(4)) ? { url: i.slice(4), kind: "file", type: "", size: 0, page: isWeb(page) ? page : "" } : null, v = own || (await saved(tab.id)).find(v => v.id === i); if (!v) return false;
  const title = (tab.title || "video").slice(0, 120), ext = v.type.includes("webm") || /\.webm$/i.test(plain(v.url)) ? ".webm" : v.type.includes("matroska") ? ".mkv" : ".mp4";
  return send("video", { url: v.url, kind: v.kind, filename: title + (v.kind === "file" ? ext : ""), size: v.size || -1, referrer: isWeb(v.page) ? v.page : tab.url }, [v.url, tab.url], tab.cookieStoreId);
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
  const hosts = [...new Map(links.map(l => [siteOf(l.url), l.url])).values()].slice(0, 20); return send("links", { links, referrer: tab.url }, [tab.url, ...hosts], tab.cookieStoreId);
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
  const url = info.linkUrl || info.srcUrl; if ((isWeb(url) || isMagnet(url)) && !(tab && tab.incognito)) await send("download", { url, referrer: info.frameUrl || info.pageUrl, filename: "", size: -1 }, [url], tab && tab.cookieStoreId); else mark(false);
}));
async function allowed(tab) { const r = await savedRules(), { skip = [], on = true } = await chrome.storage.local.get(["skip", "on"]); return on && r.video !== false && !!tab && !tab.incognito && !under(siteOf(tab.url), [...skip, ...words(r.skip)]); }
chrome.runtime.onMessage.addListener((m, from, reply) => {
  const work = {
    skip: () => skips.change(m => { m.set("until", Date.now() + 4000); }),
    any: async () => await allowed(from.tab) && (!!youtubeId(m.page) || (await saved(from.tab.id)).length > 0),
    videos: async () => await allowed(from.tab) ? videosIn(from.tab.id, m.page, m.on) : [],
    grab: async () => grab(from.tab, m.i, m.page),
    popup: async () => ({ videos: await videosIn(m.tab, ((await chrome.tabs.get(m.tab).catch(() => null)) || {}).url), rules: await rules() }),
    popupGrab: async () => { const t = await chrome.tabs.get(m.tab); return grab(t, m.i, t.url); },
    popupLinks: async () => allLinks(await chrome.tabs.get(m.tab), false),
  }[m.type]; if (!work) return;
  // Only PDM's own popup may ask about other tabs, never a web page's frame.
  if (m.type.startsWith("popup") && !(from.url || "").startsWith(chrome.runtime.getURL(""))) return; during(work).then(reply, () => reply(null)); return true;
});
