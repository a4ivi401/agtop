'use strict';
// Agent logos: outlines only, the colour comes from the agent settings.
const LOGOS = {
  claude: { even: true, d: "M4.709 15.955l4.72-2.647.08-.23-.08-.128H9.2l-.79-.048-2.698-.073-2.339-.097-2.266-.122-.571-.121L0 11.784l.055-.352.48-.321.686.06 1.52.103 2.278.158 1.652.097 2.449.255h.389l.055-.157-.134-.098-.103-.097-2.358-1.596-2.552-1.688-1.336-.972-.724-.491-.364-.462-.158-1.008.656-.722.881.06.225.061.893.686 1.908 1.476 2.491 1.833.365.304.145-.103.019-.073-.164-.274-1.355-2.446-1.446-2.49-.644-1.032-.17-.619a2.97 2.97 0 01-.104-.729L6.283.134 6.696 0l.996.134.42.364.62 1.414 1.002 2.229 1.555 3.03.456.898.243.832.091.255h.158V9.01l.128-1.706.237-2.095.23-2.695.08-.76.376-.91.747-.492.584.28.48.685-.067.444-.286 1.851-.559 2.903-.364 1.942h.212l.243-.242.985-1.306 1.652-2.064.73-.82.85-.904.547-.431h1.033l.76 1.129-.34 1.166-1.064 1.347-.881 1.142-1.264 1.7-.79 1.36.073.11.188-.02 2.856-.606 1.543-.28 1.841-.315.833.388.091.395-.328.807-1.969.486-2.309.462-3.439.813-.042.03.049.061 1.549.146.662.036h1.622l3.02.225.79.522.474.638-.079.485-1.215.62-1.64-.389-3.829-.91-1.312-.329h-.182v.11l1.093 1.068 2.006 1.81 2.509 2.33.127.578-.322.455-.34-.049-2.205-1.657-.851-.747-1.926-1.62h-.128v.17l.444.649 2.345 3.521.122 1.08-.17.353-.608.213-.668-.122-1.374-1.925-1.415-2.167-1.143-1.943-.14.08-.674 7.254-.316.37-.729.28-.607-.461-.322-.747.322-1.476.389-1.924.315-1.53.286-1.9.17-.632-.012-.042-.14.018-1.434 1.967-2.18 2.945-1.726 1.845-.414.164-.717-.37.067-.662.401-.589 2.388-3.036 1.44-1.882.93-1.086-.006-.158h-.055L4.132 18.56l-1.13.146-.487-.456.061-.746.231-.243 1.908-1.312-.006.006z" },
  agy: { even: true, d: "M21.751 22.607c1.34 1.005 3.35.335 1.508-1.508C17.73 15.74 18.904 1 12.037 1 5.17 1 6.342 15.74.815 21.1c-2.01 2.009.167 2.511 1.507 1.506 5.192-3.517 4.857-9.714 9.715-9.714 4.857 0 4.522 6.197 9.714 9.715z" },
  codex: { even: true, d: "M8.086.457a6.105 6.105 0 013.046-.415c1.333.153 2.521.72 3.564 1.7a.117.117 0 00.107.029c1.408-.346 2.762-.224 4.061.366l.063.03.154.076c1.357.703 2.33 1.77 2.918 3.198.278.679.418 1.388.421 2.126a5.655 5.655 0 01-.18 1.631.167.167 0 00.04.155 5.982 5.982 0 011.578 2.891c.385 1.901-.01 3.615-1.183 5.14l-.182.22a6.063 6.063 0 01-2.934 1.851.162.162 0 00-.108.102c-.255.736-.511 1.364-.987 1.992-1.199 1.582-2.962 2.462-4.948 2.451-1.583-.008-2.986-.587-4.21-1.736a.145.145 0 00-.14-.032c-.518.167-1.04.191-1.604.185a5.924 5.924 0 01-2.595-.622 6.058 6.058 0 01-2.146-1.781c-.203-.269-.404-.522-.551-.821a7.74 7.74 0 01-.495-1.283 6.11 6.11 0 01-.017-3.064.166.166 0 00.008-.074.115.115 0 00-.037-.064 5.958 5.958 0 01-1.38-2.202 5.196 5.196 0 01-.333-1.589 6.915 6.915 0 01.188-2.132c.45-1.484 1.309-2.648 2.577-3.493.282-.188.55-.334.802-.438.286-.12.573-.22.861-.304a.129.129 0 00.087-.087A6.016 6.016 0 015.635 2.31C6.315 1.464 7.132.846 8.086.457zm-.804 7.85a.848.848 0 00-1.473.842l1.694 2.965-1.688 2.848a.849.849 0 001.46.864l1.94-3.272a.849.849 0 00.007-.854l-1.94-3.393zm5.446 6.24a.849.849 0 000 1.695h4.848a.849.849 0 000-1.696h-4.848z" },
  opencode: { even: true, d: "M16 6H8v12h8V6zm4 16H4V2h16v20z" },
  gemini: { even: true, d: "M20.616 10.835a14.147 14.147 0 01-4.45-3.001 14.111 14.111 0 01-3.678-6.452.503.503 0 00-.975 0 14.134 14.134 0 01-3.679 6.452 14.155 14.155 0 01-4.45 3.001c-.65.28-1.318.505-2.002.678a.502.502 0 000 .975c.684.172 1.35.397 2.002.677a14.147 14.147 0 014.45 3.001 14.112 14.112 0 013.679 6.453.502.502 0 00.975 0c.172-.685.397-1.351.677-2.003a14.145 14.145 0 013.001-4.45 14.113 14.113 0 016.453-3.678.503.503 0 000-.975 13.245 13.245 0 01-2.003-.678z" },
  qwen: { even: true, d: "M19.713 2.825h-5.907c0-.251-.066-.503-.196-.728L12.819.728A1.46 1.46 0 0 0 11.559 0h-1.58c-.52 0-1 .275-1.26.728l-2.42 4.19a1.45 1.45 0 0 0 0 1.453l.791 1.37c.26.448.74.727 1.26.727h11.36c.52 0 1-.275 1.26-.728l.79-1.37a1.45 1.45 0 0 0 0-1.451l-.79-1.37a1.46 1.46 0 0 0-1.26-.728zM.195 9.905l2.951 5.115a1.46 1.46 0 0 0-.531.531l-.791 1.37a1.45 1.45 0 0 0 0 1.452l.79 1.37c.26.448.74.727 1.26.727h4.84c.52 0 1-.275 1.26-.728l.79-1.37a1.45 1.45 0 0 0 0-1.451L5.086 7.083a1.46 1.46 0 0 0-1.26-.728h-1.58c-.52 0-1 .276-1.26.728l-.79 1.37a1.45 1.45 0 0 0 0 1.452m15.888 13.367 2.951-5.115c.217.125.469.196.728.196h1.582c.52 0 1-.275 1.26-.728l.79-1.37a1.45 1.45 0 0 0 0-1.451l-2.42-4.191a1.46 1.46 0 0 0-1.259-.728h-1.582c-.52 0-1 .276-1.259.728l-5.678 9.838a1.45 1.45 0 0 0 0 1.452l.79 1.37c.26.448.74.727 1.26.727h1.582c.52 0 1-.275 1.26-.728z" },
  cursor: { even: true, d: "M22.106 5.68L12.5.135a.998.998 0 00-.998 0L1.893 5.68a.84.84 0 00-.419.726v11.186c0 .3.16.577.42.727l9.607 5.547a.999.999 0 00.998 0l9.608-5.547a.84.84 0 00.42-.727V6.407a.84.84 0 00-.42-.726zm-.603 1.176L12.228 22.92c-.063.108-.228.064-.228-.061V12.34a.59.59 0 00-.295-.51l-9.11-5.26c-.107-.062-.063-.228.062-.228h18.55c.264 0 .428.286.296.514z" },
};

