(function () {
  var userLabel = document.getElementById("sh-user-label");
  var authBtns = document.getElementById("sh-auth-btns");
  var showLoginBtn = document.getElementById("sh-show-login");
  var showRegBtn = document.getElementById("sh-show-reg");
  var logoutBtn = document.getElementById("sh-logout-btn");
  var authForm = document.getElementById("sh-auth-form");
  var authUser = document.getElementById("sh-auth-user");
  var authPass = document.getElementById("sh-auth-pass");
  var authSubmit = document.getElementById("sh-auth-submit");
  var authCancel = document.getElementById("sh-auth-cancel");
  var authStatus = document.getElementById("sh-auth-status");
  var authMode = "login";

  var form = document.getElementById("sh-form");
  var tabs = document.querySelectorAll("[data-tab]");
  var panels = document.querySelectorAll("[data-panel]");
  var drop = document.getElementById("sh-drop");
  var dropLabel = document.getElementById("sh-drop-label");
  var dropList = document.getElementById("sh-drop-list");
  var dropClearBtn = document.getElementById("sh-drop-clear");
  var dropUrl = null;
  var fileInput = document.getElementById("sh-file");
  var titleBox = document.getElementById("sh-title-box");
  var titleInput = document.getElementById("sh-title");
  var bundleTitleBox = document.getElementById("sh-bundle-title-box");
  var bundleTitleInput = document.getElementById("sh-bundle-title");
  var mdToggle = document.getElementById("sh-md-toggle");
  var previewToggle = document.getElementById("sh-preview-toggle");
  var addTextBtn = document.getElementById("sh-add-text");
  var textQueueEl = document.getElementById("sh-text-queue");
  var mediaInput = document.getElementById("sh-media");
  var mediaQueue = document.getElementById("sh-media-queue");
  var mediaInfo = document.getElementById("sh-media-info");
  var mediaExpire = document.getElementById("sh-media-expire");
  var mediaInsert = document.getElementById("sh-media-insert");
  var mediaCancel = document.getElementById("sh-media-cancel");
  var textInput = document.getElementById("sh-text");
  var previewEl = document.getElementById("sh-preview");
  var expireInput = document.getElementById("sh-expire");
  var expireNever = document.getElementById("sh-expire-never");
  var passwordInput = document.getElementById("sh-password");
  var oneshotInput = document.getElementById("sh-oneshot");
  var submitBtn = document.getElementById("sh-submit");
  var clearBtn = document.getElementById("sh-clear");
  var statusEl = document.getElementById("sh-status");
  var resultBox = document.getElementById("sh-result");
  var resultLink = document.getElementById("sh-result-link");
  var copyBtn = document.getElementById("sh-copy");
  var filesWrap = document.getElementById("sh-files-wrap");
  var filesList = document.getElementById("sh-files");
  var metaEl = document.getElementById("sh-meta");
  var refreshBtn = document.getElementById("sh-refresh");

  var mode = "file";
  var selectedFiles = [];
  var queuedTexts = [];
  var editingId = null;
  var pendingMedia = [];
  var isMarkdown = false;
  var isPreview = false;

  function formatBytes(n) {
    if (n < 1024) return n + " B";
    if (n < 1048576) return (n / 1024).toFixed(1) + " KB";
    if (n < 1073741824) return (n / 1048576).toFixed(1) + " MB";
    return (n / 1073741824).toFixed(2) + " GB";
  }

  function copyText(text, btn) {
    if (!navigator.clipboard) return;
    navigator.clipboard.writeText(text).then(function () {
      var orig = btn.textContent;
      btn.textContent = "[copied]";
      setTimeout(function () { btn.textContent = orig; }, 1200);
    });
  }

  var mainEl = document.querySelector("main");

  function updatePasteSize() {
    if (mode !== "paste") {
      mainEl.style.maxWidth = "";
      textInput.style.height = "";
      return;
    }
    var lines = (textInput.value || "").split("\n");
    var maxLen = 0;
    for (var i = 0; i < lines.length; i++) {
      if (lines[i].length > maxLen) maxLen = lines[i].length;
    }
    if (maxLen > 74) {
      mainEl.style.maxWidth = "min(96vw, " + Math.min(maxLen + 10, 204) + "ch)";
    } else {
      mainEl.style.maxWidth = "";
    }
    textInput.style.height = "auto";
    var top = textInput.getBoundingClientRect().top;
    var maxH = Math.max(180, window.innerHeight - top - 140);
    textInput.style.height = Math.min(textInput.scrollHeight + 2, maxH) + "px";
  }

  function updateTitleVisibility() {
    titleBox.hidden = mode === "file" && selectedFiles.length === 0;
  }

  function setMode(next) {
    mode = next;
    tabs.forEach(function (t) {
      var active = t.getAttribute("data-tab") === mode;
      t.classList.toggle("on", active);
      t.setAttribute("aria-selected", active ? "true" : "false");
    });
    panels.forEach(function (p) {
      p.hidden = p.getAttribute("data-panel") !== mode;
    });
    updatePasteSize();
    updateTitleVisibility();
    var allowNever = mode === "paste";
    expireNever.hidden = !allowNever;
    expireNever.disabled = !allowNever;
    if (!allowNever && expireInput.value === "never") {
      expireInput.value = "600";
    }
    submitBtn.textContent = editingId ? "[save]" : "[upload]";
    clearBtn.hidden = !editingId;
    addTextBtn.hidden = !!editingId;
    statusEl.textContent = "";
  }

  tabs.forEach(function (t) {
    t.addEventListener("click", function () {
      setMode(t.getAttribute("data-tab"));
    });
  });

  function renderDropFiles() {
    if (dropUrl) {
      URL.revokeObjectURL(dropUrl);
      dropUrl = null;
    }
    var oldPrev = drop.querySelector(".sh-drop-preview");
    if (oldPrev) oldPrev.remove();
    dropList.textContent = "";

    if (selectedFiles.length === 0) {
      drop.classList.remove("has-file");
      dropLabel.textContent = "drop files here, click to browse, or ctrl+v";
      dropList.hidden = true;
      dropClearBtn.hidden = true;
      fileInput.value = "";
    } else if (selectedFiles.length === 1) {
      var f = selectedFiles[0];
      drop.classList.add("has-file");
      dropList.hidden = true;
      dropClearBtn.hidden = false;
      if (/^image\//i.test(f.type)) {
        dropUrl = URL.createObjectURL(f);
        var img = document.createElement("img");
        img.className = "sh-drop-preview";
        img.src = dropUrl;
        img.alt = f.name;
        drop.insertBefore(img, dropLabel);
      } else if (/^video\//i.test(f.type)) {
        dropUrl = URL.createObjectURL(f);
        var vid = document.createElement("video");
        vid.className = "sh-drop-preview";
        vid.src = dropUrl;
        vid.controls = true;
        vid.muted = true;
        drop.insertBefore(vid, dropLabel);
      }
      dropLabel.textContent = f.name + " (" + formatBytes(f.size) + ")";
    } else {
      drop.classList.add("has-file");
      dropClearBtn.hidden = false;
      var total = 0;
      selectedFiles.forEach(function (item) { total += item.size || 0; });
      dropLabel.textContent = selectedFiles.length + " files (" + formatBytes(total) + ")";
      dropList.hidden = false;
      selectedFiles.forEach(function (item, idx) {
        var li = document.createElement("li");
        var nameSpan = document.createElement("span");
        nameSpan.textContent = shortName(item.name, 40);
        if (item.name !== nameSpan.textContent) nameSpan.title = item.name;
        li.appendChild(nameSpan);

        var sz = document.createElement("span");
        sz.className = "sh-meta";
        sz.textContent = formatBytes(item.size || 0);
        li.appendChild(sz);

        var rm = document.createElement("button");
        rm.type = "button";
        rm.className = "gb-btn";
        rm.textContent = "[x]";
        rm.title = "remove";
        rm.addEventListener("click", function () {
          selectedFiles.splice(idx, 1);
          renderDropFiles();
        });
        li.appendChild(rm);
        dropList.appendChild(li);
      });
    }
    updateTitleVisibility();
  }

  function setFiles(list) {
    if (!list || list.length === 0) {
      selectedFiles = [];
    } else {
      selectedFiles = Array.prototype.slice.call(list);
    }
    renderDropFiles();
  }

  fileInput.addEventListener("change", function () {
    if (fileInput.files && fileInput.files.length > 0) setFiles(fileInput.files);
  });

  function resetForm() {
    editingId = null;
    setFiles(null);
    queuedTexts = [];
    renderTextQueue();
    titleInput.value = "";
    bundleTitleInput.value = "";
    textInput.value = "";
    if (passwordInput) passwordInput.value = "";
    oneshotInput.checked = false;
    setMarkdown(false);
    clearMediaQueue();
    submitBtn.textContent = "[upload]";
    clearBtn.hidden = true;
    addTextBtn.hidden = false;
    updatePasteSize();
    updateTitleVisibility();
  }

  dropClearBtn.addEventListener("click", function () {
    setFiles(null);
    statusEl.textContent = "";
  });

  clearBtn.addEventListener("click", function () {
    if (editingId) {
      resetForm();
    } else {
      setFiles(null);
    }
    statusEl.textContent = "";
  });

  ["dragenter", "dragover"].forEach(function (ev) {
    drop.addEventListener(ev, function (e) {
      e.preventDefault();
      drop.classList.add("drag");
    });
  });
  ["dragleave", "drop"].forEach(function (ev) {
    drop.addEventListener(ev, function (e) {
      e.preventDefault();
      drop.classList.remove("drag");
    });
  });
  drop.addEventListener("drop", function (e) {
    if (e.dataTransfer && e.dataTransfer.files && e.dataTransfer.files.length > 0) {
      setMode("file");
      setFiles(e.dataTransfer.files);
    }
  });
  drop.addEventListener("keydown", function (e) {
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      fileInput.click();
    }
  });

  function insertAtCursor(snippet) {
    var start = textInput.selectionStart || 0;
    var end = textInput.selectionEnd || 0;
    var val = textInput.value;
    var prefix = start > 0 && val[start - 1] !== "\n" ? "\n" : "";
    var suffix = end < val.length && val[end] !== "\n" ? "\n" : "";
    var text = prefix + snippet + suffix;
    textInput.value = val.slice(0, start) + text + val.slice(end);
    textInput.selectionStart = textInput.selectionEnd = start + text.length;
    textInput.focus();
    updatePasteSize();
    updateTitleVisibility();
  }

  var PASTE_EXT_MAP = {
    rust: "rs", python: "py", javascript: "js", typescript: "ts",
    markdown: "md", bash: "sh", shell: "sh", yaml: "yml",
    csharp: "cs", fsharp: "fs", ruby: "rb", perl: "pl",
    kotlin: "kt", objectivec: "m", plaintext: "txt"
  };

  function buildPasteItem(content, rawTitle, md) {
    var title = (rawTitle || "").trim();
    var hasExt = /\.[a-zA-Z0-9]{1,12}$/.test(title);
    var detectedExt = md ? "md" : "txt";
    if (!hasExt) {
      if (!md && window.hljs && content.trim()) {
        var hl = window.hljs.highlightAuto(content);
        if (hl && hl.language && hl.relevance > 2) {
          detectedExt = PASTE_EXT_MAP[hl.language] || hl.language;
        }
      }
      if (title) title = title + "." + detectedExt;
    }
    var mime = md ? "text/markdown;charset=utf-8" : "text/plain;charset=utf-8";
    var blob = new Blob([content], { type: mime });
    return {
      blob: blob,
      title: title,
      ext: detectedExt,
      fname: title || ("paste." + detectedExt)
    };
  }

  function renderTextQueue() {
    textQueueEl.textContent = "";
    textQueueEl.hidden = queuedTexts.length === 0;
    bundleTitleBox.hidden = queuedTexts.length === 0;
    queuedTexts.forEach(function (item, idx) {
      var li = document.createElement("li");
      var label = item.title || ("paste-" + (idx + 1) + "." + item.ext);
      var nameSpan = document.createElement("span");
      nameSpan.textContent = shortName(label, 40);
      if (label !== nameSpan.textContent) nameSpan.title = label;
      li.appendChild(nameSpan);

      var sz = document.createElement("span");
      sz.className = "sh-meta";
      sz.textContent = formatBytes(item.blob.size);
      li.appendChild(sz);

      var rm = document.createElement("button");
      rm.type = "button";
      rm.className = "gb-btn";
      rm.textContent = "[x]";
      rm.title = "remove";
      rm.addEventListener("click", function () {
        queuedTexts.splice(idx, 1);
        renderTextQueue();
      });
      li.appendChild(rm);
      textQueueEl.appendChild(li);
    });
  }

  addTextBtn.addEventListener("click", function () {
    if (!textInput.value) {
      statusEl.textContent = "paste something first";
      textInput.focus();
      return;
    }
    statusEl.textContent = "";
    queuedTexts.push(buildPasteItem(textInput.value, titleInput.value, isMarkdown));
    textInput.value = "";
    titleInput.value = "";
    if (isPreview) setPreview(false);
    setMarkdown(false);
    updatePasteSize();
    renderTextQueue();
    textInput.focus();
  });

  textInput.addEventListener("input", updatePasteSize);
  window.addEventListener("resize", updatePasteSize);

  function setMarkdown(next) {
    isMarkdown = next;
    mdToggle.textContent = "[markdown: " + (isMarkdown ? "on" : "off") + "]";
    mdToggle.setAttribute("aria-pressed", isMarkdown ? "true" : "false");
    mdToggle.classList.toggle("on", isMarkdown);
    if (isPreview) setPreview(true);
  }

  function setPreview(next) {
    isPreview = next;
    previewToggle.classList.toggle("on", isPreview);
    previewToggle.textContent = isPreview ? "[edit]" : "[preview]";
    textInput.hidden = isPreview;
    previewEl.hidden = !isPreview;
    if (!isPreview) return;
    if (isMarkdown && window.marked && window.DOMPurify) {
      var html = window.marked.parse(textInput.value || "");
      previewEl.className = "sh-md sh-preview";
      previewEl.innerHTML = window.DOMPurify.sanitize(html, {
        ADD_TAGS: ["video", "source"],
        ADD_ATTR: ["controls", "src", "type", "muted", "loop", "playsinline"]
      });
      if (window.hljs) {
        previewEl.querySelectorAll("pre code").forEach(function (el) {
          window.hljs.highlightElement(el);
        });
      }
    } else {
      previewEl.className = "sh-code-wrap sh-preview";
      var val = textInput.value || "";
      var t = titleInput.value.trim();
      var m = t.match(/\.([a-zA-Z0-9]{1,12})$/);
      var lang = m ? m[1].toLowerCase() : "";
      var pre = document.createElement("pre");
      pre.className = "sh-code";
      if (lang && lang !== "txt" && window.hljs && window.hljs.getLanguage(lang)) {
        var res = window.hljs.highlight(val, { language: lang });
        pre.innerHTML = res.value.split("\n").map(function (line, i) {
          return '<div class="sh-line"><span class="sh-ln">' + (i + 1) + '</span><span class="sh-lc">' + line + '</span></div>';
        }).join("");
      } else {
        val.split("\n").forEach(function (line, i) {
          var row = document.createElement("div");
          row.className = "sh-line";
          var ln = document.createElement("span");
          ln.className = "sh-ln";
          ln.textContent = String(i + 1);
          var lc = document.createElement("span");
          lc.className = "sh-lc";
          lc.textContent = line;
          row.appendChild(ln);
          row.appendChild(lc);
          pre.appendChild(row);
        });
      }
      previewEl.textContent = "";
      previewEl.appendChild(pre);
    }
  }

  mdToggle.addEventListener("click", function () {
    setMarkdown(!isMarkdown);
  });
  previewToggle.addEventListener("click", function () {
    setPreview(!isPreview);
  });

  function queueMedia(fileList) {
    var files = Array.prototype.slice.call(fileList || []);
    if (files.length === 0) return;
    pendingMedia = pendingMedia.concat(files);
    if (!isMarkdown) setMarkdown(true);
    if (isPreview) setPreview(false);
    var total = 0;
    pendingMedia.forEach(function (f) { total += f.size || 0; });
    mediaInfo.textContent = pendingMedia.length === 1
      ? (pendingMedia[0].name || "media") + " (" + formatBytes(total) + ")"
      : pendingMedia.length + " files (" + formatBytes(total) + ")";
    mediaQueue.hidden = false;
    mediaInput.value = "";
  }

  function clearMediaQueue() {
    pendingMedia = [];
    mediaQueue.hidden = true;
    mediaInfo.textContent = "";
    mediaInput.value = "";
  }

  function uploadQueuedMedia() {
    if (pendingMedia.length === 0) return;
    var files = pendingMedia.slice();
    var exp = mediaExpire.value;
    mediaInsert.disabled = true;
    mediaCancel.disabled = true;

    var chain = Promise.resolve();
    files.forEach(function (f) {
      chain = chain.then(function () {
        statusEl.textContent = "uploading " + (f.name || "media") + "...";
        var fd = new FormData();
        fd.append("file", f, f.name || "pasted.png");
        if (exp) fd.append("expire", exp);
        return fetch("/api/upload", {
          method: "POST",
          body: fd,
          credentials: "same-origin"
        }).then(function (r) {
          if (!r.ok) throw new Error("upload error " + r.status);
          return r.json();
        }).then(function (res) {
          var url = fullUrl(res);
          if (/^video\//i.test(res.mime || f.type || "")) {
            insertAtCursor('<video src="' + url + '" controls></video>');
          } else {
            insertAtCursor("![" + (res.orig_name || "image") + "](" + url + ")");
          }
        });
      });
    });

    chain.then(function () {
      mediaInsert.disabled = false;
      mediaCancel.disabled = false;
      clearMediaQueue();
      statusEl.textContent = "inserted";
      function renderMe(username) {
    if (username) {
      userLabel.textContent = username;
      authBtns.hidden = true;
      logoutBtn.hidden = false;
      authForm.hidden = true;
    } else {
      userLabel.textContent = "";
      authBtns.hidden = false;
      logoutBtn.hidden = true;
    }
  }

  function loadMe() {
    fetch("/api/me", { credentials: "same-origin" })
      .then(function (r) { return r.ok ? r.json() : { username: null }; })
      .then(function (d) { renderMe(d.username || null); })
      .catch(function () {});
  }

  function openAuth(nextMode) {
    authMode = nextMode;
    authSubmit.textContent = nextMode === "register" ? "[register]" : "[login]";
    authStatus.textContent = "";
    authForm.hidden = false;
    authUser.focus();
  }

  showLoginBtn.addEventListener("click", function () { openAuth("login"); });
  showRegBtn.addEventListener("click", function () { openAuth("register"); });
  authCancel.addEventListener("click", function () {
    authForm.hidden = true;
    authStatus.textContent = "";
  });

  authForm.addEventListener("submit", function (e) {
    e.preventDefault();
    authSubmit.disabled = true;
    authStatus.textContent = "...";
    fetch("/api/" + authMode, {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ username: authUser.value.trim(), password: authPass.value })
    }).then(function (r) {
      if (!r.ok) return r.text().then(function (t) { throw new Error(t || ("error " + r.status)); });
      return r.json();
    }).then(function (d) {
      authSubmit.disabled = false;
      authUser.value = "";
      authPass.value = "";
      renderMe(d.username);
      loadFiles();
    }).catch(function (err) {
      authSubmit.disabled = false;
      authStatus.textContent = err.message || "failed";
    });
  });

  logoutBtn.addEventListener("click", function () {
    fetch("/api/logout", { method: "POST", credentials: "same-origin" })
      .then(function () {
        renderMe(null);
        resultBox.hidden = true;
        statusEl.textContent = "";
        loadFiles();
      });
  });

  loadMe();
  loadFiles();
    }).catch(function (err) {
      mediaInsert.disabled = false;
      mediaCancel.disabled = false;
      statusEl.textContent = err.message || "upload failed";
    });
  }

  mediaInsert.addEventListener("click", uploadQueuedMedia);
  mediaCancel.addEventListener("click", clearMediaQueue);

  mediaInput.addEventListener("change", function () {
    queueMedia(mediaInput.files);
  });

  ["dragenter", "dragover"].forEach(function (ev) {
    textInput.addEventListener(ev, function (e) {
      e.preventDefault();
    });
  });
  textInput.addEventListener("drop", function (e) {
    if (e.dataTransfer && e.dataTransfer.files && e.dataTransfer.files.length > 0) {
      e.preventDefault();
      queueMedia(e.dataTransfer.files);
    }
  });

  document.addEventListener("paste", function (e) {
    if (!e.clipboardData) return;
    var files = e.clipboardData.files;
    if (files && files.length > 0) {
      e.preventDefault();
      if (mode === "paste") {
        queueMedia(files);
      } else {
        setMode("file");
        setFiles(files);
      }
      return;
    }
    var active = document.activeElement;
    if (active && (active.tagName === "TEXTAREA" || active.tagName === "INPUT")) return;
    var text = e.clipboardData.getData("text/plain");
    if (text) {
      e.preventDefault();
      setMode("paste");
      textInput.value = text;
      textInput.focus();
    }
  });

  textInput.addEventListener("keydown", function (e) {
    if (e.key === "Tab") {
      e.preventDefault();
      var start = textInput.selectionStart;
      var end = textInput.selectionEnd;
      textInput.value = textInput.value.slice(0, start) + "  " + textInput.value.slice(end);
      textInput.selectionStart = textInput.selectionEnd = start + 2;
    } else if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      form.requestSubmit();
    }
  });

  copyBtn.addEventListener("click", function () {
    copyText(resultLink.href, copyBtn);
  });

  function filePath(f) {
    var base = "/" + encodeURIComponent(f.id);
    if (f.files && f.files.length > 0) return base;
    if (f.orig_name && f.orig_name !== f.id && !/^paste\.[a-z0-9]+$/i.test(f.orig_name)) {
      return base + "/" + encodeURIComponent(f.orig_name);
    }
    return base;
  }

  function fullUrl(f) {
    return location.origin + filePath(f);
  }

  function shortName(name, max) {
    max = max || 24;
    if (!name || name.length <= max) return name;
    var dot = name.lastIndexOf(".");
    var ext = dot > 0 && name.length - dot <= 8 ? name.slice(dot) : "";
    var keep = Math.max(4, max - ext.length - 3);
    return name.slice(0, keep) + "..." + ext;
  }

  function renderFiles(files) {
    filesList.textContent = "";
    filesWrap.hidden = files.length === 0;
    if (files.length === 0) {
      metaEl.textContent = "";
      return;
    }

    var total = 0;
    files.forEach(function (f) { total += f.size || 0; });
    metaEl.textContent = "(" + files.length + ", " + formatBytes(total) + ")";

    files.forEach(function (f) {
      var li = document.createElement("li");
      var url = fullUrl(f);

      var a = document.createElement("a");
      a.href = filePath(f);
      a.target = "_blank";
      a.rel = "noopener";
      var fullName = f.orig_name && !/^paste\.[a-z0-9]+$/i.test(f.orig_name) ? f.orig_name : f.id;
      a.textContent = shortName(fullName, 24);
      if (fullName !== a.textContent) a.title = fullName;
      li.appendChild(a);

      var parts = [formatBytes(f.size || 0)];
      if (f.protected) parts.push("locked");
      if (f.oneshot) parts.push("burn");
      if (f.expires_at) {
        var d = new Date(f.expires_at);
        var pad = function (n) { return n < 10 ? "0" + n : "" + n; };
        parts.push("exp " + d.getFullYear() + "-" + pad(d.getMonth() + 1) + "-" + pad(d.getDate()) + " " + pad(d.getHours()) + ":" + pad(d.getMinutes()));
      }
      var meta = document.createElement("span");
      meta.className = "sh-meta";
      meta.textContent = " (" + parts.join(", ") + ")";
      li.appendChild(meta);

      li.appendChild(document.createTextNode(" "));
      var cbtn = document.createElement("button");
      cbtn.type = "button";
      cbtn.className = "gb-btn";
      cbtn.textContent = "[copy]";
      cbtn.addEventListener("click", function () { copyText(url, cbtn); });
      li.appendChild(cbtn);

      li.appendChild(document.createTextNode(" "));
      if (!f.oneshot && /^text\/|application\/(json|javascript|xml|toml)/i.test(f.mime || "")) {
        li.appendChild(document.createTextNode(" "));
        var ebtn = document.createElement("button");
        ebtn.type = "button";
        ebtn.className = "gb-btn";
        ebtn.textContent = "[edit]";
        ebtn.addEventListener("click", function () {
          ebtn.disabled = true;
          fetch("/" + encodeURIComponent(f.id) + "?raw=1", { credentials: "same-origin" })
            .then(function (r) {
              if (!r.ok) throw new Error("error " + r.status);
              return r.text();
            })
            .then(function (txt) {
              ebtn.disabled = false;
              editingId = f.id;
              setMode("paste");
              titleInput.value = (f.orig_name && f.orig_name !== f.id && !/^paste\.[a-z0-9]+$/i.test(f.orig_name)) ? f.orig_name : "";
              setMarkdown(f.mime === "text/markdown");
              textInput.value = txt;
              updatePasteSize();
    updateTitleVisibility();
              submitBtn.textContent = "[save]";
              clearBtn.hidden = false;
              statusEl.textContent = "editing " + f.id;
              textInput.focus();
            })
            .catch(function (err) {
              ebtn.disabled = false;
              statusEl.textContent = err.message || "failed";
            });
        });
        li.appendChild(ebtn);
      }

      li.appendChild(document.createTextNode(" "));
      var pbtn = document.createElement("button");
      pbtn.type = "button";
      pbtn.className = "gb-btn";
      pbtn.textContent = "[pass]";
      pbtn.addEventListener("click", function () {
        var existing = li.querySelector(".sh-pass-edit");
        if (existing) {
          existing.remove();
          return;
        }
        var wrap = document.createElement("div");
        wrap.className = "sh-pass-edit";
        wrap.style.marginTop = "4px";
        wrap.style.textIndent = "0";
        var inp = document.createElement("input");
        inp.type = "password";
        inp.className = "sh-opt-input";
        inp.placeholder = f.protected ? "new or empty" : "set password";
        inp.setAttribute("aria-label", "new password");
        var sbtn = document.createElement("button");
        sbtn.type = "button";
        sbtn.className = "gb-btn";
        sbtn.textContent = "[save]";
        sbtn.style.marginLeft = "6px";
        var savePass = function () {
          sbtn.disabled = true;
          fetch("/api/files/" + encodeURIComponent(f.id), {
            method: "PATCH",
            credentials: "same-origin",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({ password: inp.value })
          }).then(function (r) {
            if (!r.ok) throw new Error("error " + r.status);
            statusEl.textContent = inp.value ? "password updated" : "password removed";
            loadFiles();
          }).catch(function (err) {
            sbtn.disabled = false;
            statusEl.textContent = err.message || "failed";
          });
        };
        sbtn.addEventListener("click", savePass);
        inp.addEventListener("keydown", function (e) {
          if (e.key === "Enter") { e.preventDefault(); savePass(); }
          if (e.key === "Escape") wrap.remove();
        });
        wrap.appendChild(inp);
        wrap.appendChild(sbtn);
        li.appendChild(wrap);
        inp.focus();
      });
      li.appendChild(pbtn);

      li.appendChild(document.createTextNode(" "));
      var dbtn = document.createElement("button");
      dbtn.type = "button";
      dbtn.className = "gb-btn";
      dbtn.textContent = "[del]";
      dbtn.addEventListener("click", function () {
        dbtn.disabled = true;
        fetch("/api/files/" + encodeURIComponent(f.id), {
          method: "DELETE",
          credentials: "same-origin"
        }).then(function (r) {
          if (r.ok || r.status === 404) {
            if (!resultBox.hidden && resultLink.href === url) {
              resultBox.hidden = true;
              statusEl.textContent = "";
            }
            loadFiles();
          } else {
            dbtn.disabled = false;
            statusEl.textContent = "delete failed (" + r.status + ")";
          }
        }).catch(function () {
          dbtn.disabled = false;
        });
      });
      li.appendChild(dbtn);

      filesList.appendChild(li);
    });
  }

  function loadFiles() {
    fetch("/api/files", { credentials: "same-origin" })
      .then(function (r) {
        if (!r.ok) throw new Error("failed (" + r.status + ")");
        return r.json();
      })
      .then(renderFiles)
      .catch(function (err) {
        statusEl.textContent = err.message || "error";
      });
  }

  refreshBtn.addEventListener("click", loadFiles);

  form.addEventListener("submit", function (e) {
    e.preventDefault();
    if (editingId && mode === "paste") {
      if (!textInput.value) {
        statusEl.textContent = "paste something first";
        return;
      }
      var titleVal = titleInput.value.trim();
      var hasExt = /\.[a-zA-Z0-9]{1,12}$/.test(titleVal);
      var extMap = {
        rust: "rs", python: "py", javascript: "js", typescript: "ts",
        markdown: "md", bash: "sh", shell: "sh", yaml: "yml",
        csharp: "cs", fsharp: "fs", ruby: "rb", perl: "pl",
        kotlin: "kt", objectivec: "m", plaintext: "txt"
      };
      if (titleVal && !hasExt) {
        var det = isMarkdown ? "md" : "";
        if (!isMarkdown && window.hljs && textInput.value.trim()) {
          var hl = window.hljs.highlightAuto(textInput.value);
          if (hl && hl.language && hl.relevance > 2) det = extMap[hl.language] || hl.language;
        }
        if (det) titleVal = titleVal + "." + det;
      }
      submitBtn.disabled = true;
      statusEl.textContent = "saving...";
      fetch("/api/files/" + encodeURIComponent(editingId), {
        method: "PUT",
        credentials: "same-origin",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          content: textInput.value,
          title: titleVal,
          markdown: isMarkdown
        })
      }).then(function (r) {
        if (!r.ok) throw new Error("error " + r.status);
        return r.json();
      }).then(function (res) {
        submitBtn.disabled = false;
        var url = fullUrl(res);
        statusEl.textContent = "saved";
        resultLink.href = url;
        resultLink.textContent = url;
        resultBox.hidden = false;
        resetForm();
        function renderMe(username) {
    if (username) {
      userLabel.textContent = username;
      authBtns.hidden = true;
      logoutBtn.hidden = false;
      authForm.hidden = true;
    } else {
      userLabel.textContent = "";
      authBtns.hidden = false;
      logoutBtn.hidden = true;
    }
  }

  function loadMe() {
    fetch("/api/me", { credentials: "same-origin" })
      .then(function (r) { return r.ok ? r.json() : { username: null }; })
      .then(function (d) { renderMe(d.username || null); })
      .catch(function () {});
  }

  function openAuth(nextMode) {
    authMode = nextMode;
    authSubmit.textContent = nextMode === "register" ? "[register]" : "[login]";
    authStatus.textContent = "";
    authForm.hidden = false;
    authUser.focus();
  }

  showLoginBtn.addEventListener("click", function () { openAuth("login"); });
  showRegBtn.addEventListener("click", function () { openAuth("register"); });
  authCancel.addEventListener("click", function () {
    authForm.hidden = true;
    authStatus.textContent = "";
  });

  authForm.addEventListener("submit", function (e) {
    e.preventDefault();
    authSubmit.disabled = true;
    authStatus.textContent = "...";
    fetch("/api/" + authMode, {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ username: authUser.value.trim(), password: authPass.value })
    }).then(function (r) {
      if (!r.ok) return r.text().then(function (t) { throw new Error(t || ("error " + r.status)); });
      return r.json();
    }).then(function (d) {
      authSubmit.disabled = false;
      authUser.value = "";
      authPass.value = "";
      renderMe(d.username);
      loadFiles();
    }).catch(function (err) {
      authSubmit.disabled = false;
      authStatus.textContent = err.message || "failed";
    });
  });

  logoutBtn.addEventListener("click", function () {
    fetch("/api/logout", { method: "POST", credentials: "same-origin" })
      .then(function () {
        renderMe(null);
        resultBox.hidden = true;
        statusEl.textContent = "";
        loadFiles();
      });
  });

  loadMe();
  loadFiles();
      }).catch(function (err) {
        submitBtn.disabled = false;
        statusEl.textContent = err.message || "save failed";
      });
      return;
    }

    var fd = new FormData();

    if (mode === "file") {
      if (selectedFiles.length === 0) {
        statusEl.textContent = "select a file first";
        return;
      }
      selectedFiles.forEach(function (f) {
        fd.append("file", f);
      });
      var fileTitle = titleInput.value.trim();
      if (fileTitle) {
        if (selectedFiles.length === 1) {
          var fExtMatch = (selectedFiles[0].name || "").match(/(\.[a-zA-Z0-9]{1,12})$/);
          if (fExtMatch && !/\.[a-zA-Z0-9]{1,12}$/.test(fileTitle)) {
            fileTitle += fExtMatch[1];
          }
        }
        fd.append("title", fileTitle);
      }
    } else {
      var pasteItems = queuedTexts.slice();
      if (textInput.value) {
        pasteItems.push(buildPasteItem(textInput.value, titleInput.value, isMarkdown));
      }
      if (pasteItems.length === 0) {
        statusEl.textContent = "paste something first";
        return;
      }
      if (pasteItems.length === 1) {
        var single = pasteItems[0];
        fd.append("file", single.blob, single.fname);
        var singleTitle = single.title || bundleTitleInput.value.trim();
        if (singleTitle) fd.append("title", singleTitle);
      } else {
        pasteItems.forEach(function (item, idx) {
          var itemName = item.title || ("paste-" + (idx + 1) + "." + item.ext);
          fd.append("file", item.blob, itemName);
        });
        var bundleTitle = bundleTitleInput.value.trim();
        if (bundleTitle) fd.append("title", bundleTitle);
      }
    }

    if (expireInput.value) fd.append("expire", expireInput.value);
    if (passwordInput && passwordInput.value) fd.append("password", passwordInput.value);
    if (oneshotInput.checked) fd.append("oneshot", "1");

    submitBtn.disabled = true;
    resultBox.hidden = true;
    statusEl.textContent = "uploading...";

    var xhr = new XMLHttpRequest();
    xhr.open("POST", "/api/upload");
    xhr.withCredentials = true;

    xhr.upload.addEventListener("progress", function (ev) {
      if (ev.lengthComputable && ev.total > 0) {
        var pct = Math.round((ev.loaded / ev.total) * 100);
        statusEl.textContent = "uploading... " + pct + "%";
      }
    });

    xhr.addEventListener("load", function () {
      submitBtn.disabled = false;
      if (xhr.status >= 200 && xhr.status < 300) {
        var res = JSON.parse(xhr.responseText);
        var url = fullUrl(res);
        statusEl.textContent = "done";
        resultLink.href = url;
        resultLink.textContent = url;
        resultBox.hidden = false;
        resetForm();
        loadFiles();
      } else {
        statusEl.textContent = "error " + xhr.status;
      }
    });

    xhr.addEventListener("error", function () {
      submitBtn.disabled = false;
      statusEl.textContent = "network error";
    });

    xhr.send(fd);
  });

  function renderMe(username) {
    if (username) {
      userLabel.textContent = username;
      authBtns.hidden = true;
      logoutBtn.hidden = false;
      authForm.hidden = true;
    } else {
      userLabel.textContent = "";
      authBtns.hidden = false;
      logoutBtn.hidden = true;
    }
  }

  function loadMe() {
    fetch("/api/me", { credentials: "same-origin" })
      .then(function (r) { return r.ok ? r.json() : { username: null }; })
      .then(function (d) { renderMe(d.username || null); })
      .catch(function () {});
  }

  function openAuth(nextMode) {
    authMode = nextMode;
    authSubmit.textContent = nextMode === "register" ? "[register]" : "[login]";
    authStatus.textContent = "";
    authForm.hidden = false;
    authUser.focus();
  }

  showLoginBtn.addEventListener("click", function () { openAuth("login"); });
  showRegBtn.addEventListener("click", function () { openAuth("register"); });
  authCancel.addEventListener("click", function () {
    authForm.hidden = true;
    authStatus.textContent = "";
  });

  authForm.addEventListener("submit", function (e) {
    e.preventDefault();
    authSubmit.disabled = true;
    authStatus.textContent = "...";
    fetch("/api/" + authMode, {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ username: authUser.value.trim(), password: authPass.value })
    }).then(function (r) {
      if (!r.ok) return r.text().then(function (t) { throw new Error(t || ("error " + r.status)); });
      return r.json();
    }).then(function (d) {
      authSubmit.disabled = false;
      authUser.value = "";
      authPass.value = "";
      renderMe(d.username);
      loadFiles();
    }).catch(function (err) {
      authSubmit.disabled = false;
      authStatus.textContent = err.message || "failed";
    });
  });

  logoutBtn.addEventListener("click", function () {
    fetch("/api/logout", { method: "POST", credentials: "same-origin" })
      .then(function () {
        renderMe(null);
        resultBox.hidden = true;
        statusEl.textContent = "";
        loadFiles();
      });
  });

  loadMe();
  loadFiles();

  var updatedEl = document.getElementById("updated");
  if (updatedEl) {
    var modDate = new Date(document.lastModified);
    if (!isNaN(modDate)) {
      var pad2 = function (n) { return n < 10 ? "0" + n : "" + n; };
      updatedEl.textContent =
        modDate.getFullYear() + "-" + pad2(modDate.getMonth() + 1) + "-" + pad2(modDate.getDate());
    }
  }
})();
