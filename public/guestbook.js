(function () {
  var list = document.getElementById("gb-list");
  var form = document.getElementById("gb-form");
  var status = document.getElementById("gb-status");
  var nameInput = form.elements.name;
  var urlInput = form.elements.url;
  var linkBtn = document.getElementById("gb-link");
  var sendBtn = form.querySelector("[type=submit]");

  var adj = ["sleepy", "shy", "lost", "tiny", "silly", "grumpy", "cozy", "sneaky",
    "lazy", "curious", "dizzy", "quiet", "feral", "smol", "anxious", "chaotic"];
  var noun = ["daemon", "penguin", "cat", "fox", "ghost", "raccoon", "frog", "moth",
    "otter", "crow", "hamster", "kernel", "process", "packet", "goblin", "bunny"];
  function pick(a) { return a[Math.floor(Math.random() * a.length)]; }
  function randomName() { return pick(adj) + " " + pick(noun); }

  var placeholders = [
    "meow meow maow purr",
    "mrrp mrrrow nya~",
    "мяу мяу мур мур",
    "тут был даня",
    "hiii kurumi :3",
    "i use arch btw",
    "its so renakover",
    "nyaaa~ :3",
    "how do i exit vim",
    "segmentation fault (core dumped)",
    "rewrite it in rust",
    "sudo make me a sandwich"
  ];
  var curPh = -1;
  function nextPlaceholder() {
    var i;
    do { i = Math.floor(Math.random() * placeholders.length); } while (i === curPh);
    curPh = i;
    form.elements.message.placeholder = placeholders[i];
  }
  nextPlaceholder();

  var saved = null;
  try { saved = localStorage.getItem("gb-name"); } catch (e) {}
  nameInput.value = saved || randomName();
  document.getElementById("gb-dice").addEventListener("click", function () {
    nameInput.value = randomName();
  });

  linkBtn.addEventListener("click", function () {
    urlInput.disabled = urlInput.hidden = !urlInput.hidden;
    linkBtn.textContent = urlInput.hidden ? "+ link" : "remove link";
    linkBtn.setAttribute("aria-expanded", String(!urlInput.hidden));
    if (!urlInput.hidden) urlInput.focus();
  });

  function el(tag, text) {
    var node = document.createElement(tag);
    node.textContent = text;
    return node;
  }

  function render(entries) {
    list.replaceChildren();
    if (!entries.length) {
      list.append(el("p", "no entries yet. be the first :3"));
      return;
    }
    var target = list;
    entries.slice().reverse().forEach(function (e, index) {
      if (index === 10) {
        target = document.createElement("details");
        target.append(el("summary", "older messages"));
        list.append(target);
      }
      var entry = document.createElement("p");
      var author = el("b", e.name);
      if (e.url) {
        var link = el("a", e.name);
        link.href = e.url;
        link.rel = "nofollow ugc noopener noreferrer";
        link.target = "_blank";
        author.replaceChildren(link);
      }
      var date = new Date(e.created * 1000);
      var time = el("time", date.toLocaleDateString("ru-RU") + " " +
        date.toLocaleTimeString("ru-RU", { hour: "2-digit", minute: "2-digit" }));
      time.dateTime = date.toISOString();
      var meta = document.createElement("small");
      meta.append(time);
      if (e.private) meta.append(" / private: only you and kurumi can see this");
      else if (e.pending) meta.append(" / waiting for a reply: only you can see this for now");
      entry.append(author, " | ", meta, document.createElement("br"), el("span", e.message));
      if (e.reply) entry.append(document.createElement("br"), el("span", "> " + e.reply));
      target.append(entry);
    });
  }

  // Entries this browser posted: [{id, token}], so the author can see
  // their own message before it's approved.
  function getOwn() {
    try {
      var o = JSON.parse(localStorage.getItem("gb-own") || "[]");
      return Array.isArray(o) ? o : [];
    } catch (e) { return []; }
  }
  function setOwn(o) {
    try { localStorage.setItem("gb-own", JSON.stringify(o.slice(-50))); } catch (e) {}
  }

  function load() {
    var own = getOwn();
    var headers = {};
    if (own.length) {
      headers["X-Guestbook-Own"] = own.map(function (o) { return o.id + ":" + o.token; }).join(",");
    }
    return fetch("/api/guestbook", { headers: headers }).then(function (r) {
      if (!r.ok) throw new Error(r.status);
      return r.json();
    }).then(function (entries) {
      // Forget entries that were deleted.
      var seen = {};
      entries.forEach(function (e) { if (e.own) seen[e.id] = true; });
      var kept = own.filter(function (o) { return seen[o.id]; });
      if (kept.length !== own.length) setOwn(kept);
      render(entries);
    }).catch(function () {
      list.textContent = "";
      list.appendChild(el("p", "guestbook is offline right now"));
    });
  }
  load();

  form.addEventListener("submit", function (ev) {
    ev.preventDefault();
    var msg = form.elements.message.value.trim();
    if (!msg) {
      status.textContent = "write something first";
      return;
    }
    var priv = form.elements.private.checked;
    sendBtn.disabled = true;
    status.textContent = "sending...";
    try { localStorage.setItem("gb-name", nameInput.value.trim()); } catch (e) {}
    fetch("/api/guestbook", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        name: nameInput.value,
        url: urlInput.hidden ? "" : urlInput.value,
        message: msg,
        private: priv,
        website: form.elements.website.value
      })
    }).then(function (r) {
      return r.json().catch(function () { return {}; }).then(function (j) {
        if (!r.ok) throw new Error(j.error || "something went wrong (" + r.status + ")");
        return j;
      });
    }).then(function (j) {
      form.elements.message.value = "";
      nextPlaceholder();
      status.textContent = priv
        ? "sent! only kurumi will see it"
        : "sent! others will see it once kurumi replies";
      if (j.id && j.token) {
        var own = getOwn();
        own.push({ id: j.id, token: j.token });
        setOwn(own);
        return load();
      }
    }).catch(function (e) {
      status.textContent = "error: " + e.message;
    }).then(function () {
      sendBtn.disabled = false;
    });
  });

  form.elements.message.addEventListener("keydown", function (e) {
    if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) form.requestSubmit();
  });
})();