const $ = (s) => document.querySelector(s);
const main = $('#main');

// ---------- language ----------

// The English text is the key; the program sends translations for the current language.
let lang = { lang: 'en', langs: [], text: {} };

const fill = (s, args) => s.replace(/\{(\w+)\}/g, (all, k) => (k in args ? args[k] : all));
const t = (key, args = {}) => fill(lang.text[key] || key, args);

/** `plural('{n} file|{n} files', n)`: forms go in the order one, few, many. */
function plural(key, n) {
  const found = lang.text[key];
  const forms = (found || key).split('|');
  const rule = new Intl.PluralRules(found ? lang.lang : 'en').select(n);
  const i = { one: 0, few: 1, many: 2 }[rule] ?? forms.length - 1;
  return fill(forms[Math.min(i, forms.length - 1)], { n });
}

async function loadLang() {
  try { lang = await (await fetch('/i18n.json')).json(); } catch { return; }
  document.documentElement.lang = lang.lang;
  $('#link').dataset.t = $('#link').classList.contains('off') ? 'offline' : 'online';
  for (const n of document.querySelectorAll('[data-t]')) n.textContent = t(n.dataset.t);
  for (const n of document.querySelectorAll('[data-label]')) {
    n.setAttribute('aria-label', t(n.dataset.label));
    if (n.placeholder) n.placeholder = t(n.dataset.label);
  }
}

