const { invoke } = window.__TAURI__.core;
const $ = id => document.getElementById(id);
const all = q => document.querySelectorAll(q);
const steps = ['address', 'number', 'link', 'hello'];

let s = {};          // what the app reports, refreshed every second
let page = null;     // the screen being shown
let lang = 'JavaScript';
let filled = false;  // the reply form is filled in once, so typing is never overwritten
const drawn = {};    // last message drawn in each list

const metaPage = path => s.appId ? `https://developers.facebook.com/apps/${s.appId}/${path}` : 'https://developers.facebook.com/apps/';
const configPage = () => metaPage('whatsapp-business/wa-settings/');
const open = url => invoke('open_link', { url });

// ---------- Screens ----------

function go(to, why) {
  page = to;
  if (why === 'secret') $('secret-form').closest('details').open = true;
  if (why === 'code') localStorage.setItem('skip-code', '1');   // seeing it is enough
  // Later on, these screens are opened from Settings, and the menu stays
  const setup = steps.includes(to) && !s.setupDone;
  $('steps').hidden = !setup;
  $('tabs').hidden = setup;
  all('section').forEach(el => el.classList.toggle('now', el.dataset.page === to));
  all('#tabs button').forEach(b => b.classList.toggle('now', b.dataset.tab === (steps.includes(to) ? 'settings' : to)));
  all('#steps li').forEach((li, i) => {
    const now = steps.indexOf(to);
    li.classList.toggle('now', i === now);
    li.classList.toggle('done', i < now);
    if (i === now) li.setAttribute('aria-current', 'step'); else li.removeAttribute('aria-current');
  });
  all('.result').forEach(r => say(r, ''));
  document.querySelector('main').scrollTop = 0;
  draw();
  for (const id of ['chat', 'hello-chat']) $(id).scrollTop = $(id).scrollHeight;   // show the newest message
}

function firstUnfinishedStep() {
  if (!s.address) return 'address';
  if (!s.phone) return 'number';
  return s.connected ? 'hello' : 'link';
}

/** Where to go when a step is finished: back to the app, or on to the next step. */
const next = () => go(s.setupDone ? (s.connected ? 'messages' : 'link') : firstUnfinishedStep());

function say(el, text, kind = '') {
  el.textContent = text;
  el.className = 'result ' + kind;
}

function put(id, text) {
  if ($(id).textContent !== text) $(id).textContent = text;
}

function drawMessages(id, empty) {
  const box = $(id), list = s.recent;
  const last = list.length ? list[list.length - 1].n : 0;
  if (drawn[id] === last) return;
  drawn[id] = last;
  const atEnd = box.scrollHeight - box.scrollTop - box.clientHeight < 60;
  box.replaceChildren(...(list.length ? list : [null]).map(m => {
    const el = document.createElement(m ? 'div' : 'p');
    if (!m) { el.className = 'empty'; el.textContent = empty; return el; }
    el.className = 'bubble ' + m.kind;
    const who = document.createElement('small');
    const time = new Date(m.at * 1000).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });
    who.textContent = { in: m.name || '+' + m.who, out: 'to +' + m.who, failed: 'Not sent to +' + m.who }[m.kind] + ', ' + time;
    el.append(m.text, who);
    return el;
  }));
  if (atEnd) box.scrollTop = box.scrollHeight;
}

function drawAlert() {
  let text = '', label = '', to = '';
  const hours = s.expiresAt ? (s.expiresAt * 1000 - Date.now()) / 36e5 : Infinity;
  if (s.link === 'failed') [text, label, to] = [s.linkProblem, 'Check ngrok', 'address'];
  else if (s.problem) [text, label, to] = [s.problem, 'Fix it', 'number'];
  else if (s.setupDone && hours < 48) {
    const when = new Date(s.expiresAt * 1000).toLocaleString([], { weekday: 'long', hour: 'numeric', minute: '2-digit' });
    [text, label, to] = [hours > 0 ? `Your WhatsApp key stops working on ${when}.` : 'Your WhatsApp key has run out.', 'Get a lasting one', 'help'];
  }
  // During setup each step shows its own errors
  const show = text && s.setupDone && page !== to;
  $('alert').hidden = !show;
  if (show) {
    $('alert').querySelector('p').textContent = text;
    $('alert').querySelector('button').textContent = label;
    $('alert').querySelector('button').onclick = () => go(to);
  }
}