const status = (s) => ({ working: t('working'), waiting: t('needs an answer'), idle: t('idle'), exited: t('exited') })[s];

/** Creates an element. Strings are always inserted as text, never as markup. */
function el(tag, props = {}, ...kids) {
  const n = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (k === 'class') n.className = v;
    else if (k.startsWith('on')) n.addEventListener(k.slice(2), v);
    else if (k === 'style') Object.assign(n.style, v);
    else if (v !== false && v != null) n.setAttribute(k, v === true ? '' : v);
  }
  n.append(...kids.flat(Infinity).filter((k) => k != null && k !== false));
  return n;
}

function logo(id) {
  const a = state.agents.find((x) => x.id === id);
  const box = el('span', { class: 'logo', style: { color: a?.color || '#9aa5b1' }, 'aria-hidden': 'true' });
  const l = LOGOS[id];
  if (!l) { box.textContent = a?.icon || '●'; return box; }
  const ns = 'http://www.w3.org/2000/svg';
  const svg = document.createElementNS(ns, 'svg');
  svg.setAttribute('viewBox', '0 0 24 24');
  const p = document.createElementNS(ns, 'path');
  p.setAttribute('d', l.d);
  if (l.even) p.setAttribute('fill-rule', 'evenodd');
  svg.append(p); box.append(svg);
  return box;
}

const agentName = (id) => state.agents.find((a) => a.id === id)?.name || id;
const base = (p) => p.split('/').pop();

// ---------- connection ----------

// The key comes in the address part after #, it never goes to the server in a URL.
const token = location.hash.slice(1) || localStorage.getItem('agtop-token') || '';
if (token) localStorage.setItem('agtop-token', token);

let state = { sessions: [], projects: [], agents: [], limits: [] };
let ws, nextId = 1, retry = 500, denied = false;
const calls = new Map();

function connect() {
  if (denied || (ws && ws.readyState <= 1)) return;
  ws = new WebSocket(`${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/ws`);
  ws.binaryType = 'arraybuffer';
  ws.onopen = () => {
    ws.send(JSON.stringify({ token }));
    if (open) attach();
  };
  ws.onmessage = (e) => (typeof e.data === 'string' ? onText(JSON.parse(e.data)) : onFrame(e.data));
  ws.onclose = () => {
    for (const c of calls.values()) c.reject(new Error(t('connection lost, try again')));
    calls.clear();
    online(false);
    setTimeout(connect, retry);
    retry = Math.min(retry * 2, 8000);
  };
}
document.addEventListener('visibilitychange', () => { if (!document.hidden) { retry = 500; connect(); } });

function online(on) {
  $('#link').textContent = on ? t('online') : t('offline');
  $('#link').classList.toggle('off', !on);
}

function onText(m) {
  if (m.ev === 'denied') {
    denied = true;
    main.replaceChildren(el('p', { class: 'empty' }, t('The access key did not fit. Open agtop on the computer, press w and scan the code again.')));
    return;
  }
  if (m.ev === 'state') {
    retry = 500;
    online(true);
    const old = state;
    state = m.state;
    for (const s of state.sessions) {
      const was = old.sessions.find((x) => x.sid === s.sid);
      if (was && was.status !== 'waiting' && s.status === 'waiting' && open !== s.sid) {
        toast(t('{agent} needs an answer', { agent: agentName(s.agent) }));
        navigator.vibrate?.(120);
      }
    }
    const n = state.sessions.filter((s) => s.status === 'waiting').length;
    document.title = n ? `(${n}) agtop` : 'agtop';
    if (state.lang && state.lang !== lang.lang) loadLang().then(() => { limitsKey = ''; open ? termTitle() : back || render(); });
    if (open) termTitle();
    else if (view === 'agents' || view === 'limits' || !old.agents.length) render();
    return;
  }
  const c = calls.get(m.id);
  calls.delete(m.id);
  if ('err' in m) c ? c.reject(new Error(m.err)) : toast(m.err, true);
  else c?.resolve(m.ok);
}

const cast = (cmd, args = {}) => {
  if (ws?.readyState === 1) ws.send(JSON.stringify({ id: nextId++, cmd, ...args }));
};
function call(cmd, args = {}) {
  return new Promise((resolve, reject) => {
    if (ws?.readyState !== 1) return reject(new Error(t('no connection to the computer')));
    const id = nextId++;
    calls.set(id, { resolve, reject });
    ws.send(JSON.stringify({ id, cmd, ...args }));
  });
}
const attempt = async (f) => { try { return await f(); } catch (e) { toast(e.message, true); } };

let toastTimer;
function toast(text, bad = false) {
  const t = $('#toast');
  t.textContent = text;
  t.classList.toggle('bad', bad);
  t.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => (t.hidden = true), 5000);
}

// ---------- screens ----------

let view = 'agents', back = null, root = '', onlyChanged = true, turn = 0;

function go(v) {
  view = v; back = null; turn++;
  for (const b of document.querySelectorAll('nav button')) {
    b.dataset.view === v ? b.setAttribute('aria-current', 'page') : b.removeAttribute('aria-current');
  }
  $('#title').textContent = 'agtop';
  main.scrollTop = 0;
  render();
}
document.querySelectorAll('nav button').forEach((b) => b.addEventListener('click', () => go(b.dataset.view)));
$('#back').addEventListener('click', () => (open ? closeTerm() : back?.()));

function render() {
  $('#back').hidden = !back && !open;
  if (!back) ({ agents: showAgents, files: showFiles, git: showGit, limits: showLimits })[view]();
}

function showAgents() {
  const out = [];
  for (const p of state.projects) {
    const list = state.sessions.filter((s) => s.project === p.path);
    out.push(el('h2', {}, p.name));
    if (!list.length) out.push(el('p', { class: 'muted' }, t('No agents')));
    for (const s of list) {
      out.push(el('button', { class: `row ${s.agent} ${s.status}`, onclick: () => openTerm(s.sid) },
        logo(s.agent),
        el('span', { class: 'grow' },
          el('span', {}, agentName(s.agent), ' ', el('span', { class: `st-${s.status}` }, status(s.status))),
          el('small', {}, s.isolated ? s.branch : s.title || s.branch)),
        s.changed > 0 && el('small', {}, el('span', { class: 'plus' }, `+${s.added} `), el('span', { class: 'minus' }, `−${s.removed}`))));
    }
  }
  out.push(state.projects.length
    ? el('button', { class: 'main-btn', onclick: newAgent }, t('New agent'))
    : el('p', { class: 'empty' }, t('No projects yet. Add them on the computer with the p key.')));
  const pick = el('select', { onchange: () => attempt(() => call('set_lang', { code: pick.value })) },
    lang.langs.map(([code, name]) => el('option', { value: code }, name)));
  pick.value = lang.lang;
  out.push(el('label', {}, t('Interface language'), pick));
  main.replaceChildren(...out);
}

function roots() {
  const v = state.projects.map((p) => ({ path: p.path, name: p.name }));
  for (const s of state.sessions) {
    if (!v.some((r) => r.path === s.cwd)) v.push({ path: s.cwd, name: `${agentName(s.agent)}: ${s.branch}` });
  }
  return v;
}

function dialog(title, body, okText, onOk) {
  const d = $('#dlg');
  const form = el('form', { onsubmit: (e) => { e.preventDefault(); d.close(); attempt(onOk); } },
    el('h2', {}, title), body,
    el('div', { class: 'btns' },
      el('button', { type: 'button', onclick: () => d.close() }, t('Cancel')),
      el('button', { type: 'submit', class: 'go' }, okText)));
  d.replaceChildren(form);
  d.showModal();
}

function newAgent() {
  const agent = el('select', {}, state.agents.filter((a) => a.installed).map((a) => el('option', { value: a.id }, a.name)));
  const place = el('select', {}, roots().map((r) => el('option', { value: r.path }, r.name)));
  const iso = el('input', { type: 'checkbox' });
  const prompt = el('textarea', { rows: 3 });
  const guess = () => {
    const p = state.projects.find((x) => x.path === place.value);
    iso.checked = !!p?.is_git && state.sessions.some((s) => s.cwd === place.value && s.status !== 'exited');
  };
  place.addEventListener('change', guess);
  guess();
  dialog(t('New agent'), el('div', {},
    el('label', {}, t('Agent'), agent), el('label', {}, t('Project'), place),
    el('label', { class: 'check' }, iso, t('Separate branch')),
    el('label', {}, t('Task, may be left empty'), prompt)), t('Start'), async () => {
    const r = await call('spawn', { agent: agent.value, root: place.value, isolate: iso.checked, prompt: prompt.value });
    openTerm(r.sid);
  });
}

// ---------- files ----------