/** What is worth doing after setup, most useful first. Each is shown until it is done or skipped. */
const nextSteps = () => [
  { id: 'link', done: s.connected, title: 'Finish linking Meta', why: 'Until then, messages to your number do not reach wakit.', go: 'link', label: 'Link it' },
  { id: 'key', done: !s.expiresAt || !$('alert').hidden, title: 'Get a key that lasts', why: 'The one you pasted stops working after about a day.', go: 'help', label: 'Show me how' },
  { id: 'ai', done: s.hasGroq && s.botContext, title: 'Teach it about your business', why: 'Turn on AI replies and tell it your hours, prices and common questions.', go: 'replies', label: 'Set up replies' },
  { id: 'start', done: s.autostart, title: 'Start with this computer', why: 'So nobody goes unanswered after a restart.', go: 'settings', label: 'Open settings' },
  { id: 'secret', done: s.hasSecret, title: 'Turn away fake messages', why: 'Add your app secret, so wakit can tell which messages really come from WhatsApp.', go: 'link', label: 'Add it' },
  { id: 'code', done: s.forwardUrl, title: 'Use WhatsApp in your own project', why: 'Copy a few lines to send messages from your website or app.', go: 'code', label: 'Get the code' },
].filter(step => !step.done && !localStorage.getItem('skip-' + step.id));

function drawNext() {
  const list = nextSteps(), step = list[0];
  $('next').hidden = !step || (s.hasToken && !s.phone);   // wait until the key has been checked
  if (!step) return;
  put('next-count', list.length > 1 ? `Do this next (${list.length - 1} more after it)` : 'Do this next');
  put('next-title', step.title);
  put('next-why', step.why);
  put('next-go', step.label);
  $('next-go').onclick = () => go(step.go, step.id);
  $('next-skip').onclick = () => { localStorage.setItem('skip-' + step.id, '1'); draw(); };
}

function drawLight() {
  const [kind, text] =
    s.link === 'failed' ? ['bad', 'Offline'] :
    s.link === 'opening' ? ['wait', 'Going online…'] :
    s.link === 'off' ? ['', 'Not set up yet'] :
    s.problem ? ['bad', 'WhatsApp key needs attention'] :
    s.connected && s.phone ? ['good', `Answering on ${s.phone}`] :
    s.hasToken && !s.phone ? ['wait', 'Checking your key…'] : ['wait', 'Online, not linked to Meta yet'];
  $('light').className = 'light ' + kind;
  put('light', text);
}

const snippets = {
  JavaScript: (url, key) => `await fetch('${url}', {
  method: 'POST',
  headers: { 'x-api-key': '${key}' },
  body: JSON.stringify({
    to: '919876543210',
    message: 'Your order is ready',
  }),
});`,
  Python: (url, key) => `import requests

requests.post(
    "${url}",
    headers={"x-api-key": "${key}"},
    json={"to": "919876543210", "message": "Your order is ready"},
)`,
  PHP: (url, key) => `$request = curl_init('${url}');
curl_setopt_array($request, [
    CURLOPT_HTTPHEADER => ['x-api-key: ${key}'],
    CURLOPT_POSTFIELDS => json_encode([
        'to' => '919876543210',
        'message' => 'Your order is ready',
    ]),
    CURLOPT_RETURNTRANSFER => true,
]);
echo curl_exec($request);`,
  curl: (url, key) => `curl ${url} \\
  -H "x-api-key: ${key}" \\
  -d '{"to": "919876543210", "message": "Your order is ready"}'`,
};
const sendUrl = () => `${s.address || 'https://your-address'}/api/send`;

function draw() {
  drawLight();
  drawAlert();
  drawNext();
  put('callback', s.address ? `${s.address}/webhook` : 'Going online…');
  put('verify', s.verifyToken);
  $('link-wait').className = 'waiting' + (s.connected ? ' good' : '');
  $('link-wait').lastChild.textContent = s.connected ? 'Meta is linked' : 'Waiting for Meta…';
  put('hello-phone', s.phone || 'your number');
  put('home-line', s.phone ? `People can write to ${s.phone}. Only messages since wakit started are shown.` : 'Only messages since wakit started are shown.');
  put('send-url', sendUrl());
  put('snippet', snippets[lang](sendUrl(), 'YOUR_API_KEY'));
  put('set-phone', s.phone || 'Not checked yet');
  put('set-link', s.connected ? 'Linked' : 'Not linked yet');
  put('set-address', s.address || 'Offline');
  put('version', `Version ${s.version}.`);
  $('autostart').checked = s.autostart;
  drawMessages('chat', 'No messages yet. Send hi to your number to try it.');
  drawMessages('hello-chat', 'Waiting for your message…');
  if (!filled) {
    filled = true;
    $('bot-name').value = s.botName;
    $('bot-context').value = s.botContext;
    $('forward').value = s.forwardUrl;
  }
  $('groq').placeholder = s.hasGroq ? 'Saved. Paste a new one to replace it.' : '';
}

let wasConnected = false, resuming = false;
async function refresh() {
  s = await invoke('snapshot');
  if (page === null) {
    go(s.setupDone ? 'messages' : 'address');
    resuming = !s.setupDone && s.link !== 'off';
  }
  // Closed halfway through setup: carry on where it stopped, once the saved keys have been checked
  if (resuming && (s.link === 'failed' || (s.address && (!s.hasToken || s.phone || s.problem)))) {
    resuming = false;
    if (page === 'address') go(firstUnfinishedStep());
  }
  // Meta has just said yes: move on, after a moment to see it
  if (page === 'link' && s.connected && !wasConnected) setTimeout(() => page === 'link' && next(), 1400);
  wasConnected = s.connected;
  draw();
}