function rootPicker(list, change) {
  const s = el('select', { 'aria-label': t('Folder'), onchange: () => { root = s.value; change(); } },
    list.map((r) => el('option', { value: r.path }, r.name)));
  s.value = root;
  return s;
}

async function showFiles() {
  const list = roots();
  if (!list.some((r) => r.path === root)) root = list[0]?.path || '';
  if (!root) return main.replaceChildren(el('p', { class: 'empty' }, t('No projects yet')));
  const me = ++turn;
  const tree = await attempt(() => call('tree', { root }));
  if (!tree || me !== turn) return;
  const box = el('div');
  const find = el('input', { type: 'text', placeholder: t('Find a file'), 'aria-label': t('Find a file'), autocapitalize: 'off', oninput: () => fill() });
  const fill = () => {
    const q = find.value.toLowerCase();
    const hit = tree.filter((f) => (q ? f.path.toLowerCase().includes(q) : !onlyChanged || f.mark));
    box.replaceChildren(...hit.slice(0, 400).map((f) => el('button', { class: 'row', onclick: () => showFile(f.path, f.mark ? 'diff' : 'file') },
      el('span', { class: 'grow path' }, f.path),
      f.mark && el('span', { class: f.mark === 'D' ? 'minus' : 'plus' }, f.mark === '?' ? 'A' : f.mark))));
    if (!hit.length) box.append(el('p', { class: 'empty' }, q ? t('Nothing found') : t('No changes')));
    if (hit.length > 400) box.append(el('p', { class: 'muted' }, t('{n} more. Narrow the search.', { n: hit.length - 400 })));
  };
  const chip = (text, on) => el('button', { 'aria-pressed': String(onlyChanged === on), onclick: () => { onlyChanged = on; showFiles(); } }, text);
  main.replaceChildren(rootPicker(list, showFiles), el('div', { class: 'chips' }, chip(t('Changed'), true), chip(t('All'), false)), find, box);
  fill();
}

function sub(title, goBack) {
  back = goBack;
  $('#title').textContent = title;
  $('#back').hidden = false;
  main.scrollTop = 0;
}

function diffView(text) {
  const box = el('div', { class: 'diff' });
  let inside = false;
  for (const l of text.split('\n')) {
    if (l.startsWith('@@')) { inside = true; box.append(el('div', { class: 'h' }, l)); continue; }
    if (l.startsWith('diff --git')) inside = false;
    if (inside && l) box.append(el('div', { class: { '+': 'a', '-': 'd' }[l[0]] || '' }, l));
  }
  return box.children.length ? box : el('p', { class: 'empty' }, t('No changes'));
}

async function showFile(path, mode) {
  sub(base(path), () => go('files'));
  const me = ++turn;
  const chip = (text, m) => el('button', { 'aria-pressed': String(mode === m), onclick: () => showFile(path, m) }, text);
  const chips = el('div', { class: 'chips' }, chip(t('File'), 'file'), chip(t('Changes'), 'diff'), chip(t('File with changes'), 'full'), chip(t('Against base'), 'base'));
  main.replaceChildren(chips, el('p', { class: 'muted path' }, path));
  try {
    let body;
    if (mode === 'file') {
      const f = await call('file_html', { root, path });
      body = el('div');
      body.innerHTML = f.html; // Escaped by the program, and CSP forbids scripts on top of that.
      if (f.truncated) body.append(el('p', { class: 'warn' }, t('The file is large, only the beginning is shown.')));
    } else {
      body = diffView(await call('diff', { root, path, base: mode === 'base', full: mode === 'full' }));
    }
    if (me === turn) main.append(body);
  } catch (e) { if (me === turn) main.append(el('p', { class: 'empty' }, e.message)); }
}

// ---------- branches ----------

const LANES = ['#7ab0f5', '#f0a868', '#8ccf8a', '#c792ea', '#6fd6d0', '#f07178', '#f2cc60'];

async function showGit() {
  const list = state.projects.filter((p) => p.is_git);
  if (!list.some((p) => p.path === root)) {
    root = state.sessions.find((s) => s.cwd === root)?.project || list[0]?.path || '';
  }
  if (!root) return main.replaceChildren(el('p', { class: 'empty' }, t('No projects under git yet')));
  const me = ++turn, at = root;
  main.replaceChildren(rootPicker(list, showGit), el('p', { class: 'muted' }, t('Checking branches…')));
  const got = await attempt(() => Promise.all([call('conflicts', { root: at }), call('graph', { root: at })]));
  if (!got || me !== turn) return;
  const [rep, graph] = got;
  const out = [rootPicker(list, showGit), el('h2', {}, t('Overlaps'))];
  if (!rep.pairs.length) out.push(el('p', { class: 'good' }, t('The branches do not overlap')));
  for (const p of rep.pairs) {
    out.push(el('p', {}, el('span', { class: p.conflicts.length ? 'bad' : 'warn' }, p.conflicts.length ? t('Conflict') : t('Same files')), `: ${p.a} ↔ ${p.b}`));
    for (const f of p.conflicts) out.push(el('button', { class: 'row path bad', onclick: () => showConflict(at, p, f) }, f));
    for (const f of p.shared) out.push(el('p', { class: 'muted path' }, `${f}: ${t('merges by itself')}`));
  }
  out.push(el('h2', {}, t('Branches')));
  const into = list.find((p) => p.path === at)?.branch;
  for (const b of rep.branches) {
    const facts = [b.is_base && t('base'), b.ahead && t('own commits: {n}', { n: b.ahead }), b.behind && t('behind: {n}', { n: b.behind }), b.dirty && t('uncommitted: {n}', { n: b.dirty })].filter(Boolean);
    out.push(el('div', { class: 'row' },
      el('span', { class: 'grow' }, el('span', { class: 'path' }, b.name), el('small', {}, facts.join(', ') || t('no changes of its own'))),
      b.path && b.dirty > 0 && el('button', { onclick: () => commit(b) }, t('Commit')),
      b.name !== into && b.ahead > 0 && el('button', { onclick: () => merge(at, b, into) }, t('Merge'))));
  }
  if (rep.skipped) out.push(el('p', { class: 'muted' }, t('Old branches not checked: {n}', { n: rep.skipped })));
  out.push(el('h2', {}, t('History')), el('div', { class: 'graph' }, graph.slice(0, 150).map((r) => el('div', {},
    r.cells.map(([c, lane]) => el('span', { style: { color: LANES[lane % LANES.length] } }, c)),
    r.commit && [' ', r.commit.refs.map((x) => [el('span', { class: 'ref' }, x.replace('HEAD -> ', '')), ' ']).flat(), r.commit.subject]))));
  main.replaceChildren(...out);
}

function commit(b) {
  const text = el('input', { type: 'text', required: true });
  dialog(t('Commit {files}', { files: plural('{n} file|{n} files', b.dirty) }), el('label', {}, t('Commit message for {branch}', { branch: b.name }), text), t('Commit'), async () => {
    await call('commit', { root: b.path, message: text.value });
    toast(t('Committed'));
    showGit();
  });
}

function merge(at, b, into) {
  dialog(t('Merge {branch} into {into}?', { branch: b.name, into }), el('p', { class: 'muted' }, t('If there is a conflict, the merge will not start.')), t('Merge'), async () => {
    toast(t('Merged: {commit}', { commit: await call('merge', { root: at, source: b.name }) }));
    showGit();
  });
}

async function showConflict(at, p, path) {
  sub(base(path), () => go('git'));
  const me = ++turn;
  const f = await attempt(() => call('conflict_file', { root: at, a: p.a, b: p.b, path }));
  if (!f || me !== turn) return;
  if (f.binary) return main.replaceChildren(el('p', { class: 'empty' }, t('Binary file: git cannot merge it by itself')));
  let side = '', first = null;
  const box = el('div', { class: 'diff' }, f.text.split('\n').map((l) => {
    let cls = side;
    if (l.startsWith('<<<<<<< ')) { side = 'ours'; cls = 'h'; }
    else if (side && l.startsWith('=======')) { side = 'theirs'; cls = 'h'; }
    else if (side && l.startsWith('>>>>>>> ')) { side = ''; cls = 'h'; }
    const d = el('div', { class: cls }, l || ' ');
    if (cls === 'h') first ||= d;
    return d;
  }));
  main.replaceChildren(el('p', { class: 'muted' }, t('This is how the merge of {a} and {b} looks', { a: p.a, b: p.b })), box);
  first?.scrollIntoView({ block: 'center', inline: 'start' });
}

// ---------- limits ----------

function until(at) {
  const s = at - Date.now() / 1000;
  if (s <= 0) return t('resets any moment');
  if (s < 3600) return t('resets in {m} min', { m: Math.ceil(s / 60) });
  if (s < 86400) return t('resets in {h} h {m} min', { h: Math.floor(s / 3600), m: Math.floor((s % 3600) / 60) });
  return t('resets in {d} d {h} h', { d: Math.floor(s / 86400), h: Math.floor((s % 86400) / 3600) });
}