// ---------- Forms ----------

/** Runs a command for a form: shows progress, then the error, or carries on. */
function onSubmit(id, working, run) {
  $(id).onsubmit = async e => {
    e.preventDefault();
    const button = e.target.querySelector('button:not([type=button])'), result = e.target.querySelector('.result');
    button.disabled = true;
    say(result, working);
    try {
      await run(result);
    } catch (error) {
      say(result, error.message || String(error), 'bad');
      askForMore(error, result);
    }
    button.disabled = false;
  };
}

/** The key works, but Meta needs one more answer. */
function askForMore(error, result) {
  $('phones').hidden = error.needs !== 'phone';
  $('account-form').hidden = error.needs !== 'account';
  if (error.needs === 'phone') {
    say(result, 'You have several numbers. Which one should wakit use?');
    $('phones').replaceChildren(...error.phones.map(p => {
      const b = document.createElement('button');
      b.className = 'plain';
      b.textContent = p.name;
      b.onclick = () => useWhatsapp({ WHATSAPP_PHONE_NUMBER_ID: p.id }).catch(e => say(result, e.message, 'bad'));
      return b;
    }));
  }
  if (error.needs === 'account') {
    say(result, '');
    $('account').focus();
  }
}

async function useWhatsapp(values) {
  await invoke('use_whatsapp', { values });
  $('phones').hidden = $('account-form').hidden = true;
  await refresh();
  next();
}

async function useNgrok(token) {
  await invoke('use_ngrok', { token });
  $('ngrok-token').value = '';
  await refresh();
  next();
}

onSubmit('ngrok-form', 'Getting your address…', () => useNgrok($('ngrok-token').value));
onSubmit('token-form', 'Asking Meta about your number…', async () => {
  await useWhatsapp({ WHATSAPP_TOKEN: $('token').value });
  $('token').value = '';
});
onSubmit('account-form', 'Looking up your number…', () => useWhatsapp({ WHATSAPP_BUSINESS_ACCOUNT_ID: $('account').value }));
onSubmit('secret-form', 'Filling in Meta for you…', async () => {
  await useWhatsapp({ WHATSAPP_APP_SECRET: $('secret').value });
  $('secret').value = '';
});
onSubmit('replies-form', 'Saving…', async result => {
  const values = { BOT_NAME: $('bot-name').value, BOT_CONTEXT: $('bot-context').value, FORWARD_URL: $('forward').value };
  if ($('groq').value) values.GROQ_API_KEY = $('groq').value;
  await invoke('save_replies', { values });
  $('groq').value = '';
  await refresh();
  say(result, 'Saved. The next message uses this.', 'good');
});

$('ngrok-use').onclick = async e => {
  const result = $('ngrok-form').querySelector('.result');
  e.target.disabled = true;
  say(result, 'Getting your address…');
  await useNgrok(null).catch(error => say(result, error.message, 'bad'));
  e.target.disabled = false;
};
$('finish').onclick = async () => {
  await invoke('set_setup_done', { done: true });
  await refresh();
  go('messages');
};
$('autostart').onchange = e => invoke('set_autostart', { on: e.target.checked }).finally(refresh);

// ---------- Buttons ----------

async function copy(button, text) {
  const label = button.textContent;
  await navigator.clipboard.writeText(text);
  button.textContent = 'Copied';
  setTimeout(() => button.textContent = label, 1300);
}
all('[data-copy]').forEach(b => b.onclick = () => copy(b, $(b.dataset.copy).textContent));
$('copy-key').onclick = e => copy(e.target, s.apiKey);
$('copy-snippet').onclick = e => copy(e.target, snippets[lang](sendUrl(), s.apiKey));

all('[data-open]').forEach(b => b.onclick = () => open(b.dataset.open));
all('[data-goto]').forEach(b => b.onclick = () => go(b.dataset.goto));
all('[data-tab]').forEach(b => b.onclick = () => go(b.dataset.tab));
$('open-config').onclick = $('reopen-config').onclick = () => open(configPage());
$('open-secret').onclick = () => open(metaPage('settings/basic/'));
$('open-setup').onclick = () => open(metaPage('whatsapp-business/wa-dev-console/'));

$('langs').append(...Object.keys(snippets).map(name => {
  const b = document.createElement('button');
  b.textContent = name;
  b.role = 'tab';
  b.ariaSelected = name === lang;
  b.onclick = () => {
    lang = name;
    [...$('langs').children].forEach(c => c.ariaSelected = c === b);
    draw();
  };
  return b;
}));

invoke('ngrok_found').then(found => $('ngrok-found').hidden = !found);
refresh();
setInterval(refresh, 1000);