let limitsKey = '';
function showLimits() {
  // Redrawing every 200 ms would break the animation.
  const key = JSON.stringify([lang.lang, state.limits, state.sessions.map((s) => [s.agent, s.status === 'working'])]);
  if (key === limitsKey && main.querySelector('.limit')) return;
  limitsKey = key;
  const out = state.limits.map((l) => {
    const busy = state.sessions.some((s) => s.agent === l.agent && s.status === 'working');
    return el('div', { class: `limit ${l.agent} ${busy ? 'working' : ''}` },
      el('div', { class: 'head' }, logo(l.agent), agentName(l.agent), el('span', { class: 'muted' }, l.plan)),
      l.windows.map((w) => el('div', { class: 'w' },
        el('div', {}, el('span', {}, w.label), el('b', {}, `${Math.round(w.used)}%`)),
        el('div', { class: 'gauge' }, el('i', { style: { width: `${Math.min(100, w.used)}%`, background: `var(--${w.used >= 90 ? 'red' : w.used >= 75 ? 'yellow' : 'green'})` } })),
        w.resets_at && el('small', { class: 'muted' }, until(w.resets_at)))),
      l.notes.map((n) => el('p', { class: 'muted' }, n)),
      l.error && el('p', { class: 'warn' }, l.windows.length ? t('The numbers may be out of date: {error}', { error: l.error }) : l.error));
  });
  main.replaceChildren(...(out.length ? out : [el('p', { class: 'empty' }, t('Asking the agents…'))]));
}

// ---------- terminal ----------

let open = null, term, fit;

const KEYS = [
  ['Esc', '\x1b'], ['↑', 'up'], ['↓', 'down'], ['⏎', '\r'], ['1', '1'], ['2', '2'], ['3', '3'],
  ['Tab', '\t'], ['⇧Tab', '\x1b[Z'], ['←', 'left'], ['→', 'right'], ['Ctrl+C', '\x03'], ['/', '/'],
];
const ARROWS = { up: 'A', down: 'B', right: 'C', left: 'D' };
$('#keys').append(...KEYS.map(([t, k]) => el('button', {
  type: 'button',
  // Do not take focus from the input field, or the phone keyboard closes.
  onpointerdown: (e) => e.preventDefault(),
  onclick: () => send(ARROWS[k] ? `\x1b${term?.modes.applicationCursorKeysMode ? 'O' : '['}${ARROWS[k]}` : k),
}, t)));

function send(data) {
  if (!open) return;
  claim();
  cast('input', { sid: open, data });
}

/** Whoever types sets the screen size. */
function claim() {
  const d = fit?.proposeDimensions();
  const s = state.sessions.find((x) => x.sid === open);
  if (d?.cols && s && s.status !== 'exited' && (s.cols !== d.cols || s.rows !== d.rows)) {
    cast('resize', { sid: open, cols: d.cols, rows: d.rows });
  }
}

function attach() {
  cast('attach', { sid: open });
  const d = fit.proposeDimensions();
  if (d?.cols) cast('resize', { sid: open, cols: d.cols, rows: d.rows });
}

function openTerm(sid) {
  open = sid;
  // The box holds text for the agent that was open before; start it empty for this one.
  text.value = ''; sent = ''; text.style.height = 'auto';
  main.hidden = true; $('#nav').hidden = true; $('#term').hidden = false; $('#back').hidden = false;
  $('#screen').replaceChildren();
  term = new Terminal({ fontSize: 12, fontFamily: 'ui-monospace, Menlo, Consolas, monospace', scrollback: 3000, cursorBlink: false, theme: { background: '#12141a', foreground: '#d8dee9' } });
  fit = new FitAddon.FitAddon();
  term.loadAddon(fit);
  term.open($('#screen'));
  // The program on the computer answers terminal queries, the agent does not need a second reply.
  const mute = () => true;
  for (const id of [{ final: 'c' }, { prefix: '>', final: 'c' }, { final: 'n' }, { prefix: '?', final: 'n' }, { prefix: '>', final: 'q' }, { intermediates: '$', final: 'p' }, { prefix: '?', intermediates: '$', final: 'p' }]) {
    term.parser.registerCsiHandler(id, mute);
  }
  for (const n of [10, 11, 12]) term.parser.registerOscHandler(n, (d) => d.includes('?'));
  term.onData(send);
  termTitle();
  attach();
}

$('#act').addEventListener('click', () => {
  const s = state.sessions.find((x) => x.sid === open);
  if (!s) return;
  if (s.status === 'exited') {
    attempt(async () => {
      const r = await call('restart', { sid: s.sid });
      closeTerm();
      openTerm(r.sid);
    });
  } else {
    dialog(t('Stop {agent}?', { agent: agentName(s.agent) }), el('p', { class: 'muted' }, t('The conversation can be continued later.')), t('Stop'), () => call('kill', { sid: s.sid }));
  }
});

function closeTerm() {
  cast('detach', { sid: open });
  term.dispose();
  open = term = fit = null;
  main.hidden = false; $('#nav').hidden = false; $('#term').hidden = true; $('#act').hidden = true;
  go('agents');
}

function termTitle() {
  const s = state.sessions.find((x) => x.sid === open);
  // An agent that has just started may not be in the list yet.
  $('#title').textContent = s ? `${agentName(s.agent)}, ${status(s.status)}` : t('Agent');
  $('#act').hidden = !s;
  $('#act').textContent = s?.status === 'exited' ? t('Continue') : t('Stop');
}

function onFrame(buf) {
  const v = new DataView(buf);
  if (!term || v.getUint32(0, true) !== open) return;
  const kind = v.getUint8(4), body = new Uint8Array(buf, 5);
  if (kind === 2) {
    // Change the size in order with the output: a write without data waits until the previous one is parsed.
    const cols = v.getUint16(5, true), rows = v.getUint16(7, true), t = term;
    t.write('', () => t.resize(cols, rows));
  } else term.write(body);
}

// Touch scrolling: xterm.js does not scroll on a phone by itself, so the finger movement is turned
// into scrolled lines here. Moving the finger up shows the lines below (positive = down).
// A full-screen agent has no history in the terminal, so it gets the wheel itself, as on a computer.
function scrollTerm(lines) {
  if (term.buffer.active.type !== 'alternate') return term.scrollLines(lines);
  const n = Math.min(Math.abs(lines), 10);
  if (term.modes.mouseTrackingMode !== 'none') {
    send(`\x1b[<${lines > 0 ? 65 : 64};1;1M`.repeat(n));
  } else {
    const dir = lines > 0 ? 'B' : 'A';
    send(`\x1b${term.modes.applicationCursorKeysMode ? 'O' : '['}${dir}`.repeat(n));
  }
}

const screenEl = $('#screen');
let touchY = null, touchRest = 0;
screenEl.addEventListener('touchstart', (e) => { touchY = e.touches[0].clientY; touchRest = 0; }, { passive: true });
screenEl.addEventListener('touchmove', (e) => {
  if (!term || touchY === null) return;
  e.preventDefault();
  const y = e.touches[0].clientY;
  const line = screenEl.clientHeight / term.rows;
  touchRest += touchY - y;
  touchY = y;
  const lines = Math.trunc(touchRest / line);
  if (lines) { scrollTerm(lines); touchRest -= lines * line; }
}, { passive: false });
screenEl.addEventListener('touchend', () => { touchY = null; });

let sizeTimer;
new ResizeObserver(() => { clearTimeout(sizeTimer); sizeTimer = setTimeout(() => open && claim(), 200); }).observe($('#screen'));

const text = $('#text');
// What the agent has already received from the box. Typed characters go one by one, as keystrokes,
// so the agent sees typing and shows its command hints (for example after "/").
let sent = '';
function typeSync(e) {
  if (e?.isComposing) return;
  const a = Array.from(sent), b = Array.from(text.value);
  let p = 0;
  while (p < a.length && p < b.length && a[p] === b[p]) p++;
  const ins = b.slice(p).join('');
  for (let i = p; i < a.length; i++) send('\x7f');
  // A paste goes whole, in brackets, so the agent does not take its line breaks for Enter.
  if (e?.inputType?.startsWith('insertFromPaste') && ins) {
    const body = ins.replaceAll('\x1b[201~', '');
    send(term?.modes.bracketedPasteMode ? `\x1b[200~${body}\x1b[201~` : body.replace(/\n/g, ' '));
  } else {
    for (const ch of b.slice(p)) send(ch);
  }
  sent = text.value;
}
text.addEventListener('input', (e) => {
  text.style.height = 'auto'; text.style.height = `${text.scrollHeight + 2}px`;
  typeSync(e);
});
text.addEventListener('compositionend', () => typeSync());
$('#say').addEventListener('submit', (e) => {
  e.preventDefault();
  text.value = ''; sent = ''; text.style.height = 'auto';
  send('\r');
});

loadLang().then(() => { go('agents'); connect(); });
